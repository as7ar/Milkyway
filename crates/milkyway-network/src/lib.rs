//! NetherNet transport adapter used by the MilkyWay server runtime.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::{mpsc, watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinHandle;

pub use mcbrs_nethernet::identity::jose::Jwt;

pub use mcbrs_nethernet::{
    Authorizer, Channel, ClientAuth, ClientIdentity, IceServer, JoinRequest, JwkSetVerifier,
    Message, NetherNetConfig, ServerInfo, TokenVerifier,
};

use mcbrs_nethernet::{NetherNetConnection, NetherNetListener, ServerIdentity};

/// Result type returned by the network layer.
pub type Result<T> = std::result::Result<T, NetworkError>;

/// Errors produced while starting or using the network layer.
#[derive(Debug, thiserror::Error)]
pub enum NetworkError {
    /// An error returned by the NetherNet transport implementation.
    #[error(transparent)]
    Transport(#[from] mcbrs_nethernet::Error),
    /// A server configuration violates a required safety constraint.
    #[error("invalid network configuration: {0}")]
    InvalidConfiguration(&'static str),
    /// The network accept task terminated unexpectedly.
    #[error("network accept task failed: {0}")]
    Task(#[from] tokio::task::JoinError),
}

/// Configuration for the server's NetherNet listener.
#[derive(Debug, Clone)]
pub struct NetworkConfig {
    /// Address of the HTTP signaling endpoint.
    pub signaling_addr: SocketAddr,
    /// Path used to persist the server's operator identity key.
    pub identity_path: PathBuf,
    /// Metadata returned by the NetherNet server-info endpoint.
    pub server_info: ServerInfo,
    /// WebRTC, ICE, authentication, and resource-limit settings.
    pub transport: NetherNetConfig,
    /// Maximum number of established or queued client connections.
    pub max_connections: usize,
    /// Explicitly permits clients without verified identities; intended only for local testing.
    pub allow_unauthenticated: bool,
}

impl NetworkConfig {
    /// Creates a network configuration using the default server metadata.
    pub fn with_defaults(
        signaling_addr: SocketAddr,
        identity_path: PathBuf,
        allow_unauthenticated: bool,
    ) -> Self {
        let mut config = Self::new(signaling_addr, ServerInfo::default());
        config.identity_path = identity_path;
        config.allow_unauthenticated = allow_unauthenticated;
        config
    }

    /// Creates a network configuration with default transport settings.
    pub fn new(signaling_addr: SocketAddr, server_info: ServerInfo) -> Self {
        Self {
            signaling_addr,
            identity_path: PathBuf::from("keys/server_identity_key.pem"),
            server_info,
            transport: NetherNetConfig::default(),
            max_connections: 128,
            allow_unauthenticated: false,
        }
    }
}

/// Active NetherNet listener with a bounded queue of established connections.
#[derive(Debug)]
pub struct NetworkServer {
    local_addr: SocketAddr,
    incoming: mpsc::Receiver<NetworkConnection>,
    shutdown: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl NetworkServer {
    /// Binds the signaling endpoint and loads or creates the persistent server identity.
    pub async fn bind(config: NetworkConfig) -> Result<Self> {
        if config.max_connections == 0 {
            return Err(NetworkError::InvalidConfiguration(
                "max_connections must be greater than zero",
            ));
        }

        if config.max_connections > Semaphore::MAX_PERMITS {
            return Err(NetworkError::InvalidConfiguration(
                "max_connections exceeds the Tokio semaphore capacity limit",
            ));
        }

        if !config.allow_unauthenticated
            && !matches!(&config.transport.client_auth, ClientAuth::Required(_))
        {
            return Err(NetworkError::InvalidConfiguration(
                "client authentication must be required; allow_unauthenticated is for local testing only",
            ));
        }

        let identity = ServerIdentity::load_or_generate(&config.identity_path)?;
        let mut transport = config.transport;
        transport.max_pending_connections = transport
            .max_pending_connections
            .min(config.max_connections);
        transport.accept_backlog = transport.accept_backlog.min(config.max_connections);

        let listener = NetherNetListener::bind(
            config.signaling_addr,
            transport,
            identity,
            config.server_info,
        )
        .await?;
        let local_addr = listener.local_addr();
        let (incoming_tx, incoming) = mpsc::channel(config.max_connections);
        let (shutdown, mut shutdown_rx) = watch::channel(false);
        let permits = Arc::new(Semaphore::new(config.max_connections));

        let task = tokio::spawn(async move {
            loop {
                tokio::select! {
                    biased;

                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    connection = listener.accept() => {
                        let Some(connection) = connection else {
                            break;
                        };

                        let permit = match permits.clone().try_acquire_owned() {
                            Ok(permit) => permit,
                            Err(_) => {
                                let network_id = connection.network_id().to_owned();
                                connection.close().await;
                                tracing::warn!(
                                    network_id,
                                    max_connections = config.max_connections,
                                    "rejecting NetherNet connection because the server is at capacity"
                                );
                                continue;
                            }
                        };

                        let network_id = connection.network_id().to_owned();
                        if incoming_tx
                            .send(NetworkConnection::new(connection, permit))
                            .await
                            .is_err()
                        {
                            break;
                        }

                        tracing::debug!(network_id, "accepted NetherNet connection");
                    }
                }
            }

            listener.shutdown();
        });

        Ok(Self {
            local_addr,
            incoming,
            shutdown,
            task: Some(task),
        })
    }

    /// Returns the local address of the HTTP signaling endpoint.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Waits for the next established connection.
    pub async fn accept(&mut self) -> Option<NetworkConnection> {
        self.incoming.recv().await
    }

    /// Stops the signaling listener and waits for the accept task to finish.
    ///
    /// Established connections already returned by Self::accept remain owned by
    /// their callers and must be closed or dropped by the server runtime.
    pub async fn shutdown(mut self) -> Result<()> {
        let _ = self.shutdown.send(true);

        if let Some(task) = self.task.take() {
            task.await?;
        }

        Ok(())
    }
}

impl Drop for NetworkServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

/// An established client connection over NetherNet data channels.
#[derive(Debug)]
pub struct NetworkConnection {
    connection: NetherNetConnection,
    _permit: OwnedSemaphorePermit,
}

impl NetworkConnection {
    fn new(connection: NetherNetConnection, permit: OwnedSemaphorePermit) -> Self {
        Self {
            connection,
            _permit: permit,
        }
    }

    /// Returns the client's opaque NetherNet network identifier.
    pub fn network_id(&self) -> &str {
        self.connection.network_id()
    }

    /// Returns the validated client identity when authentication is enabled.
    pub fn identity(&self) -> Option<&ClientIdentity> {
        self.connection.identity()
    }

    /// Returns the address used for the HTTP signaling request.
    pub fn signaling_addr(&self) -> Option<SocketAddr> {
        self.connection.signaling_addr()
    }

    /// Returns whether the underlying connection has closed.
    pub fn is_closed(&self) -> bool {
        self.connection.is_closed()
    }

    /// Receives the next complete message from either data channel.
    pub async fn recv(&self) -> Option<Message> {
        self.connection.recv().await
    }

    /// Sends a message on the reliable, ordered data channel.
    pub async fn send(&self, payload: &[u8]) -> Result<()> {
        self.connection.send(payload).await.map_err(Into::into)
    }

    /// Sends a message on the unreliable data channel.
    pub async fn send_unreliable(&self, payload: &[u8]) -> Result<()> {
        self.connection
            .send_unreliable(payload)
            .await
            .map_err(Into::into)
    }

    /// Sends a message using the selected data channel.
    pub async fn send_on(&self, channel: Channel, payload: &[u8]) -> Result<()> {
        self.connection
            .send_on(channel, payload)
            .await
            .map_err(Into::into)
    }

    /// Closes the underlying WebRTC peer connection.
    pub async fn close(&self) {
        self.connection.close().await;
    }
}
