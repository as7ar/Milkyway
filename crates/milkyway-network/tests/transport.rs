use std::time::Duration;

use mcbrs_nethernet::{NetherNetClient, NetherNetClientConfig};
use milkyway_network::{NetworkConfig, NetworkServer, ServerInfo};

#[tokio::test]
async fn exchanges_messages_over_a_local_nethernet_connection() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new(
        "127.0.0.1:0".parse().unwrap(),
        ServerInfo::default(),
    );
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.transport.include_loopback_candidates = true;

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
        client.connect(&url, "milkyway-local-integration-test"),
    )
    .await
    .unwrap()
    .unwrap();

    let server_connection = tokio::time::timeout(Duration::from_secs(15), server.accept())
        .await
        .unwrap()
        .unwrap();

    client_connection.send(b"client-to-server").await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), server_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.payload.as_ref(), b"client-to-server");

    server_connection.send(b"server-to-client").await.unwrap();
    let message = tokio::time::timeout(Duration::from_secs(5), client_connection.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(message.payload.as_ref(), b"server-to-client");

    client_connection.close().await;
    server_connection.close().await;
    server.shutdown().await.unwrap();
}

#[tokio::test]
async fn rejects_zero_connection_capacity() {
    let directory = tempfile::tempdir().unwrap();
    let mut config = NetworkConfig::new(
        "127.0.0.1:0".parse().unwrap(),
        ServerInfo::default(),
    );
    config.identity_path = directory.path().join("server_identity_key.pem");
    config.max_connections = 0;

    let result = NetworkServer::bind(config).await;

    assert!(matches!(
        result,
        Err(milkyway_network::NetworkError::InvalidConfiguration(_))
    ));
}
