use std::sync::Arc;
use std::time::Duration;

use mcbrs_nethernet::{NetherNetClient, NetherNetClientConfig};
use milkyway_network::{
    Channel, ClientAuth, JwkSetVerifier, NetworkConfig, NetworkServer, ServerInfo,
};

#[tokio::test]
async fn exchanges_reliable_unreliable_and_fragmented_messages() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.allow_unauthenticated = true;

    let mut server = NetworkServer::bind(config).await.unwrap();
    let client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();

    // Cancelling a pending accept must not cancel the listener itself.
    assert!(
        tokio::time::timeout(Duration::from_millis(50), server.accept())
            .await
            .is_err()
    );

    let url = format!("http://{}", server.local_addr());
    let (client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        client.connect(&url, "milkyway-local-integration-test"),
    )
    .await
    .unwrap()
    .unwrap();

    let server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    let large_payload = vec![0xA5; 256 * 1024];
    client_connection.send(&large_payload).await.unwrap();

    let message = tokio::time::timeout(Duration::from_secs(5), server_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.channel, Channel::Reliable);
    assert_eq!(message.payload.as_ref(), large_payload);

    client_connection
        .send_unreliable(b"client-unreliable")
        .await
        .unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), server_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.channel, Channel::Unreliable);
    assert_eq!(message.payload.as_ref(), b"client-unreliable");

    let oversized_unreliable = vec![0xFF; 128 * 1024];
    assert!(client_connection
        .send_unreliable(&oversized_unreliable)
        .await
        .is_err());

    server_connection.send(b"server-reliable").await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), client_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.channel, Channel::Reliable);
    assert_eq!(message.payload.as_ref(), b"server-reliable");

    server_connection
        .send_unreliable(b"server-unreliable")
        .await
        .unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), client_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.channel, Channel::Unreliable);
    assert_eq!(message.payload.as_ref(), b"server-unreliable");

    client_connection.close().await;
    server_connection.close().await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_connections_without_required_client_authentication() {
    let config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());

    let result = NetworkServer::bind(config).await;

    assert!(matches!(
        result,
        Err(milkyway_network::NetworkError::InvalidConfiguration(_))
    ));
}

#[tokio::test]
async fn rejects_zero_connection_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.max_connections = 0;

    let result = NetworkServer::bind(config).await;

    assert!(matches!(
        result,
        Err(milkyway_network::NetworkError::InvalidConfiguration(_))
    ));
}

#[tokio::test]
async fn enforces_connection_cap_and_recovers_capacity_after_disconnect() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.max_connections = 1;
    config.allow_unauthenticated = true;

    let mut server = NetworkServer::bind(config).await.unwrap();
    let url = format!("http://{}", server.local_addr());

    let first_client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let (first_client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        first_client.connect(&url, "milkyway-capacity-first"),
    )
    .await
    .unwrap()
    .unwrap();
    let first_server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    let second_client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let second_result = tokio::time::timeout(
        Duration::from_secs(15),
        second_client.connect(&url, "milkyway-capacity-second"),
    )
    .await
    .unwrap();

    if let Ok((second_connection, _)) = second_result {
        tokio::time::timeout(Duration::from_secs(5), async {
            while !second_connection.is_closed() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }

    assert!(
        tokio::time::timeout(Duration::from_millis(500), server.accept())
            .await
            .is_err(),
        "a second connection must not enter the accepted queue while capacity is full"
    );

    first_server_connection.close().await;
    drop(first_server_connection);
    first_client_connection.close().await;

    let third_client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let (third_client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        third_client.connect(&url, "milkyway-capacity-third"),
    )
    .await
    .unwrap()
    .unwrap();
    let third_server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    third_client_connection.close().await;
    third_server_connection.close().await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_connection_capacity_above_runtime_limit() {
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.max_connections = usize::MAX;

    let result = NetworkServer::bind(config).await;

    assert!(matches!(
        result,
        Err(milkyway_network::NetworkError::InvalidConfiguration(_))
    ));
}

#[tokio::test]
async fn rejects_clients_without_a_valid_identity_assertion() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.transport.client_auth = ClientAuth::Required(Arc::new(JwkSetVerifier::new()));

    let mut server = NetworkServer::bind(config).await.unwrap();
    let client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();

    let url = format!("http://{}", server.local_addr());
    let result = tokio::time::timeout(
        Duration::from_secs(15),
        client.connect(&url, "milkyway-missing-identity"),
    )
    .await
    .unwrap();

    assert!(result.is_err());
    assert!(
        tokio::time::timeout(Duration::from_millis(500), server.accept())
            .await
            .is_err(),
        "an unauthenticated offer must not produce an accepted session"
    );

    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_stops_the_signaling_listener() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.allow_unauthenticated = true;

    let server = NetworkServer::bind(config).await.unwrap();
    let addr = server.local_addr();

    server.shutdown().await.unwrap();

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match tokio::net::TcpStream::connect(addr).await {
                Ok(stream) => {
                    drop(stream);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(_) => break,
            }
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn dropping_server_stops_the_signaling_listener() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.allow_unauthenticated = true;

    let server = NetworkServer::bind(config).await.unwrap();
    let addr = server.local_addr();
    drop(server);

    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match tokio::net::TcpStream::connect(addr).await {
                Ok(stream) => {
                    drop(stream);
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
                Err(_) => break,
            }
        }
    })
    .await
    .expect("dropping NetworkServer must stop its signaling listener");
}

#[tokio::test]
async fn cancelling_receive_does_not_break_the_connection() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.allow_unauthenticated = true;

    let mut server = NetworkServer::bind(config).await.unwrap();
    let client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let url = format!("http://{}", server.local_addr());
    let (client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        client.connect(&url, "milkyway-cancel-receive"),
    )
    .await
    .unwrap()
    .unwrap();
    let server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    assert!(
        tokio::time::timeout(Duration::from_millis(50), server_connection.recv())
            .await
            .is_err()
    );

    client_connection.send(b"after-cancel").await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), server_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.payload.as_ref(), b"after-cancel");

    client_connection.close().await;
    server_connection.close().await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn remote_disconnect_releases_connection_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.max_connections = 1;
    config.allow_unauthenticated = true;

    let mut server = NetworkServer::bind(config).await.unwrap();
    let url = format!("http://{}", server.local_addr());

    let first_client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let (first_client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        first_client.connect(&url, "milkyway-remote-disconnect-first"),
    )
    .await
    .unwrap()
    .unwrap();
    let first_server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    first_client_connection.close().await;
    assert!(
        tokio::time::timeout(Duration::from_secs(5), first_server_connection.recv())
            .await
            .unwrap()
            .is_none()
    );
    drop(first_server_connection);

    let second_client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let (second_client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        second_client.connect(&url, "milkyway-remote-disconnect-second"),
    )
    .await
    .unwrap()
    .unwrap();
    let second_server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    second_client_connection.close().await;
    second_server_connection.close().await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn shutdown_closes_connections_waiting_in_the_accept_queue() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new("127.0.0.1:0".parse().unwrap(), ServerInfo::default());
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;
    config.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
    config.allow_unauthenticated = true;

    let server = NetworkServer::bind(config).await.unwrap();
    let client = NetherNetClient::new(NetherNetClientConfig {
        udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
        include_loopback_candidates: true,
        ..Default::default()
    })
    .unwrap();
    let url = format!("http://{}", server.local_addr());
    let (client_connection, _) = tokio::time::timeout(
        Duration::from_secs(15),
        client.connect(&url, "milkyway-shutdown-queued"),
    )
    .await
    .unwrap()
    .unwrap();

    server.shutdown().await.unwrap();

    tokio::time::timeout(Duration::from_secs(5), async {
        while !client_connection.is_closed() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .expect("shutdown must drop and close queued server connections");
}
