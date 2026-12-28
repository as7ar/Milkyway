//! NetherNet transport adapter used by the MilkyWay server runtime.

use std::net::SocketAddr;
use std::path::PathBuf;

pub use mcbrs_nethernet::{
    Authorizer, Channel, ClientAuth, ClientIdentity, IceServer, JoinRequest, Message,
    NetherNetConfig, ServerInfo,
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
}

impl NetworkConfig {
    /// Creates a network configuration with default transport settings.
    pub fn new(signaling_addr: SocketAddr, server_info: ServerInfo) -> Self {
        Self {
            signaling_addr,
            identity_path: PathBuf::from("keys/server_identity_key.pem"),
            server_info,
            transport: NetherNetConfig::default(),
        }
    }
}

/// Active NetherNet signaling listener and incoming connection queue.
#[derive(Debug)]
pub struct NetworkServer {
    listener: NetherNetListener,
}

impl NetworkServer {
    /// Binds the signaling endpoint and loads or creates the persistent server identity.
    pub async fn bind(config: NetworkConfig) -> Result<Self> {
        let identity = ServerIdentity::load_or_generate(&config.identity_path)?;
        let listener = NetherNetListener::bind(
            config.signaling_addr,
            config.transport,
            identity,
            config.server_info,
        )
        .await?;

        Ok(Self { listener })
    }

    /// Returns the local address of the HTTP signaling endpoint.
    pub fn local_addr(&self) -> SocketAddr {
        self.listener.local_addr()
    }

    /// Waits for the next established NetherNet connection.
    pub async fn accept(&self) -> Option<NetworkConnection> {
        self.listener.accept().await.map(NetworkConnection)
    }

    /// Updates the metadata returned by the server-info endpoint.
    pub fn update_server_info(&self, update: impl FnOnce(&mut ServerInfo)) {
        self.listener.host().update_server_info(update);
    }

    /// Stops accepting new signaling requests.
    ///
    /// Existing connections remain active and must be closed by the server runtime.
    pub fn shutdown(&self) {
        self.listener.shutdown();
    }
}

/// An established client connection over NetherNet data channels.
#[derive(Debug)]
pub struct NetworkConnection(NetherNetConnection);

impl NetworkConnection {
    /// Returns the client's opaque NetherNet network identifier.
    pub fn network_id(&self) -> &str {
        self.0.network_id()
    }

    /// Returns the validated client identity when authentication is enabled.
    pub fn identity(&self) -> Option<&ClientIdentity> {
        self.0.identity()
    }

    /// Returns the address used for the HTTP signaling request.
    pub fn signaling_addr(&self) -> Option<SocketAddr> {
        self.0.signaling_addr()
    }

    /// Returns whether the underlying connection has closed.
    pub fn is_closed(&self) -> bool {
        self.0.is_closed()
    }

    /// Receives the next complete message from either data channel.
    pub async fn recv(&self) -> Option<Message> {
        self.0.recv().await
    }

    /// Sends a message on the reliable, ordered data channel.
    pub async fn send(&self, payload: &[u8]) -> Result<()> {
        self.0.send(payload).await.map_err(Into::into)
    }

    /// Sends a message on the unreliable data channel.
    pub async fn send_unreliable(&self, payload: &[u8]) -> Result<()> {
        self.0.send_unreliable(payload).await.map_err(Into::into)
    }

    /// Sends a message using the selected data channel.
    pub async fn send_on(&self, channel: Channel, payload: &[u8]) -> Result<()> {
        self.0.send_on(channel, payload).await.map_err(Into::into)
    }

    /// Closes the underlying WebRTC peer connection.
    pub async fn close(&self) {
        self.0.close().await;
    }
}
