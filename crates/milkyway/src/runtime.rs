use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use milkyway_auth::{AuthError, BedrockHandshakeSigner, MojangTokenVerifier, MOJANG_ISSUER};
use milkyway_network::{
    Channel, ClientAuth, ClientIdentity, Jwt, Message, NetworkConfig, NetworkConnection,
    NetworkError, NetworkServer, ServerInfo, TokenVerifier,
};
use milkyway_plugin_host::{PluginAction, PluginHost};
use crate::chat::{ChatHub, Outbound};
use milkyway_protocol::bedrock::{
    TextPacket, TEXT_TYPE_CHAT, encode_available_commands, encode_level_event, encode_update_block,
    decode_inventory_transaction, decode_item_stack_requests, decode_selected_slot,
    encode_container_close, encode_inventory_content, encode_inventory_slot,
    encode_item_stack_response, encode_open_inventory, is_open_inventory_request,
    InventoryTransaction, ItemStackRequest, ItemUse, CONTAINER_CLOSE_PACKET_ID,
    CONTAINER_OPEN_PACKET_ID, INTERACT_PACKET_ID, INVENTORY_CONTENT_PACKET_ID,
    INVENTORY_SLOT_PACKET_ID, INVENTORY_TRANSACTION_PACKET_ID, INVENTORY_WINDOW_ID,
    ITEM_STACK_REQUEST_PACKET_ID, ITEM_STACK_RESPONSE_PACKET_ID, MOB_EQUIPMENT_PACKET_ID,
    UI_WINDOW_ID,
    LEVEL_EVENT_BLOCK_DESTROYED, LEVEL_EVENT_PACKET_ID, LEVEL_EVENT_START_CRACKING,
    LEVEL_EVENT_STOP_CRACKING,
    initial_player_state_packets, AVAILABLE_COMMANDS_PACKET_ID, encode_add_player,
    encode_move_actor, encode_player_list_add, encode_player_list_remove, encode_remove_actor,
    PlayerView, ADD_PLAYER_PACKET_ID, MOVE_ACTOR_ABSOLUTE_PACKET_ID, PLAYER_LIST_PACKET_ID,
    REMOVE_ACTOR_PACKET_ID, COMMAND_REQUEST_PACKET_ID, UPDATE_BLOCK_PACKET_ID,
    PacketViolationWarningPacket,
    BatchCompression, BatchError, BedrockBatch, BedrockPacket, BedrockPacketCodec,
    ClientCacheBlobStatusPacket,
    ClientToServerHandshakePacket, CodecError, CompressionError, DisconnectMessages,
    DisconnectPacket, LoginAuthenticationType, LoginPacket, NetworkSettingsPacket,
    PacketCompressionAlgorithm, PlayStatus, PlayStatusPacket, ProtocolVersion, Reader,
    RequestNetworkSettingsPacket, ResourcePackClientResponse, ResourcePackClientResponsePacket,
    ResourcePackStackPacket, ResourcePacksInfoPacket, SctpRecoveryProfile,
    ServerToClientHandshakePacket, StartGamePacket, LevelSettings, SpawnPosition, Writer,
    PlayerAuthInputPacket, CorrectPlayerMovePredictionPacket, PlayerMovementSettings,
    LevelChunkPacket, NetworkChunkPublisherUpdatePacket, initial_registry_packets, pre_start_game_packets,
    RequestChunkRadiusPacket, ChunkRadiusUpdatedPacket, ServerboundLoadingScreenPacket,
    ServerboundLoadingScreenType, SetLocalPlayerAsInitializedPacket,
};
use milkyway_world::{BlockPos, Dimension, WorldSettings};
use crate::{BlockBreakUpdate, GameWorld, GameWorldError, PlayerSession, PlayerSessionRegistry, SessionError};
use tokio::sync::mpsc;
use tokio::sync::watch;
use tokio::task::{JoinError, JoinSet};
use tokio::time::timeout;

pub type Result<T> = std::result::Result<T, ServerError>;

#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    #[error(transparent)]
    Plugin(#[from] milkyway_plugin_host::PluginHostError),
    #[error(transparent)]
    Network(#[from] NetworkError),
    #[error(transparent)]
    Authentication(#[from] AuthError),
    #[error("failed to read the server identity key: {0}")]
    IdentityKeyIo(#[from] std::io::Error),
    #[error(transparent)]
    Batch(#[from] BatchError),
    #[error(transparent)]
    Codec(#[from] CodecError),
    #[error(transparent)]
    Compression(#[from] CompressionError),
    #[error(transparent)]
    Task(#[from] JoinError),
    #[error(transparent)]
    Session(#[from] SessionError),
    #[error(transparent)]
    GameWorld(#[from] GameWorldError),
    #[error("player entity ID cannot be represented in the StartGame packet")]
    PlayerEntityIdOutOfRange,
    #[error("invalid server configuration: {0}")]
    InvalidConfiguration(&'static str),
    #[error("session timed out while waiting for a packet")]
    SessionTimeout,
    #[error("packet ID {0} cannot be represented in the Bedrock batch header")]
    PacketIdOutOfRange(u32),
    #[error("no Bedrock registry data is available for protocol {0}")]
    MissingRegistryData(u32),
}

#[derive(Debug, Clone)]
pub struct PluginConfig {
    pub runtime_directory: std::path::PathBuf,
    pub plugin_directory: std::path::PathBuf,
}

#[derive(Debug, Clone)]
pub struct ServerConfig {
    pub network: NetworkConfig,
    pub login_timeout: Duration,
    pub idle_timeout: Duration,
    pub shutdown_timeout: Duration,
    pub compression_threshold: u16,
    pub plugins: Option<PluginConfig>,
}

impl ServerConfig {
    pub fn from_bind_address(
        signaling_addr: SocketAddr,
        identity_path: std::path::PathBuf,
        allow_unauthenticated: bool,
    ) -> Self {
        let mut network = NetworkConfig::with_defaults(
            signaling_addr,
            identity_path,
            allow_unauthenticated,
        );
        network.server_info = ServerInfo {
            name: "MilkyWay".to_owned(),
            protocol: ProtocolVersion::V1_26_70.number(),
            version: ProtocolVersion::V1_26_70.game_version().to_owned(),
            level: "MilkyWay".to_owned(),
            players: 0,
            max_players: network.max_connections.min(u32::MAX as usize) as u32,
            game_type: 0,
        };
        Self::new(network)
    }

    pub fn new(network: NetworkConfig) -> Self {
        Self {
            network,
            login_timeout: Duration::from_secs(15),
            idle_timeout: Duration::from_secs(120),
            shutdown_timeout: Duration::from_secs(5),
            compression_threshold: 256,
            plugins: None,
        }
    }
}

pub struct ServerRuntime {
    network: NetworkServer,
    config: ServerConfig,
    auth_refresh_shutdown: Option<watch::Sender<bool>>,
    auth_refresh_task: Option<tokio::task::JoinHandle<()>>,
    auth_verifier: Option<Arc<dyn TokenVerifier>>,
    handshake_signer: Arc<BedrockHandshakeSigner>,
    player_sessions: PlayerSessionRegistry,
    game_world: Arc<GameWorld>,
    chat: ChatHub,
    plugins: Option<Arc<PluginHost>>,
}

impl ServerRuntime {
    pub async fn bind(config: ServerConfig) -> Result<Self> {
        if config.login_timeout.is_zero()
            || config.idle_timeout.is_zero()
            || config.shutdown_timeout.is_zero()
        {
            return Err(ServerError::InvalidConfiguration(
                "login, idle, and shutdown timeouts must be greater than zero",
            ));
        }

        let mut network_config = config.network.clone();
        let verifier = if !network_config.allow_unauthenticated
            && !matches!(
                &network_config.transport.client_auth,
                ClientAuth::Required(_)
            ) {
            Some(MojangTokenVerifier::fetch().await?)
        } else {
            None
        };
        if let Some(verifier) = &verifier {
            network_config.transport.client_auth = ClientAuth::Required(verifier.clone());
        }

        let auth_verifier = match &network_config.transport.client_auth {
            ClientAuth::Required(verifier) | ClientAuth::Optional(verifier) => {
                Some(verifier.clone())
            }
            ClientAuth::Disabled => None,
        };

        let identity_path = network_config.identity_path.clone();
        let network = NetworkServer::bind(network_config).await?;
        let identity_pem = std::fs::read_to_string(identity_path)?;
        let handshake_signer = Arc::new(BedrockHandshakeSigner::from_pkcs8_pem(&identity_pem)?);
        let (auth_refresh_shutdown, auth_refresh_task) = match verifier {
            Some(verifier) => {
                let (shutdown, receiver) = watch::channel(false);
                (Some(shutdown), Some(verifier.spawn_refresh(receiver)))
            }
            None => (None, None),
        };
        let player_sessions = PlayerSessionRegistry::new(1024)?;
        let game_world = Arc::new(GameWorld::new(WorldSettings {
            name: "MilkyWay".to_owned(),
            seed: 0,
            dimension: Dimension::Overworld,
            spawn: BlockPos::new(0, 64, 0),
            max_loaded_chunks: 4096,
        })?);
        let chat = ChatHub::default();
        let (blocks, mut block_changes) = mpsc::channel::<([i32; 3], String)>(BLOCK_QUEUE_CAPACITY);
        let world = game_world.clone();
        let block_hub = chat.clone();
        tokio::spawn(async move {
            while let Some((position, block)) = block_changes.recv().await {
                match world.set_named_block(position, &block).await {
                    Ok(Some(hash)) => block_hub.deliver(None, Outbound::Block { position, hash }),
                    Ok(None) => tracing::warn!(block, "plugin used an unknown block"),
                    Err(error) => tracing::warn!(%error, "plugin block change failed"),
                }
            }
        });
        let plugins = match &config.plugins {
            Some(plugins) => {
                let hub = chat.clone();
                let host = PluginHost::start(
                    &plugins.runtime_directory,
                    &plugins.plugin_directory,
                    Box::new(move |action| match action {
                        PluginAction::Message { target, text } => {
                            if !text.is_empty() {
                                hub.deliver(target.as_deref(), Outbound::Message(text));
                            }
                        }
                        PluginAction::Kick { xuid, reason } => {
                            hub.deliver(Some(&xuid), Outbound::Kick(reason));
                        }
                        PluginAction::SetBlock { position, block } => {
                            if blocks.try_send((position, block)).is_err() {
                                tracing::warn!("dropped a plugin block change because the queue is full");
                            }
                        }
                    }),
                )?;
                Some(Arc::new(host))
            }
            None => None,
        };
        Ok(Self {
            chat,
            plugins,
            network,
            config,
            auth_refresh_shutdown,
            auth_refresh_task,
            auth_verifier,
            handshake_signer,
            player_sessions,
            game_world,
        })
    }

    pub fn local_addr(&self) -> SocketAddr {
        self.network.local_addr()
    }

    pub async fn run(mut self, mut shutdown: watch::Receiver<bool>) -> Result<()> {
        let (session_shutdown, session_shutdown_rx) = watch::channel(false);
        let mut sessions = JoinSet::new();
        let session_config = SessionConfig {
            login_timeout: self.config.login_timeout,
            idle_timeout: self.config.idle_timeout,
            compression_threshold: self.config.compression_threshold,
            auth_verifier: self.auth_verifier.clone(),
            handshake_signer: self.handshake_signer.clone(),
            player_sessions: self.player_sessions.clone(),
            game_world: self.game_world.clone(),
            chat: self.chat.clone(),
            plugins: self.plugins.clone(),
        };

        if *shutdown.borrow() {
            let _ = session_shutdown.send(true);
            self.shutdown_auth_refresh().await;
            self.network.shutdown().await?;
            return Ok(());
        }

        loop {
            tokio::select! {
                biased;

                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        break;
                    }
                }
                joined = sessions.join_next(), if !sessions.is_empty() => {
                    if let Some(joined) = joined {
                        log_session_result(joined);
                    }
                }
                connection = self.network.accept() => {
                    let Some(connection) = connection else {
                        break;
                    };
                    let shutdown_rx = session_shutdown_rx.clone();
                    let config = session_config.clone();
                    sessions.spawn(async move {
                        handle_connection(connection, config, shutdown_rx).await
                    });
                }
            }
        }

        let _ = session_shutdown.send(true);
        let cleanup = async {
            while let Some(joined) = sessions.join_next().await {
                log_session_result(joined);
            }
        };
        if timeout(self.config.shutdown_timeout, cleanup)
            .await
            .is_err()
        {
            sessions.abort_all();
            while let Some(joined) = sessions.join_next().await {
                log_session_result(joined);
            }
        }

        self.shutdown_auth_refresh().await;
        self.network.shutdown().await?;
        Ok(())
    }

    async fn shutdown_auth_refresh(&mut self) {
        if let Some(shutdown) = self.auth_refresh_shutdown.take() {
            let _ = shutdown.send(true);
        }
        if let Some(mut task) = self.auth_refresh_task.take() {
            if timeout(self.config.shutdown_timeout, &mut task)
                .await
                .is_err()
            {
                task.abort();
                let _ = task.await;
            }
        }
    }
}

#[derive(Clone)]
struct SessionConfig {
    login_timeout: Duration,
    idle_timeout: Duration,
    compression_threshold: u16,
    auth_verifier: Option<std::sync::Arc<dyn TokenVerifier>>,
    handshake_signer: Arc<BedrockHandshakeSigner>,
    player_sessions: PlayerSessionRegistry,
    game_world: Arc<GameWorld>,
    chat: ChatHub,
    plugins: Option<Arc<PluginHost>>,
}

async fn handle_connection(
    connection: NetworkConnection,
    config: SessionConfig,
    mut shutdown: watch::Receiver<bool>,
) -> Result<()> {
    let network_id = connection.network_id().to_owned();
    tracing::debug!(network_id = %network_id, "starting Bedrock protocol session");

    let result = run_login_exchange(&connection, &config, &mut shutdown).await;
    if let Some(session) = config.player_sessions.remove_connection(&network_id).await {
        if let Err(error) = config.game_world.remove_player(session.xuid()).await {
            tracing::debug!(%error, "player entity cleanup skipped");
        }
    }
    if let Err(error) = &result {
        tracing::warn!(network_id = %network_id, %error, "Bedrock protocol session ended with an error");
    }

    connection.close().await;
    tracing::debug!(network_id = %network_id, "Bedrock protocol session closed");
    result
}

async fn run_login_exchange(
    connection: &NetworkConnection,
    config: &SessionConfig,
    shutdown: &mut watch::Receiver<bool>,
) -> Result<()> {
    let Some(message) = receive_message_or_disconnect(
        connection,
        shutdown,
        config.login_timeout,
        ProtocolVersion::V1_26_60,
        None,
        "Timed out waiting for RequestNetworkSettings.",
    )
    .await?
    else {
        return Ok(());
    };
    tracing::debug!(
        channel = ?message.channel,
        payload_len = message.payload.len(),
        payload_prefix = %message.payload.iter().take(24).map(|byte| format!("{byte:02x}")).collect::<String>(),
        "received initial Bedrock message"
    );
    if message.channel != Channel::Reliable {
        tracing::warn!(channel = ?message.channel, "initial Bedrock message arrived on the wrong channel");
        send_disconnect(
            connection,
            ProtocolVersion::V1_26_60,
            49,
            "Expected RequestNetworkSettings on the reliable channel.",
            None,
        )
        .await?;
        return Ok(());
    }

    let batch = match BedrockBatch::decode(&message.payload) {
        Ok(batch) => batch,
        Err(error) => {
            tracing::warn!(%error, payload_len = message.payload.len(), "failed to decode initial Bedrock batch");
            send_disconnect(
                connection,
                ProtocolVersion::V1_26_60,
                49,
                "Invalid Bedrock packet batch.",
                None,
            )
            .await?;
            return Ok(());
        }
    };
    let packet_ids = batch.packets().iter().map(|packet| packet.id).collect::<Vec<_>>();
    tracing::debug!(?packet_ids, "decoded initial Bedrock packet batch");
    if batch.packets().len() != 1 || batch.packets()[0].id != 193 {
        tracing::warn!(?packet_ids, "unexpected first Bedrock packet batch");
        send_disconnect(
            connection,
            ProtocolVersion::V1_26_60,
            49,
            "Expected RequestNetworkSettings as the first packet.",
            None,
        )
        .await?;
        return Ok(());
    }

    let mut reader = Reader::new(&batch.packets()[0].payload);
    let request = match RequestNetworkSettingsPacket::decode_payload(
        ProtocolVersion::V1_26_60,
        &mut reader,
    ) {
        Ok(request) => request,
        Err(error) => {
            tracing::warn!(%error, "failed to decode RequestNetworkSettings packet");
            send_disconnect(
                connection,
                ProtocolVersion::V1_26_60,
                49,
                "Invalid RequestNetworkSettings packet.",
                None,
            )
            .await?;
            return Ok(());
        }
    };
    let protocol_number = u32::try_from(request.client_network_version).ok();
    let Some(version) = protocol_number.and_then(ProtocolVersion::from_number) else {
        send_disconnect(
            connection,
            ProtocolVersion::V1_26_60,
            8,
            "This Bedrock protocol version is not supported.",
            None,
        )
        .await?;
        return Ok(());
    };

    let settings = NetworkSettingsPacket {
        compression_threshold: config.compression_threshold,
        compression_algorithm: PacketCompressionAlgorithm::Zlib,
        client_throttle_enabled: false,
        client_throttle_threshold: 0,
        client_throttle_scalar: 0.0,
        sctp_recovery_profile: (version.number() >= 2259).then_some(SctpRecoveryProfile::Default),
    };
    let settings_batch = encode_packet(&settings, version)?;
    connection.send(&settings_batch).await?;

    let compression = BatchCompression::negotiated(
        PacketCompressionAlgorithm::Zlib,
        config.compression_threshold,
    );
    let login_packet = loop {
        let Some(message) = receive_message_or_disconnect(
            connection,
            shutdown,
            config.idle_timeout,
            version,
            Some(&compression),
            "Timed out waiting for Login.",
        )
        .await?
        else {
            return Ok(());
        };
        if message.channel != Channel::Reliable {
            send_disconnect(
                connection,
                version,
                49,
                "Expected Login on the reliable channel.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }

        let decompressed = match compression.decode(&message.payload) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid compressed Bedrock batch.",
                    Some(&compression),
                )
                .await?;
                return Ok(());
            }
        };
        let batch = match BedrockBatch::decode(&decompressed) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid Bedrock packet batch.",
                    Some(&compression),
                )
                .await?;
                return Ok(());
            }
        };

        let mut login_packet = None;
        for packet in batch.packets() {
            match packet.id {
                129 => {
                    let mut cache_reader = Reader::new(&packet.payload);
                    if cache_reader.read_bool().is_err() || !cache_reader.is_empty() {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Invalid ClientCacheStatus packet.",
                            Some(&compression),
                        )
                        .await?;
                        return Ok(());
                    }
                }
                1 if login_packet.is_none() => {
                    login_packet = Some(packet.clone());
                }
                _ => {
                    send_disconnect(
                        connection,
                        version,
                        49,
                        "Expected Login after NetworkSettings.",
                        Some(&compression),
                    )
                    .await?;
                    return Ok(());
                }
            }
        }

        if let Some(packet) = login_packet {
            break packet;
        }
    };

    let mut reader = Reader::new(&login_packet.payload);
    let login = match LoginPacket::decode_payload(version, &mut reader) {
        Ok(login) => login,
        Err(CodecError::VersionFieldMismatch {
            field: "client_network_version",
            ..
        }) => {
            send_disconnect(
                connection,
                version,
                8,
                "Login protocol version does not match the negotiated version.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
        Err(_) => {
            send_disconnect(
                connection,
                version,
                53,
                "Invalid Login packet.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
    };
    let authenticated = match authenticate_login(
        &login,
        connection.identity(),
        config.auth_verifier.as_deref(),
    ) {
        Ok(authenticated) => authenticated,
        Err(reason) => {
            send_disconnect(connection, version, 46, reason, Some(&compression)).await?;
            return Ok(());
        }
    };

    let player_session = match PlayerSession::new(
        authenticated.xuid.clone(),
        authenticated.display_name.clone(),
        connection.network_id().to_owned(),
        version.number(),
    ) {
        Ok(session) => session,
        Err(error) => {
            send_disconnect(
                connection,
                version,
                46,
                "Authenticated player identity is invalid.",
                Some(&compression),
            )
            .await?;
            tracing::warn!(%error, "rejected invalid player session identity");
            return Ok(());
        }
    };
    if let Err(error) = config.player_sessions.insert(player_session).await {
        send_disconnect(
            connection,
            version,
            46,
            "This player already has an active session or the server is full.",
            Some(&compression),
        )
        .await?;
        tracing::debug!(%error, "rejected player session registration");
        return Ok(());
    }

    tracing::info!("Bedrock player authentication and client data verified");

    let handshake = ServerToClientHandshakePacket {
        token: config.handshake_signer.create_token()?,
    };
    let handshake_batch = encode_packet(&handshake, version)?;
    connection
        .send(&compression.encode(&handshake_batch)?)
        .await?;

    let Some(message) = receive_message_or_disconnect(
        connection,
        shutdown,
        config.idle_timeout,
        version,
        Some(&compression),
        "Timed out waiting for ClientToServerHandshake.",
    )
    .await?
    else {
        return Ok(());
    };
    if message.channel != Channel::Reliable {
        send_disconnect(
            connection,
            version,
            49,
            "Expected ClientToServerHandshake on the reliable channel.",
            Some(&compression),
        )
        .await?;
        return Ok(());
    }

    let decompressed = match compression.decode(&message.payload) {
        Ok(batch) => batch,
        Err(_) => {
            send_disconnect(
                connection,
                version,
                49,
                "Invalid compressed handshake response.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
    };
    let batch = match BedrockBatch::decode(&decompressed) {
        Ok(batch) => batch,
        Err(_) => {
            send_disconnect(
                connection,
                version,
                49,
                "Invalid handshake response batch.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
    };
    if batch.packets().len() != 1 || batch.packets()[0].id != 4 {
        send_disconnect(
            connection,
            version,
            49,
            "Expected ClientToServerHandshake after ServerToClientHandshake.",
            Some(&compression),
        )
        .await?;
        return Ok(());
    }
    let mut reader = Reader::new(&batch.packets()[0].payload);
    if ClientToServerHandshakePacket::decode_payload(version, &mut reader).is_err() {
        send_disconnect(
            connection,
            version,
            49,
            "Invalid ClientToServerHandshake packet.",
            Some(&compression),
        )
        .await?;
        return Ok(());
    }

    // NetherNet already encrypts the data channel with DTLS. The client
    // acknowledges the Bedrock handshake without enabling the RakNet AES layer.
    send_packet(
        connection,
        &PlayStatusPacket {
            status: PlayStatus::LoginSuccess,
        },
        version,
        Some(&compression),
    )
    .await?;

    send_packet(
        connection,
        &ResourcePacksInfoPacket::default(),
        version,
        Some(&compression),
    )
    .await?;

    let Some(response) = receive_packet(
        connection,
        shutdown,
        config.idle_timeout,
        version,
        &compression,
        ResourcePackClientResponsePacket::ID as u16,
        "Timed out waiting for ResourcePackClientResponse.",
    )
    .await?
    else {
        return Ok(());
    };
    let mut reader = Reader::new(&response.payload);
    let response = match ResourcePackClientResponsePacket::decode_payload(version, &mut reader) {
        Ok(response) => response.response,
        Err(_) => {
            send_disconnect(
                connection,
                version,
                49,
                "Invalid ResourcePackClientResponse packet.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
    };

    match response {
        ResourcePackClientResponse::Cancel => {
            send_disconnect(
                connection,
                version,
                46,
                "Client cancelled resource pack negotiation.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
        ResourcePackClientResponse::Downloading { pack_ids } => {
            if !pack_ids.is_empty() {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Client requested resource packs that are not available.",
                    Some(&compression),
                )
                .await?;
                return Ok(());
            }
            let Some(packet) = receive_packet(
                connection,
                shutdown,
                config.idle_timeout,
                version,
                &compression,
                ResourcePackClientResponsePacket::ID as u16,
                "Timed out waiting for resource pack download completion.",
            )
            .await?
            else {
                return Ok(());
            };
            let mut reader = Reader::new(&packet.payload);
            if !matches!(
                ResourcePackClientResponsePacket::decode_payload(version, &mut reader)
                    .map(|packet| packet.response),
                Ok(ResourcePackClientResponse::DownloadingFinished)
            ) {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid resource pack download completion response.",
                    Some(&compression),
                )
                .await?;
                return Ok(());
            }
        }
        ResourcePackClientResponse::DownloadingFinished => {}
        ResourcePackClientResponse::ResourcePackStackFinished => {
            send_disconnect(
                connection,
                version,
                49,
                "Unexpected resource pack stack completion.",
                Some(&compression),
            )
            .await?;
            return Ok(());
        }
    }

    let stack = ResourcePackStackPacket {
        base_game_version: version.game_version().to_owned(),
        ..ResourcePackStackPacket::default()
    };
    send_packet(connection, &stack, version, Some(&compression)).await?;

    let Some(response) = receive_packet(
        connection,
        shutdown,
        config.idle_timeout,
        version,
        &compression,
        ResourcePackClientResponsePacket::ID as u16,
        "Timed out waiting for resource pack stack completion.",
    )
    .await?
    else {
        return Ok(());
    };
    let mut reader = Reader::new(&response.payload);
    if !matches!(
        ResourcePackClientResponsePacket::decode_payload(version, &mut reader)
            .map(|packet| packet.response),
        Ok(ResourcePackClientResponse::ResourcePackStackFinished)
    ) {
        send_disconnect(
            connection,
            version,
            49,
            "Expected ResourcePackStackFinished response.",
            Some(&compression),
        )
        .await?;
        return Ok(());
    }

    let entity_id = match config.game_world.spawn_player(&authenticated.xuid).await {
        Ok(entity_id) => entity_id,
        Err(error) => {
            send_disconnect(
                connection,
                version,
                46,
                "The server could not create the player entity.",
                Some(&compression),
            )
            .await?;
            return Err(error.into());
        }
    };
    let player = config
        .game_world
        .player_entity(&authenticated.xuid)
        .await
        .ok_or(GameWorldError::PlayerNotSpawned(authenticated.xuid.clone()))?;
    let entity_unique_id = i64::try_from(entity_id.0)
        .map_err(|_| ServerError::PlayerEntityIdOutOfRange)?;
    let position = player.transform().position;
    let settings = config.game_world.world().settings();
    let dimension_id = match settings.dimension {
        Dimension::Overworld => 0,
        Dimension::Nether => 1,
        Dimension::End => 2,
    };
    let mut start_game = StartGamePacket::default();
    start_game.entity_unique_id = entity_unique_id;
    start_game.entity_runtime_id = player.runtime_id().0;
    start_game.position = [position.x, position.y + PLAYER_EYE_HEIGHT, position.z];
    start_game.block_network_ids_are_hashes = true;
    start_game.settings = LevelSettings {
        dimension: dimension_id,
        default_spawn: SpawnPosition {
            x: settings.spawn.x,
            y: settings.spawn.y,
            z: settings.spawn.z,
        },
        ..LevelSettings::default()
    };
    start_game.settings.player_permissions = 1;
    start_game.enable_item_stack_net_manager = true;
    start_game.level_name = settings.name.clone();
    start_game.server_version = version.game_version().to_owned();
    start_game.movement_settings = PlayerMovementSettings {
        rewind_history_size: 20,
        server_authoritative_block_breaking: true,
    };
    start_game.settings.base_game_version = version.game_version().to_owned();
    for &(packet_id, payload) in pre_start_game_packets() {
        send_raw_packet(connection, packet_id, payload.to_vec(), &compression).await?;
    }
    send_packet(connection, &start_game, version, Some(&compression)).await?;

    let registry_packets = initial_registry_packets(version)
        .ok_or(ServerError::MissingRegistryData(version.number()))?;
    for &(packet_id, payload) in registry_packets {
        send_raw_packet(connection, packet_id, payload.to_vec(), &compression).await?;
    }

    let Some(view_radius) = receive_initial_world_requests(
        connection,
        shutdown,
        config.idle_timeout,
        version,
        &compression,
    )
    .await?
    else {
        return Ok(());
    };

    let initial_chunks = config.game_world.chunk_packets_around(position, view_radius).await?;
    let mut chunk_stream = ChunkStreamState::new(position, view_radius);
    send_chunk_publisher_update(connection, position, view_radius, version, &compression).await?;
    for chunk_packet in initial_chunks {
        send_packet(connection, &chunk_packet, version, Some(&compression)).await?;
    }

    for (packet_id, payload) in initial_player_state_packets(player.runtime_id().0, entity_unique_id)? {
        send_raw_packet(connection, packet_id, payload, &compression).await?;
    }
    send_inventory(connection, config, &authenticated.xuid, &compression).await?;

    send_packet(
        connection,
        &PlayStatusPacket {
            status: PlayStatus::PlayerSpawn,
        },
        version,
        Some(&compression),
    )
    .await?;

    if !receive_initial_world_completion(
        connection,
        shutdown,
        config.idle_timeout,
        version,
        &compression,
        player.runtime_id().0,
    )
    .await?
    {
        return Ok(());
    }
    tracing::info!("Bedrock player entered the initial world session");
    let name = authenticated
        .display_name
        .as_deref()
        .unwrap_or(&authenticated.xuid);
    let mut outbox = config.chat.join(&authenticated.xuid);
    let mut uuid = [0; 16];
    for (target, source) in uuid.iter_mut().rev().zip(authenticated.xuid.bytes().rev()) {
        *target = source;
    }
    uuid[0] = 0x4D;
    config.chat.show(PlayerView {
        uuid,
        runtime_id: player.runtime_id().0,
        unique_id: entity_unique_id,
        name: name.to_owned(),
        xuid: authenticated.xuid.clone(),
        position: [position.x, position.y, position.z],
        pitch: 0.0,
        yaw: 0.0,
        head_yaw: 0.0,
        on_ground: true,
    });
    if let Some(plugins) = &config.plugins {
        plugins.join(&authenticated.xuid, name).await;
    }
    let result = run_play_session(
        connection,
        config,
        shutdown,
        version,
        &compression,
        &authenticated.xuid,
        name,
        view_radius,
        &mut chunk_stream,
        &mut outbox,
    )
    .await;
    config.chat.leave(&authenticated.xuid);
    if let Some(plugins) = &config.plugins {
        plugins.quit(&authenticated.xuid).await;
    }
    result
}

const PLAYER_CHUNK_VIEW_RADIUS: i32 = 2;
const BLOCK_QUEUE_CAPACITY: usize = 4096;
const MAX_CHAT_CHARACTERS: usize = 512;
const PLAYER_EYE_HEIGHT: f32 = 1.62;

async fn receive_initial_world_requests(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    idle_timeout: Duration,
    version: ProtocolVersion,
    compression: &BatchCompression,
) -> Result<Option<i32>> {
    let mut requested_radius = None;
    let mut loading_screen_started = false;

    while requested_radius.is_none() || !loading_screen_started {
        let Some(batch) = receive_bootstrap_batch(
            connection,
            shutdown,
            idle_timeout,
            version,
            compression,
            "Timed out waiting for initial world setup.",
        )
        .await?
        else {
            return Ok(None);
        };

        for packet in batch.packets() {
            match packet.id {
                id if id == RequestChunkRadiusPacket::ID as u16 && requested_radius.is_none() => {
                    let mut reader = Reader::new(&packet.payload);
                    let request = match RequestChunkRadiusPacket::decode_payload(version, &mut reader) {
                        Ok(request) if reader.is_empty() => request,
                        _ => {
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Invalid RequestChunkRadius packet.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(None);
                        }
                    };
                    let client_limit = if request.max_radius == 0 {
                        PLAYER_CHUNK_VIEW_RADIUS
                    } else {
                        i32::from(request.max_radius)
                    };
                    let radius = request.radius.min(client_limit).min(PLAYER_CHUNK_VIEW_RADIUS);
                    send_packet(
                        connection,
                        &ChunkRadiusUpdatedPacket { radius },
                        version,
                        Some(compression),
                    )
                    .await?;
                    requested_radius = Some(radius);
                }
                id if id == ServerboundLoadingScreenPacket::ID as u16 && !loading_screen_started => {
                    let mut reader = Reader::new(&packet.payload);
                    let loading_screen = match ServerboundLoadingScreenPacket::decode_payload(version, &mut reader) {
                        Ok(packet) if reader.is_empty() => packet,
                        _ => {
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Invalid initial loading screen packet.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(None);
                        }
                    };
                    if loading_screen.loading_screen_type != ServerboundLoadingScreenType::StartLoadingScreen
                        || loading_screen.loading_screen_id.is_some()
                    {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Expected the initial StartLoadingScreen packet without an ID.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(None);
                    }
                    loading_screen_started = true;
                }
                id => tracing::debug!(id, "ignored packet during initial world setup"),
            }
        }
    }

    Ok(requested_radius)
}

async fn receive_initial_world_completion(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    idle_timeout: Duration,
    version: ProtocolVersion,
    compression: &BatchCompression,
    expected_runtime_id: u64,
) -> Result<bool> {
    let mut initialized = false;
    let mut loading_screen_ended = false;

    while !initialized || !loading_screen_ended {
        let Some(batch) = receive_bootstrap_batch(
            connection,
            shutdown,
            idle_timeout,
            version,
            compression,
            "Timed out waiting for the client to finish world initialization.",
        )
        .await?
        else {
            return Ok(false);
        };

        for packet in batch.packets() {
            match packet.id {
                id if id == SetLocalPlayerAsInitializedPacket::ID as u16 && !initialized => {
                    let mut reader = Reader::new(&packet.payload);
                    let runtime_id = match SetLocalPlayerAsInitializedPacket::decode_payload(
                        version,
                        &mut reader,
                    ) {
                        Ok(packet) if reader.is_empty() => packet.runtime_entity_id,
                        _ => {
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Invalid SetLocalPlayerAsInitialized packet.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(false);
                        }
                    };
                    if runtime_id != expected_runtime_id {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "SetLocalPlayerAsInitialized referenced an unknown player.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(false);
                    }
                    initialized = true;
                }
                id if id == ServerboundLoadingScreenPacket::ID as u16 && !loading_screen_ended => {
                    let mut reader = Reader::new(&packet.payload);
                    let loading_screen = match ServerboundLoadingScreenPacket::decode_payload(version, &mut reader) {
                        Ok(packet) if reader.is_empty() => packet,
                        _ => {
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Invalid loading screen completion packet.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(false);
                        }
                    };
                    if loading_screen.loading_screen_type != ServerboundLoadingScreenType::EndLoadingScreen
                        || loading_screen.loading_screen_id.is_some()
                    {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Expected the initial EndLoadingScreen packet without an ID.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(false);
                    }
                    loading_screen_ended = true;
                }
                id => tracing::debug!(id, "ignored packet during world initialization"),
            }
        }
    }

    Ok(true)
}

async fn receive_bootstrap_batch(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    idle_timeout: Duration,
    version: ProtocolVersion,
    compression: &BatchCompression,
    timeout_message: &str,
) -> Result<Option<BedrockBatch>> {
    let Some(message) = receive_message_or_disconnect(
        connection,
        shutdown,
        idle_timeout,
        version,
        Some(compression),
        timeout_message,
    )
    .await?
    else {
        return Ok(None);
    };

    if message.channel != Channel::Reliable {
        send_disconnect(
            connection,
            version,
            49,
            "Expected initial world setup packets on the reliable channel.",
            Some(compression),
        )
        .await?;
        return Ok(None);
    }

    let decompressed = match compression.decode(&message.payload) {
        Ok(payload) => payload,
        Err(_) => {
            send_disconnect(
                connection,
                version,
                49,
                "Invalid compressed initial world setup batch.",
                Some(compression),
            )
            .await?;
            return Ok(None);
        }
    };
    let batch = match BedrockBatch::decode(&decompressed) {
        Ok(batch) => batch,
        Err(_) => {
            send_disconnect(
                connection,
                version,
                49,
                "Invalid initial world setup batch.",
                Some(compression),
            )
            .await?;
            return Ok(None);
        }
    };
    let packet_ids = batch.packets().iter().map(|packet| packet.id).collect::<Vec<_>>();
    tracing::debug!(?packet_ids, "received initial world setup packet batch");

    let mut packets = Vec::with_capacity(batch.packets().len());
    for packet in batch.packets() {
        if packet.id == ClientCacheBlobStatusPacket::ID as u16 {
            let mut reader = Reader::new(&packet.payload);
            if ClientCacheBlobStatusPacket::decode_payload(version, &mut reader).is_err() {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid ClientCacheBlobStatus packet.",
                    Some(compression),
                )
                .await?;
                return Ok(None);
            }
            tracing::trace!("ignored ClientCacheBlobStatus because blob caching is disabled");
            continue;
        }
        if packet.id == PacketViolationWarningPacket::ID as u16 {
            log_violation_warning(version, &packet.payload);
            continue;
        }
        packets.push(packet.clone());
    }

    Ok(Some(BedrockBatch::from_packets(packets)))
}

async fn send_chunk_publisher_update(
    connection: &NetworkConnection,
    position: milkyway_entity::Vec3,
    view_radius: i32,
    version: ProtocolVersion,
    compression: &BatchCompression,
) -> Result<()> {
    let packet = NetworkChunkPublisherUpdatePacket {
        position: [
            position.x.floor() as i32,
            position.y.floor() as i32,
            position.z.floor() as i32,
        ],
        radius: (view_radius as u32 * 2 + 1) * 16,
        saved_chunks: Vec::new(),
    };
    send_packet(connection, &packet, version, Some(compression)).await
}

struct ChunkStreamState {
    center: (i32, i32),
    visible_chunks: HashSet<(i32, i32)>,
}

impl ChunkStreamState {
    fn new(position: milkyway_entity::Vec3, view_radius: i32) -> Self {
        let center = Self::center(position);
        let diameter = (view_radius as usize).saturating_mul(2).saturating_add(1);
        let mut visible_chunks = HashSet::with_capacity(diameter.saturating_mul(diameter));
        for z in -view_radius..=view_radius {
            for x in -view_radius..=view_radius {
                visible_chunks.insert((center.0 + x, center.1 + z));
            }
        }
        Self {
            center,
            visible_chunks,
        }
    }

    fn advance(
        &mut self,
        position: milkyway_entity::Vec3,
        packets: Vec<LevelChunkPacket>,
    ) -> Vec<LevelChunkPacket> {
        let center = Self::center(position);
        if center == self.center {
            return Vec::new();
        }

        let mut next_visible = HashSet::with_capacity(25);
        let mut new_packets = Vec::with_capacity(10);
        for packet in packets {
            let chunk = (packet.chunk_x, packet.chunk_z);
            next_visible.insert(chunk);
            if !self.visible_chunks.contains(&chunk) {
                new_packets.push(packet);
            }
        }

        self.center = center;
        self.visible_chunks = next_visible;
        new_packets
    }

    fn center(position: milkyway_entity::Vec3) -> (i32, i32) {
        (
            (position.x.floor() as i32).div_euclid(16),
            (position.z.floor() as i32).div_euclid(16),
        )
    }
}

async fn run_play_session(
    connection: &NetworkConnection,
    config: &SessionConfig,
    shutdown: &mut watch::Receiver<bool>,
    version: ProtocolVersion,
    compression: &BatchCompression,
    xuid: &str,
    name: &str,
    view_radius: i32,
    chunk_stream: &mut ChunkStreamState,
    outbox: &mut mpsc::Receiver<Outbound>,
) -> Result<()> {
    if let Some(plugins) = config.plugins.as_ref().filter(|plugins| !plugins.commands().is_empty()) {
        let payload = encode_available_commands(version, plugins.commands())?;
        send_raw_packet(connection, AVAILABLE_COMMANDS_PACKET_ID, payload, compression).await?;
    }
    let mut inventory_open = false;
    loop {
        let received = {
            let receive = receive_message_or_disconnect(
                connection,
                shutdown,
                config.idle_timeout,
                version,
                Some(compression),
                "Timed out while waiting for player input.",
            );
            tokio::pin!(receive);
            loop {
                tokio::select! {
                    received = &mut receive => break received?,
                    Some(outbound) = outbox.recv() => match outbound {
                        Outbound::Message(message) => {
                            send_packet(connection, &TextPacket::raw(message), version, Some(compression)).await?;
                        }
                        Outbound::Block { position, hash } => {
                            let payload = encode_update_block(position, hash)?;
                            send_raw_packet(connection, UPDATE_BLOCK_PACKET_ID, payload, compression).await?;
                        }
                        Outbound::LevelEvent { event, position, data } => {
                            let payload = encode_level_event(event, position, data)?;
                            send_raw_packet(connection, LEVEL_EVENT_PACKET_ID, payload, compression).await?;
                        }
                        Outbound::Spawn(player) => {
                            let list = encode_player_list_add(&player)?;
                            send_raw_packet(connection, PLAYER_LIST_PACKET_ID, list, compression).await?;
                            let spawn = encode_add_player(&player)?;
                            send_raw_packet(connection, ADD_PLAYER_PACKET_ID, spawn, compression).await?;
                        }
                        Outbound::Move(player) => {
                            let payload = encode_move_actor(&player)?;
                            send_raw_packet(connection, MOVE_ACTOR_ABSOLUTE_PACKET_ID, payload, compression).await?;
                        }
                        Outbound::Despawn { uuid, unique_id } => {
                            let actor = encode_remove_actor(unique_id)?;
                            send_raw_packet(connection, REMOVE_ACTOR_PACKET_ID, actor, compression).await?;
                            let list = encode_player_list_remove(&uuid)?;
                            send_raw_packet(connection, PLAYER_LIST_PACKET_ID, list, compression).await?;
                        }
                        Outbound::Kick(reason) => {
                            send_disconnect(connection, version, 46, &reason, Some(compression)).await?;
                            return Ok(());
                        }
                    },
                }
            }
        };
        let Some(message) = received
        else {
            return Ok(());
        };

        if message.channel != Channel::Reliable {
            send_disconnect(
                connection,
                version,
                49,
                "Expected gameplay input on the reliable channel.",
                Some(compression),
            )
            .await?;
            return Ok(());
        }

        let decompressed = match compression.decode(&message.payload) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid compressed gameplay packet.",
                    Some(compression),
                )
                .await?;
                return Ok(());
            }
        };
        let batch = match BedrockBatch::decode(&decompressed) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid gameplay packet batch.",
                    Some(compression),
                )
                .await?;
                return Ok(());
            }
        };

        for packet in batch.packets() {
            match packet.id {
                144 => {
                    let mut input = match PlayerAuthInputPacket::decode(version, &packet.payload) {
                        Ok(input) => input,
                        Err(CodecError::UnsupportedPacketFeature(feature)) => {
                            tracing::debug!(feature, "ignored player input with an unsupported feature");
                            continue;
                        }
                        Err(error) => {
                            tracing::debug!(%error, "Rejected malformed or unsupported PlayerAuthInput packet");
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Unsupported or malformed player input.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(());
                        }
                    };
                    input.position.y -= PLAYER_EYE_HEIGHT;
                    let movement = match config.game_world.apply_player_input(xuid, &input).await {
                        Ok(movement) => movement,
                        Err(error) => {
                            tracing::debug!(%error, "Rejected invalid player movement input");
                            send_disconnect(
                                connection,
                                version,
                                49,
                                "Invalid player movement input.",
                                Some(compression),
                            )
                            .await?;
                            return Ok(());
                        }
                    };
                    config.chat.relocate(
                        xuid,
                        [movement.position.x, movement.position.y, movement.position.z],
                        [movement.rotation.pitch, movement.rotation.yaw, input.head_rotation],
                        movement.on_ground,
                    );
                    if let Some(item_use) = &input.item_use {
                        use_item(connection, config, xuid, item_use, compression).await?;
                    }
                    if let Some(request) = &input.item_stack_request {
                        answer_item_request(connection, config, xuid, request, compression).await?;
                    }
                    if !input.block_actions.is_empty() {
                        let updates = config
                            .game_world
                            .apply_block_actions(xuid, &input.block_actions, input.client_tick)
                            .await?;
                        for update in updates {
                            if let BlockBreakUpdate::Collected { slot, item } = &update {
                                let payload = encode_inventory_slot(INVENTORY_WINDOW_ID, *slot, Some(item))?;
                                send_raw_packet(connection, INVENTORY_SLOT_PACKET_ID, payload, compression).await?;
                            }
                            publish_block_break(&config.chat, xuid, update);
                        }
                    }

                    let center = ChunkStreamState::center(movement.position);
                    if center != chunk_stream.center {
                        send_chunk_publisher_update(
                            connection,
                            movement.position,
                            view_radius,
                            version,
                            compression,
                        )
                        .await?;
                        let chunks = config
                            .game_world
                            .chunk_packets_around(movement.position, view_radius)
                            .await?;
                        for chunk_packet in chunk_stream.advance(movement.position, chunks) {
                            send_packet(connection, &chunk_packet, version, Some(compression))
                                .await?;
                        }
                    }

                    if movement.corrected {
                        let correction = CorrectPlayerMovePredictionPacket {
                            position: [
                                movement.position.x,
                                movement.position.y + PLAYER_EYE_HEIGHT,
                                movement.position.z,
                            ],
                            position_delta: [
                                movement.velocity.x,
                                movement.velocity.y,
                                movement.velocity.z,
                            ],
                            rotation: [movement.rotation.pitch, movement.rotation.yaw],
                            on_ground: movement.on_ground,
                            tick: movement.tick,
                        };
                        send_packet(connection, &correction, version, Some(compression)).await?;
                    }
                }
                id if id == ClientCacheBlobStatusPacket::ID as u16 => {
                    let mut reader = Reader::new(&packet.payload);
                    if ClientCacheBlobStatusPacket::decode_payload(version, &mut reader).is_err() {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Invalid ClientCacheBlobStatus packet.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(());
                    }
                }
                id if id == PacketViolationWarningPacket::ID as u16 => {
                    log_violation_warning(version, &packet.payload);
                }
                id if id == TextPacket::ID as u16 => {
                    let mut reader = Reader::new(&packet.payload);
                    let Ok(text) = TextPacket::decode_payload(version, &mut reader) else {
                        tracing::debug!("ignored unsupported text packet");
                        continue;
                    };
                    let message = text.message.trim();
                    if text.text_type != TEXT_TYPE_CHAT
                        || message.is_empty()
                        || message.chars().count() > MAX_CHAT_CHARACTERS
                    {
                        continue;
                    }
                    let message = match &config.plugins {
                        Some(plugins) => plugins.chat(xuid, message).await,
                        None => Some(message.to_owned()),
                    };
                    if let Some(message) = message {
                        config.chat.deliver(None, Outbound::Message(format!("<{name}> {message}")));
                    }
                }
                INVENTORY_TRANSACTION_PACKET_ID => match decode_inventory_transaction(&packet.payload) {
                    Ok(InventoryTransaction::Use(item_use)) => {
                        use_item(connection, config, xuid, &item_use, compression).await?;
                    }
                    Ok(InventoryTransaction::Other) => {
                        send_inventory(connection, config, xuid, compression).await?;
                    }
                    Err(error) => tracing::debug!(%error, "ignored malformed inventory transaction"),
                },
                MOB_EQUIPMENT_PACKET_ID => match decode_selected_slot(&packet.payload) {
                    Ok(Some(slot)) => {
                        if !config.game_world.select_hotbar_slot(xuid, slot).await {
                            tracing::debug!(slot, "ignored invalid hotbar slot");
                        }
                    }
                    Ok(None) => {}
                    Err(error) => tracing::debug!(%error, "ignored malformed equipment packet"),
                },
                ITEM_STACK_REQUEST_PACKET_ID => match decode_item_stack_requests(&packet.payload) {
                    Ok(requests) => {
                        for request in requests {
                            answer_item_request(connection, config, xuid, &request, compression).await?;
                        }
                    }
                    Err(error) => tracing::debug!(%error, "ignored malformed item stack request"),
                },
                INTERACT_PACKET_ID => {
                    if is_open_inventory_request(&packet.payload) && !inventory_open {
                        let Some(player) = config.game_world.player_entity(xuid).await else {
                            continue;
                        };
                        let position = player.transform().position;
                        let payload = encode_open_inventory([
                            position.x.floor() as i32,
                            position.y.floor() as i32,
                            position.z.floor() as i32,
                        ])?;
                        send_raw_packet(connection, CONTAINER_OPEN_PACKET_ID, payload, compression).await?;
                        inventory_open = true;
                    }
                }
                CONTAINER_CLOSE_PACKET_ID => {
                    inventory_open = false;
                    if config.game_world.stow_cursor(xuid).await {
                        send_inventory(connection, config, xuid, compression).await?;
                    }
                    if let Some(payload) = encode_container_close(&packet.payload) {
                        send_raw_packet(connection, CONTAINER_CLOSE_PACKET_ID, payload, compression).await?;
                    }
                }
                id if id == COMMAND_REQUEST_PACKET_ID => {
                    let mut reader = Reader::new(&packet.payload);
                    let Ok(line) = reader.read_string() else {
                        tracing::debug!("ignored malformed command request");
                        continue;
                    };
                    if line.chars().count() > MAX_CHAT_CHARACTERS {
                        continue;
                    }
                    let handled = match &config.plugins {
                        Some(plugins) => plugins.execute(xuid, &line).await,
                        None => false,
                    };
                    if !handled {
                        config.chat.deliver(Some(xuid), Outbound::Message("Unknown command".to_owned()));
                    }
                }
                5 => return Ok(()),
                id => tracing::trace!(id, "ignored gameplay packet"),
            }
        }
    }
}

async fn send_inventory(
    connection: &NetworkConnection,
    config: &SessionConfig,
    xuid: &str,
    compression: &BatchCompression,
) -> Result<()> {
    let items = config.game_world.inventory_items(xuid).await;
    let content = encode_inventory_content(INVENTORY_WINDOW_ID, &items)?;
    send_raw_packet(connection, INVENTORY_CONTENT_PACKET_ID, content, compression).await?;
    let cursor = config.game_world.cursor_item(xuid).await;
    let cursor = encode_inventory_slot(UI_WINDOW_ID, 0, cursor.as_ref())?;
    send_raw_packet(connection, INVENTORY_SLOT_PACKET_ID, cursor, compression).await
}

async fn answer_item_request(
    connection: &NetworkConnection,
    config: &SessionConfig,
    xuid: &str,
    request: &ItemStackRequest,
    compression: &BatchCompression,
) -> Result<()> {
    let changes = config.game_world.apply_item_request(xuid, request).await;
    let response = encode_item_stack_response(request.id, changes.as_deref())?;
    send_raw_packet(connection, ITEM_STACK_RESPONSE_PACKET_ID, response, compression).await?;
    if changes.is_none() {
        tracing::debug!(request_id = request.id, actions = ?request.actions, "rejected item stack request");
        send_inventory(connection, config, xuid, compression).await?;
    }
    Ok(())
}

async fn use_item(
    connection: &NetworkConnection,
    config: &SessionConfig,
    xuid: &str,
    item_use: &ItemUse,
    compression: &BatchCompression,
) -> Result<()> {
    let Some(placement) = config.game_world.place_block(xuid, item_use).await? else {
        return Ok(());
    };
    let slot = encode_inventory_slot(INVENTORY_WINDOW_ID, placement.slot, placement.item.as_ref())?;
    send_raw_packet(connection, INVENTORY_SLOT_PACKET_ID, slot, compression).await?;
    if let Some((position, hash)) = placement.placed {
        config.chat.deliver(None, Outbound::Block { position, hash });
    }
    if let Some((position, hash)) = placement.restored {
        config.chat.deliver(Some(xuid), Outbound::Block { position, hash });
    }
    Ok(())
}

fn publish_block_break(chat: &ChatHub, xuid: &str, update: BlockBreakUpdate) {
    match update {
        BlockBreakUpdate::Started { position, ticks } => chat.deliver(None, Outbound::LevelEvent {
            event: LEVEL_EVENT_START_CRACKING,
            position,
            data: i32::try_from(65_535 / ticks.max(1)).unwrap_or(i32::MAX),
        }),
        BlockBreakUpdate::Stopped { position } => chat.deliver(None, Outbound::LevelEvent {
            event: LEVEL_EVENT_STOP_CRACKING,
            position,
            data: 0,
        }),
        BlockBreakUpdate::Broken { position, previous, hash } => {
            chat.deliver(None, Outbound::Block { position, hash });
            chat.deliver(None, Outbound::LevelEvent {
                event: LEVEL_EVENT_BLOCK_DESTROYED,
                position,
                data: previous as i32,
            });
        }
        BlockBreakUpdate::Rejected { position, hash } => {
            chat.deliver(Some(xuid), Outbound::Block { position, hash });
        }
        BlockBreakUpdate::Collected { .. } => {}
    }
}

fn log_violation_warning(version: ProtocolVersion, payload: &[u8]) {
    let mut reader = Reader::new(payload);
    let Ok(warning) = PacketViolationWarningPacket::decode_payload(version, &mut reader) else {
        tracing::warn!("client sent a malformed PacketViolationWarning");
        return;
    };
    tracing::warn!(
        packet_id = warning.packet_id,
        violation_type = warning.violation_type,
        severity = warning.severity,
        context = %warning.context,
        "client rejected a server packet"
    );
}

fn is_mojang_identity_domain(domain: &str) -> bool {
    domain
        .trim_end_matches('/')
        .eq_ignore_ascii_case(MOJANG_ISSUER.trim_end_matches('/'))
}

#[derive(Debug)]
struct AuthenticatedLogin {
    xuid: String,
    display_name: Option<String>,
}

fn authenticate_login(
    login: &LoginPacket,
    connection_identity: Option<&ClientIdentity>,
    verifier: Option<&dyn TokenVerifier>,
) -> std::result::Result<AuthenticatedLogin, &'static str> {
    let identity = connection_identity.ok_or("Client identity is not verified.")?;
    if !is_mojang_identity_domain(&identity.domain) {
        return Err("Client identity provider is not trusted.");
    }

    let verifier = verifier.ok_or("Login authentication verifier is unavailable.")?;
    let envelope = login
        .tokens
        .parse_identity_envelope()
        .map_err(|_| "Invalid login identity envelope.")?;
    if envelope.authentication_type != LoginAuthenticationType::Full || envelope.token.is_empty() {
        return Err("Only full authenticated Bedrock accounts are supported.");
    }

    let claims = verifier
        .verify(&envelope.token)
        .map_err(|_| "Login GameServerToken validation failed.")?;
    if claims.get("cpk") != identity.claims.get("cpk") {
        return Err("Login token does not match the authenticated signaling identity.");
    }

    let xuid = claim_string(&claims, &["xuid", "xid"])
        .ok_or("Login GameServerToken is missing the Xbox user ID.")?;
    if identity.xuid().as_deref() != Some(xuid.as_str()) {
        return Err("Login token belongs to a different Xbox account.");
    }

    let display_name = claim_string(&claims, &["xname", "displayName", "gamertag", "name"]);
    if let Some(display_name) = &display_name {
        if identity.display_name().as_deref() != Some(display_name.as_str()) {
            return Err("Login token display name does not match the signaling identity.");
        }
    }

    let client_jwt = Jwt::parse(&login.tokens.client).map_err(|_| "Invalid client-data JWT.")?;
    if client_jwt.alg() != identity.public_key.alg() {
        return Err("Client-data JWT uses an unexpected signature algorithm.");
    }
    client_jwt
        .verify_signature(&identity.public_key)
        .map_err(|_| "Client-data JWT signature is invalid.")?;
    client_jwt
        .validate_time(60)
        .map_err(|_| "Client-data JWT is expired or not active yet.")?;
    Ok(AuthenticatedLogin { xuid, display_name })
}

fn claim_string(claims: &serde_json::Value, names: &[&str]) -> Option<String> {
    fn find(object: &serde_json::Value, name: &str) -> Option<String> {
        let map = object.as_object()?;
        map.iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .and_then(|(_, value)| match value {
                serde_json::Value::String(value) => Some(value.clone()),
                serde_json::Value::Number(value) => Some(value.to_string()),
                _ => None,
            })
    }

    for name in names {
        if let Some(value) = find(claims, name) {
            return Some(value);
        }
    }
    let extra_data = claims
        .as_object()?
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("extraData"))
        .map(|(_, value)| value)?;
    names.iter().find_map(|name| find(extra_data, name))
}

async fn receive_packet(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    duration: Duration,
    version: ProtocolVersion,
    compression: &BatchCompression,
    expected_id: u16,
    timeout_message: &str,
) -> Result<Option<BedrockPacket>> {
    loop {
        let Some(message) = receive_message_or_disconnect(
            connection,
            shutdown,
            duration,
            version,
            Some(compression),
            timeout_message,
        )
        .await?
        else {
            return Ok(None);
        };

        if message.channel != Channel::Reliable {
            send_disconnect(
                connection,
                version,
                49,
                "Expected packet on the reliable channel.",
                Some(compression),
            )
            .await?;
            return Ok(None);
        }

        let decompressed = match compression.decode(&message.payload) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid compressed Bedrock packet.",
                    Some(compression),
                )
                .await?;
                return Ok(None);
            }
        };
        let batch = match BedrockBatch::decode(&decompressed) {
            Ok(batch) => batch,
            Err(_) => {
                send_disconnect(
                    connection,
                    version,
                    49,
                    "Invalid Bedrock packet batch.",
                    Some(compression),
                )
                .await?;
                return Ok(None);
            }
        };

        let packet_ids = batch.packets().iter().map(|packet| packet.id).collect::<Vec<_>>();
        tracing::debug!(
            expected_packet_id = expected_id,
            ?packet_ids,
            "received packet batch during resource pack negotiation"
        );

        let mut expected_packet = None;
        for packet in batch.packets() {
            match packet.id {
                129 => {
                    let mut reader = Reader::new(&packet.payload);
                    if reader.read_bool().is_err() || !reader.is_empty() {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Invalid ClientCacheStatus packet.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(None);
                    }
                    tracing::debug!("accepted ClientCacheStatus during resource pack negotiation");
                }
                id if id == ClientCacheBlobStatusPacket::ID as u16 => {
                    let mut reader = Reader::new(&packet.payload);
                    if ClientCacheBlobStatusPacket::decode_payload(version, &mut reader).is_err() {
                        send_disconnect(
                            connection,
                            version,
                            49,
                            "Invalid ClientCacheBlobStatus packet.",
                            Some(compression),
                        )
                        .await?;
                        return Ok(None);
                    }
                    tracing::trace!("ignored ClientCacheBlobStatus during resource pack negotiation");
                }
                id if id == expected_id && expected_packet.is_none() => {
                    expected_packet = Some(packet.clone());
                }
                _ => {
                    tracing::warn!(
                        expected_packet_id = expected_id,
                        received_packet_id = packet.id,
                        ?packet_ids,
                        "unexpected packet during resource pack negotiation"
                    );
                    send_disconnect(
                        connection,
                        version,
                        49,
                        "Unexpected packet during resource pack negotiation.",
                        Some(compression),
                    )
                    .await?;
                    return Ok(None);
                }
            }
        }

        if expected_packet.is_some() {
            return Ok(expected_packet);
        }
    }
}

async fn send_packet<P: BedrockPacketCodec>(
    connection: &NetworkConnection,
    packet: &P,
    version: ProtocolVersion,
    compression: Option<&BatchCompression>,
) -> Result<()> {
    let batch = encode_packet(packet, version)?;
    let frame = match compression {
        Some(compression) => compression.encode(&batch)?,
        None => batch,
    };
    connection.send(&frame).await?;
    Ok(())
}

async fn send_raw_packet(
    connection: &NetworkConnection,
    id: u16,
    payload: Vec<u8>,
    compression: &BatchCompression,
) -> Result<()> {
    let batch = BedrockBatch::from_packets(vec![BedrockPacket::new(id, payload)?]).encode()?;
    connection.send(&compression.encode(&batch)?).await?;
    Ok(())
}

async fn receive_message_or_disconnect(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    duration: Duration,
    version: ProtocolVersion,
    compression: Option<&BatchCompression>,
    timeout_message: &str,
) -> Result<Option<Message>> {
    match receive_message(connection, shutdown, duration).await {
        Err(ServerError::SessionTimeout) => {
            send_disconnect(connection, version, 32, timeout_message, compression).await?;
            Ok(None)
        }
        result => result,
    }
}

async fn receive_message(
    connection: &NetworkConnection,
    shutdown: &mut watch::Receiver<bool>,
    duration: Duration,
) -> Result<Option<Message>> {
    if *shutdown.borrow() {
        return Ok(None);
    }

    tokio::select! {
        biased;
        changed = shutdown.changed() => {
            let _ = changed;
            Ok(None)
        }
        message = timeout(duration, connection.recv()) => {
            match message {
                Ok(Some(message)) => {
                    tracing::debug!(
                        channel = ?message.channel,
                        payload_len = message.payload.len(),
                        "received Bedrock transport message"
                    );
                    Ok(Some(message))
                }
                Ok(None) => Ok(None),
                Err(_) => Err(ServerError::SessionTimeout),
            }
        }
    }
}

async fn send_disconnect(
    connection: &NetworkConnection,
    version: ProtocolVersion,
    reason: i32,
    message: &str,
    compression: Option<&BatchCompression>,
) -> Result<()> {
    tracing::warn!(
        network_id = connection.network_id(),
        reason,
        message,
        compressed = compression.is_some(),
        "sending Bedrock disconnect"
    );
    let packet = DisconnectPacket {
        reason,
        hide_disconnect_reason: false,
        messages: Some(DisconnectMessages {
            message: message.to_owned(),
            filtered_message: String::new(),
        }),
    };
    let batch = encode_packet(&packet, version)?;
    let frame = match compression {
        Some(compression) => compression.encode(&batch)?,
        None => batch,
    };
    connection.send(&frame).await?;
    Ok(())
}

fn encode_packet<P: milkyway_protocol::bedrock::BedrockPacketCodec>(
    packet: &P,
    version: ProtocolVersion,
) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    packet.encode_payload(version, &mut writer)?;
    let id = u16::try_from(P::ID).map_err(|_| ServerError::PacketIdOutOfRange(P::ID))?;
    Ok(BedrockBatch::from_packets(vec![BedrockPacket::new(id, writer.into_inner())?]).encode()?)
}

fn log_session_result(joined: std::result::Result<Result<()>, JoinError>) {
    match joined {
        Ok(Ok(())) => {}
        Ok(Err(error)) => tracing::warn!(%error, "Bedrock session task failed"),
        Err(error) => tracing::error!(%error, "Bedrock session task panicked or was cancelled"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mcbrs_nethernet::identity::jose::{sign_jwt, unix_now, SigningKey};
    use mcbrs_nethernet::{
        ClientCredentials, JwkSetVerifier, NetherNetClient, NetherNetClientConfig, ServerInfo,
    };
    use milkyway_auth::MOJANG_AUDIENCE;
    use milkyway_protocol::bedrock::{
        PlayerAuthVec2, PlayerAuthVec3, PlayerBlockAction, PLAYER_ACTION_PREDICT_DESTROY_BLOCK,
        PLAYER_ACTION_START_BREAK,
    };
    use std::net::SocketAddr;
    use tempfile::tempdir;
    use tokio::time::timeout;

    #[test]
    fn default_server_info_advertises_the_latest_supported_bedrock_version() {
        let config = ServerConfig::from_bind_address(
            "127.0.0.1:19132".parse().unwrap(),
            std::path::PathBuf::from("server.pem"),
            true,
        );

        assert_eq!(config.network.server_info.name, "MilkyWay");
        assert_eq!(config.network.server_info.protocol, 2259);
        assert_eq!(config.network.server_info.version, "1.26.70");
        assert_eq!(config.network.server_info.level, "MilkyWay");
        assert_eq!(config.network.server_info.max_players, 128);
    }

    fn authenticated_login_fixture() -> (LoginPacket, ClientIdentity, JwkSetVerifier) {
        let auth_key = SigningKey::generate();
        let client_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "MilkyWayTest",
            "cpk": client_key.verifying_key().to_jwk(),
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let game_server_token = sign_jwt(&auth_key, &claims);
        let client_token = sign_jwt(
            &client_key,
            &serde_json::json!({ "exp": unix_now() + 3600 }),
        );
        let identity_envelope = serde_json::json!({
            "AuthenticationType": 0,
            "Token": game_server_token,
            "Certificate": serde_json::json!({ "chain": [] }).to_string(),
        });
        let login = LoginPacket {
            client_network_version: 2225,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity: identity_envelope.to_string(),
                client: client_token,
            },
        };
        let identity = ClientIdentity {
            domain: MOJANG_ISSUER.to_owned(),
            claims,
            public_key: client_key.verifying_key(),
        };
        let verifier = JwkSetVerifier::new()
            .with_key(None, auth_key.verifying_key())
            .with_issuer(MOJANG_ISSUER)
            .with_audience(MOJANG_AUDIENCE);
        (login, identity, verifier)
    }

    fn replace_login_game_token(login: &mut LoginPacket, token: String) {
        let mut envelope: serde_json::Value = serde_json::from_str(&login.tokens.identity).unwrap();
        envelope["Token"] = serde_json::Value::String(token);
        login.tokens.identity = envelope.to_string();
    }

    #[test]
    fn authenticates_login_only_when_signaling_and_login_identities_match() {
        let (login, identity, verifier) = authenticated_login_fixture();
        let authenticated = authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap();
        assert_eq!(authenticated.xuid, "2535400000000042");
        assert_eq!(authenticated.display_name.as_deref(), Some("MilkyWayTest"));
    }

    #[test]
    fn authenticates_client_data_jwt_without_expiration() {
        let auth_key = SigningKey::generate();
        let client_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "MilkyWayTest",
            "cpk": client_key.verifying_key().to_jwk(),
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let game_server_token = sign_jwt(&auth_key, &claims);
        let client_token = sign_jwt(
            &client_key,
            &serde_json::json!({
                "ClientRandomId": 42,
                "ServerAddress": "127.0.0.1:19132"
            }),
        );
        let identity_envelope = serde_json::json!({
            "AuthenticationType": 0,
            "Token": game_server_token,
            "Certificate": serde_json::json!({ "chain": [] }).to_string(),
        });
        let login = LoginPacket {
            client_network_version: 2225,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity: identity_envelope.to_string(),
                client: client_token,
            },
        };
        let identity = ClientIdentity {
            domain: MOJANG_ISSUER.to_owned(),
            claims,
            public_key: client_key.verifying_key(),
        };
        let verifier = JwkSetVerifier::new()
            .with_key(None, auth_key.verifying_key())
            .with_issuer(MOJANG_ISSUER)
            .with_audience(MOJANG_AUDIENCE);

        assert!(authenticate_login(&login, Some(&identity), Some(&verifier)).is_ok());
    }

    #[test]
    fn rejects_login_from_an_untrusted_identity_provider() {
        let (login, mut identity, verifier) = authenticated_login_fixture();
        identity.domain = "https://identity.attacker.invalid".to_owned();
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Client identity provider is not trusted."
        );
    }

    #[test]
    fn rejects_guest_authentication_envelopes() {
        let (mut login, identity, verifier) = authenticated_login_fixture();
        let mut envelope: serde_json::Value = serde_json::from_str(&login.tokens.identity).unwrap();
        envelope["AuthenticationType"] = serde_json::Value::from(1);
        login.tokens.identity = envelope.to_string();
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Only full authenticated Bedrock accounts are supported."
        );
    }

    #[test]
    fn rejects_login_token_with_a_different_display_name() {
        let (mut login, identity, _) = authenticated_login_fixture();
        let auth_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "DifferentName",
            "cpk": identity.claims["cpk"].clone(),
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let verifier = JwkSetVerifier::new()
            .with_key(None, auth_key.verifying_key())
            .with_issuer(MOJANG_ISSUER)
            .with_audience(MOJANG_AUDIENCE);
        replace_login_game_token(&mut login, sign_jwt(&auth_key, &claims));
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Login token display name does not match the signaling identity."
        );
    }

    #[test]
    fn rejects_login_token_with_a_different_client_public_key() {
        let (mut login, identity, _) = authenticated_login_fixture();
        let other_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "MilkyWayTest",
            "cpk": other_key.verifying_key().to_jwk(),
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let auth_key = SigningKey::generate();
        // A verifier with the new signing key ensures this reaches the identity-binding check.
        let token = sign_jwt(&auth_key, &claims);
        let verifier = JwkSetVerifier::new()
            .with_key(None, auth_key.verifying_key())
            .with_issuer(MOJANG_ISSUER)
            .with_audience(MOJANG_AUDIENCE);
        replace_login_game_token(&mut login, token);
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Login token does not match the authenticated signaling identity."
        );
    }

    #[test]
    fn rejects_login_token_for_a_different_xbox_account() {
        let (mut login, identity, _) = authenticated_login_fixture();
        let auth_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000099",
            "xname": "MilkyWayTest",
            "cpk": identity.claims["cpk"],
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let verifier = JwkSetVerifier::new()
            .with_key(None, auth_key.verifying_key())
            .with_issuer(MOJANG_ISSUER)
            .with_audience(MOJANG_AUDIENCE);
        replace_login_game_token(&mut login, sign_jwt(&auth_key, &claims));
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Login token belongs to a different Xbox account."
        );
    }

    #[test]
    fn rejects_client_data_jwt_signed_by_another_key() {
        let (mut login, identity, verifier) = authenticated_login_fixture();
        let other_key = SigningKey::generate();
        login.tokens.client =
            sign_jwt(&other_key, &serde_json::json!({ "exp": unix_now() + 3600 }));
        assert_eq!(
            authenticate_login(&login, Some(&identity), Some(&verifier)).unwrap_err(),
            "Client-data JWT signature is invalid."
        );
    }

    fn network_config(identity_path: std::path::PathBuf) -> NetworkConfig {
        let mut network = NetworkConfig::new(
            "127.0.0.1:0".parse::<SocketAddr>().unwrap(),
            ServerInfo::default(),
        );
        network.identity_path = identity_path;
        network.transport.include_loopback_candidates = true;
        network.transport.udp_bind_addrs = vec!["127.0.0.1:0".parse().unwrap()];
        network.allow_unauthenticated = true;
        network
    }

    async fn connect(addr: SocketAddr, name: &str) -> mcbrs_nethernet::NetherNetConnection {
        let client = NetherNetClient::new(NetherNetClientConfig {
            udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
            include_loopback_candidates: true,
            ..Default::default()
        })
        .unwrap();
        let url = format!("http://{addr}");
        let (connection, _) = timeout(Duration::from_secs(15), client.connect(&url, name))
            .await
            .unwrap()
            .unwrap();
        connection
    }

    async fn connect_authenticated(
        addr: SocketAddr,
        name: &str,
        credentials: ClientCredentials,
    ) -> mcbrs_nethernet::NetherNetConnection {
        let client = NetherNetClient::new(NetherNetClientConfig {
            credentials: Some(credentials),
            udp_bind_addrs: vec!["127.0.0.1:0".parse().unwrap()],
            include_loopback_candidates: true,
            ..Default::default()
        })
        .unwrap();
        let url = format!("http://{addr}");
        let (connection, _) = timeout(Duration::from_secs(15), client.connect(&url, name))
            .await
            .unwrap()
            .unwrap();
        connection
    }

    #[test]
    fn accepts_only_the_canonical_https_mojang_identity_domain() {
        assert!(is_mojang_identity_domain(
            "https://authorization.franchise.minecraft-services.net"
        ));
        assert!(is_mojang_identity_domain(
            "https://authorization.franchise.minecraft-services.net/"
        ));
        assert!(!is_mojang_identity_domain(
            "authorization.franchise.minecraft-services.net"
        ));
        assert!(!is_mojang_identity_domain(
            "http://authorization.franchise.minecraft-services.net"
        ));
        assert!(!is_mojang_identity_domain(
            "https://authorization.franchise.minecraft-services.net.attacker.invalid"
        ));
        assert!(!is_mojang_identity_domain(
            "https://authorization.franchise.minecraft-services.net/untrusted"
        ));
    }

    #[tokio::test]
    async fn negotiates_network_settings_and_fails_closed_at_login() {
        let directory = tempdir().unwrap();
        let mut config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        config.compression_threshold = 1;
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect(addr, "milkyway-runtime-login").await;

        let request = RequestNetworkSettingsPacket {
            client_network_version: 2225,
        };
        let request_batch = encode_packet(&request, ProtocolVersion::V1_26_60).unwrap();
        client.send(&request_batch).await.unwrap();

        let settings_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let settings_batch = BedrockBatch::decode(&settings_message.payload).unwrap();
        assert_eq!(settings_batch.packets()[0].id, 143);
        let mut reader = Reader::new(&settings_batch.packets()[0].payload);
        let settings =
            NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap();
        assert_eq!(
            settings.compression_algorithm,
            PacketCompressionAlgorithm::Zlib
        );
        assert_eq!(settings.compression_threshold, 1);

        let compression = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        let login = LoginPacket {
            client_network_version: 2225,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity:
                    r#"{"AuthenticationType":0,"Token":"token","Certificate":"{\"chain\":[]}"}"#
                        .to_owned(),
                client: "client.jwt".to_owned(),
            },
        };
        let login_batch = encode_packet(&login, ProtocolVersion::V1_26_60).unwrap();
        client
            .send(&compression.encode(&login_batch).unwrap())
            .await
            .unwrap();

        let disconnect_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let disconnect_batch =
            BedrockBatch::decode(&compression.decode(&disconnect_message.payload).unwrap())
                .unwrap();
        assert_eq!(disconnect_batch.packets()[0].id, 5);
        let mut reader = Reader::new(&disconnect_batch.packets()[0].payload);
        let disconnect =
            DisconnectPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap();
        assert_eq!(disconnect.reason, 46);
        assert_eq!(
            disconnect.messages.unwrap().message,
            "Client identity is not verified."
        );

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    async fn authenticated_login_and_world_entry(version: ProtocolVersion) {
        let directory = tempdir().unwrap();
        let auth_key = SigningKey::generate();
        let client_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "MilkyWayTest",
            "cpk": client_key.verifying_key().to_jwk(),
            "exp": unix_now() + 3600,
        });
        let game_server_token = sign_jwt(&auth_key, &claims);
        let credentials = ClientCredentials::new(
            MOJANG_ISSUER.trim_end_matches('/'),
            game_server_token.clone(),
            client_key.clone(),
        );

        let mut network = network_config(directory.path().join("server_identity_key.pem"));
        network.server_info.protocol = version.number();
        network.server_info.version = version.game_version().to_owned();
        let mut config = ServerConfig::new(network);
        config.compression_threshold = 1;
        config.network.transport.client_auth = ClientAuth::Required(Arc::new(
            JwkSetVerifier::new().with_key(None, auth_key.verifying_key()),
        ));
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect_authenticated(addr, "milkyway-authenticated-login", credentials).await;

        let request = encode_packet(
            &RequestNetworkSettingsPacket {
                client_network_version: version.number() as i32,
            },
            version,
        )
        .unwrap();
        client.send(&request).await.unwrap();

        let settings_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let settings_batch = BedrockBatch::decode(&settings_message.payload).unwrap();
        assert_eq!(
            settings_batch.packets()[0].id,
            NetworkSettingsPacket::ID as u16
        );

        let compression = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        let client_data_token = sign_jwt(
            &client_key,
            &serde_json::json!({ "exp": unix_now() + 3600 }),
        );
        let identity_envelope = serde_json::json!({
            "AuthenticationType": 0,
            "Token": game_server_token,
            "Certificate": serde_json::json!({ "chain": [] }).to_string(),
        });
        let login = LoginPacket {
            client_network_version: version.number() as i32,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity: identity_envelope.to_string(),
                client: client_data_token,
            },
        };
        let cache_status = BedrockBatch::from_packets(vec![
            BedrockPacket::new(129, vec![1]).unwrap(),
        ])
        .encode()
        .unwrap();
        client
            .send(&compression.encode(&cache_status).unwrap())
            .await
            .unwrap();

        let login_batch = encode_packet(&login, version).unwrap();
        client
            .send(&compression.encode(&login_batch).unwrap())
            .await
            .unwrap();

        let handshake_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let handshake_batch =
            BedrockBatch::decode(&compression.decode(&handshake_message.payload).unwrap()).unwrap();
        assert_eq!(
            handshake_batch.packets()[0].id,
            ServerToClientHandshakePacket::ID as u16
        );
        let mut reader = Reader::new(&handshake_batch.packets()[0].payload);
        let handshake =
            ServerToClientHandshakePacket::decode_payload(version, &mut reader).unwrap();
        assert!(!handshake.token.is_empty());

        let client_handshake = encode_packet(&ClientToServerHandshakePacket, version).unwrap();
        client
            .send(&compression.encode(&client_handshake).unwrap())
            .await
            .unwrap();

        let login_success_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let login_success_batch =
            BedrockBatch::decode(&compression.decode(&login_success_message.payload).unwrap())
                .unwrap();
        assert_eq!(
            login_success_batch.packets()[0].id,
            PlayStatusPacket::ID as u16
        );
        let mut reader = Reader::new(&login_success_batch.packets()[0].payload);
        assert_eq!(
            PlayStatusPacket::decode_payload(version, &mut reader)
                .unwrap()
                .status,
            PlayStatus::LoginSuccess
        );

        let resource_info_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let resource_info_batch =
            BedrockBatch::decode(&compression.decode(&resource_info_message.payload).unwrap())
                .unwrap();
        assert_eq!(
            resource_info_batch.packets()[0].id,
            ResourcePacksInfoPacket::ID as u16
        );
        let mut reader = Reader::new(&resource_info_batch.packets()[0].payload);
        assert!(
            ResourcePacksInfoPacket::decode_payload(version, &mut reader)
                .unwrap()
                .resource_packs
                .is_empty()
        );

        let downloading_finished = encode_packet(
            &ResourcePackClientResponsePacket {
                response: ResourcePackClientResponse::DownloadingFinished,
            },
            version,
        )
        .unwrap();
        client
            .send(&compression.encode(&downloading_finished).unwrap())
            .await
            .unwrap();

        let stack_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let stack_batch =
            BedrockBatch::decode(&compression.decode(&stack_message.payload).unwrap()).unwrap();
        assert_eq!(
            stack_batch.packets()[0].id,
            ResourcePackStackPacket::ID as u16
        );
        let mut reader = Reader::new(&stack_batch.packets()[0].payload);
        let stack = ResourcePackStackPacket::decode_payload(version, &mut reader).unwrap();
        assert!(stack.texture_packs.is_empty());
        assert_eq!(stack.base_game_version, version.game_version());

        let stack_finished = encode_packet(
            &ResourcePackClientResponsePacket {
                response: ResourcePackClientResponse::ResourcePackStackFinished,
            },
            version,
        )
        .unwrap();
        client
            .send(&compression.encode(&stack_finished).unwrap())
            .await
            .unwrap();

        for expected_id in [313, 337] {
            let message = timeout(Duration::from_secs(5), client.recv())
                .await
                .unwrap()
                .unwrap();
            let batch =
                BedrockBatch::decode(&compression.decode(&message.payload).unwrap()).unwrap();
            assert_eq!(batch.packets()[0].id, expected_id);
        }

        let start_game_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let start_game_batch =
            BedrockBatch::decode(&compression.decode(&start_game_message.payload).unwrap()).unwrap();
        assert_eq!(start_game_batch.packets()[0].id, StartGamePacket::ID as u16);

        for expected_id in [162, 145, 122, 119] {
            let registry_message = timeout(Duration::from_secs(5), client.recv())
                .await
                .unwrap()
                .unwrap();
            let registry_batch =
                BedrockBatch::decode(&compression.decode(&registry_message.payload).unwrap())
                    .unwrap();
            assert_eq!(registry_batch.packets()[0].id, expected_id);
        }

        let cache_status = encode_packet(
            &ClientCacheBlobStatusPacket {
                missing_ids: vec![0x0102_0304_0506_0708],
                found_ids: vec![0x8877_6655_4433_2211],
            },
            version,
        )
        .unwrap();
        let request_radius = encode_packet(
            &RequestChunkRadiusPacket {
                radius: 8,
                max_radius: 8,
            },
            version,
        )
        .unwrap();
        let loading_screen_start = encode_packet(
            &ServerboundLoadingScreenPacket {
                loading_screen_type: ServerboundLoadingScreenType::StartLoadingScreen,
                loading_screen_id: None,
            },
            version,
        )
        .unwrap();
        let cache_status_packet = BedrockBatch::decode(&cache_status).unwrap().packets()[0].clone();
        let request_radius_packet = BedrockBatch::decode(&request_radius).unwrap().packets()[0].clone();
        let loading_screen_packet =
            BedrockBatch::decode(&loading_screen_start).unwrap().packets()[0].clone();
        let initial_world_requests = BedrockBatch::from_packets(vec![
            cache_status_packet,
            request_radius_packet,
            loading_screen_packet,
        ])
        .encode()
        .unwrap();
        client
            .send(&compression.encode(&initial_world_requests).unwrap())
            .await
            .unwrap();

        let radius_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let radius_batch =
            BedrockBatch::decode(&compression.decode(&radius_message.payload).unwrap()).unwrap();
        assert_eq!(radius_batch.packets()[0].id, ChunkRadiusUpdatedPacket::ID as u16);
        let mut reader = Reader::new(&radius_batch.packets()[0].payload);
        assert_eq!(
            ChunkRadiusUpdatedPacket::decode_payload(version, &mut reader).unwrap().radius,
            PLAYER_CHUNK_VIEW_RADIUS
        );

        let publisher_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let publisher_batch =
            BedrockBatch::decode(&compression.decode(&publisher_message.payload).unwrap()).unwrap();
        assert_eq!(
            publisher_batch.packets()[0].id,
            NetworkChunkPublisherUpdatePacket::ID as u16
        );

        for _ in 0..25 {
            let chunk_message = timeout(Duration::from_secs(5), client.recv())
                .await
                .unwrap()
                .unwrap();
            let chunk_batch =
                BedrockBatch::decode(&compression.decode(&chunk_message.payload).unwrap()).unwrap();
            assert_eq!(chunk_batch.packets()[0].id, LevelChunkPacket::ID as u16);
        }

        for expected_id in [187, 29, 39, INVENTORY_CONTENT_PACKET_ID, INVENTORY_SLOT_PACKET_ID] {
            let message = timeout(Duration::from_secs(5), client.recv())
                .await
                .unwrap()
                .unwrap();
            let batch =
                BedrockBatch::decode(&compression.decode(&message.payload).unwrap()).unwrap();
            assert_eq!(batch.packets()[0].id, expected_id);
        }

        let spawn_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let spawn_batch =
            BedrockBatch::decode(&compression.decode(&spawn_message.payload).unwrap()).unwrap();
        assert_eq!(spawn_batch.packets()[0].id, PlayStatusPacket::ID as u16);
        let mut reader = Reader::new(&spawn_batch.packets()[0].payload);
        assert_eq!(
            PlayStatusPacket::decode_payload(version, &mut reader).unwrap().status,
            PlayStatus::PlayerSpawn
        );

        let cache_status = encode_packet(
            &ClientCacheBlobStatusPacket::default(),
            version,
        )
        .unwrap();
        let initialized = encode_packet(
            &SetLocalPlayerAsInitializedPacket {
                runtime_entity_id: 1,
            },
            version,
        )
        .unwrap();
        let loading_screen_end = encode_packet(
            &ServerboundLoadingScreenPacket {
                loading_screen_type: ServerboundLoadingScreenType::EndLoadingScreen,
                loading_screen_id: None,
            },
            version,
        )
        .unwrap();
        let completion_batch = BedrockBatch::from_packets(vec![
            BedrockBatch::decode(&cache_status).unwrap().packets()[0].clone(),
            BedrockBatch::decode(&initialized).unwrap().packets()[0].clone(),
            BedrockBatch::decode(&loading_screen_end).unwrap().packets()[0].clone(),
        ])
        .encode()
        .unwrap();
        client
            .send(&compression.encode(&completion_batch).unwrap())
            .await
            .unwrap();

        let chat = TextPacket {
            text_type: TEXT_TYPE_CHAT,
            source_name: "spoofed".to_owned(),
            message: " hello ".to_owned(),
            xuid: String::new(),
        };
        let chat = encode_packet(&chat, version).unwrap();
        client
            .send(&compression.encode(&chat).unwrap())
            .await
            .unwrap();
        let echoed = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let echoed = BedrockBatch::decode(&compression.decode(&echoed.payload).unwrap()).unwrap();
        assert_eq!(echoed.packets()[0].id, TextPacket::ID as u16);
        let mut reader = Reader::new(&echoed.packets()[0].payload);
        let echoed = TextPacket::decode_payload(version, &mut reader).unwrap();
        assert!(echoed.message.starts_with('<') && echoed.message.ends_with("> hello"));
        assert!(!echoed.message.contains("spoofed"));

        let mut steps = vec![
            (1, Some(PLAYER_ACTION_START_BREAK), vec![LEVEL_EVENT_PACKET_ID]),
            (20, Some(PLAYER_ACTION_PREDICT_DESTROY_BLOCK), vec![LEVEL_EVENT_PACKET_ID, UPDATE_BLOCK_PACKET_ID]),
            (21, Some(PLAYER_ACTION_START_BREAK), vec![LEVEL_EVENT_PACKET_ID]),
        ];
        steps.extend((40..=160).step_by(20).map(|tick| (tick, None, Vec::new())));
        steps.push((171, Some(PLAYER_ACTION_PREDICT_DESTROY_BLOCK), vec![
            ITEM_STACK_RESPONSE_PACKET_ID,
            INVENTORY_SLOT_PACKET_ID,
            LEVEL_EVENT_PACKET_ID,
            UPDATE_BLOCK_PACKET_ID,
            LEVEL_EVENT_PACKET_ID,
        ]));
        for (tick, action, expected_ids) in steps {
            let mines_with_empty_hand = expected_ids.first() == Some(&ITEM_STACK_RESPONSE_PACKET_ID);
            let input = PlayerAuthInputPacket {
                rotation: PlayerAuthVec2::new(0.0, 0.0),
                position: PlayerAuthVec3::new(0.5, 64.0 + PLAYER_EYE_HEIGHT, 0.5),
                move_vector: PlayerAuthVec2::new(0.0, 0.0),
                head_rotation: 0.0,
                input_flags: if action.is_some() { vec![35] } else { Vec::new() },
                input_mode: 1,
                play_mode: 0,
                interaction_model: 1,
                interact_rotation: PlayerAuthVec2::new(0.0, 0.0),
                client_tick: tick,
                position_delta: PlayerAuthVec3::new(0.0, 0.0, 0.0),
                item_use: None,
                item_stack_request: None,
                block_actions: action
                    .map(|action| PlayerBlockAction { action, position: [1, 63, 0], face: 1 })
                    .into_iter()
                    .collect(),
                analog_move_vector: PlayerAuthVec2::new(0.0, 0.0),
                camera_orientation: PlayerAuthVec3::new(0.0, 0.0, 1.0),
                raw_move_vector: PlayerAuthVec2::new(0.0, 0.0),
            };
            let mut writer = Writer::default();
            input.encode_payload(version, &mut writer).unwrap();
            let mut payload = writer.into_inner();
            if mines_with_empty_hand {
                let request = payload.len() - 38;
                assert_eq!(payload[request..request + 3], [0, 1, 1]);
                payload.splice(request..=request, [1, 1, 1, 9, 11, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
                assert_eq!(payload[32..34], [1, 70]);
                payload.splice(32..34, [2, 70, 72]);
            }
            let input = BedrockBatch::from_packets(vec![
                BedrockPacket::new(PlayerAuthInputPacket::ID as u16, payload).unwrap(),
            ])
            .encode()
            .unwrap();
            client.send(&compression.encode(&input).unwrap()).await.unwrap();
            for expected_id in expected_ids {
                let message = timeout(Duration::from_secs(5), client.recv()).await.unwrap().unwrap();
                let batch =
                    BedrockBatch::decode(&compression.decode(&message.payload).unwrap()).unwrap();
                assert_eq!(batch.packets()[0].id, expected_id);
                if expected_id == ITEM_STACK_RESPONSE_PACKET_ID {
                    assert_eq!(batch.packets()[0].payload[1], 0);
                }
            }
        }

        let mut place = vec![0, 0, 2, 0, 0, 1, 4, 126, 0, 1, 0, 0];
        place.extend([0; 8 + 24 + 3]);
        let take = vec![
            1, 1, 1, 0, 0, 1, 28, 0, 0, 1, 0, 0, 0, 59, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
        ];
        for (id, payload, expected_ids) in [
            (INTERACT_PACKET_ID, vec![6, 0, 0], vec![CONTAINER_OPEN_PACKET_ID]),
            (ITEM_STACK_REQUEST_PACKET_ID, take.clone(), vec![ITEM_STACK_RESPONSE_PACKET_ID]),
            (ITEM_STACK_REQUEST_PACKET_ID, take, vec![
                ITEM_STACK_RESPONSE_PACKET_ID,
                INVENTORY_CONTENT_PACKET_ID,
                INVENTORY_SLOT_PACKET_ID,
            ]),
            (CONTAINER_CLOSE_PACKET_ID, vec![0, 0xFF, 0], vec![
                INVENTORY_CONTENT_PACKET_ID,
                INVENTORY_SLOT_PACKET_ID,
                CONTAINER_CLOSE_PACKET_ID,
            ]),
            (INVENTORY_TRANSACTION_PACKET_ID, place, vec![INVENTORY_SLOT_PACKET_ID, UPDATE_BLOCK_PACKET_ID]),
        ] {
            let batch = BedrockBatch::from_packets(vec![BedrockPacket::new(id, payload).unwrap()])
                .encode()
                .unwrap();
            client.send(&compression.encode(&batch).unwrap()).await.unwrap();
            for expected_id in expected_ids {
                let message = timeout(Duration::from_secs(5), client.recv()).await.unwrap().unwrap();
                let batch =
                    BedrockBatch::decode(&compression.decode(&message.payload).unwrap()).unwrap();
                assert_eq!(batch.packets()[0].id, expected_id);
            }
        }

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn completes_authenticated_login_for_protocol_2225() {
        authenticated_login_and_world_entry(ProtocolVersion::V1_26_60).await;
    }

    #[tokio::test]
    async fn completes_authenticated_login_for_protocol_2259() {
        authenticated_login_and_world_entry(ProtocolVersion::V1_26_70).await;
    }


    #[test]
    fn chunk_stream_sends_only_chunks_entering_the_visible_window() {
        let mut stream = ChunkStreamState::new(milkyway_entity::Vec3::new(0.5, 64.0, 0.5), 2);
        let packets = |center_x: i32| {
            (-2..=2)
                .flat_map(|z| (-2..=2).map(move |x| (x + center_x, z)))
                .map(|(chunk_x, chunk_z)| LevelChunkPacket {
                    chunk_x,
                    chunk_z,
                    ..LevelChunkPacket::default()
                })
                .collect::<Vec<_>>()
        };

        let east = stream.advance(milkyway_entity::Vec3::new(16.5, 64.0, 0.5), packets(1));
        assert_eq!(east.len(), 5);
        assert!(east.iter().all(|packet| packet.chunk_x == 3));

        let unchanged = stream.advance(milkyway_entity::Vec3::new(17.5, 64.0, 0.5), packets(1));
        assert!(unchanged.is_empty());

        let west = stream.advance(milkyway_entity::Vec3::new(0.5, 64.0, 0.5), packets(0));
        assert_eq!(west.len(), 5);
        assert!(west.iter().all(|packet| packet.chunk_x == -2));
    }

    #[tokio::test]
    async fn rejects_login_with_a_protocol_version_different_from_network_settings() {
        let directory = tempdir().unwrap();
        let config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect(addr, "milkyway-runtime-version-mismatch").await;

        let version = ProtocolVersion::V1_26_60;
        let request = encode_packet(
            &RequestNetworkSettingsPacket {
                client_network_version: version.number() as i32,
            },
            version,
        )
        .unwrap();
        client.send(&request).await.unwrap();
        let _settings = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();

        let compression = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 256);
        let login = LoginPacket {
            client_network_version: ProtocolVersion::V1_26_70.number() as i32,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity: "{}".to_owned(),
                client: String::new(),
            },
        };
        let login_batch = encode_packet(&login, ProtocolVersion::V1_26_70).unwrap();
        client
            .send(&compression.encode(&login_batch).unwrap())
            .await
            .unwrap();

        let response = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let batch = BedrockBatch::decode(&compression.decode(&response.payload).unwrap()).unwrap();
        assert_eq!(batch.packets()[0].id, DisconnectPacket::ID as u16);
        let mut reader = Reader::new(&batch.packets()[0].payload);
        let disconnect = DisconnectPacket::decode_payload(version, &mut reader).unwrap();
        assert_eq!(disconnect.reason, 8);
        assert_eq!(
            disconnect.messages.unwrap().message,
            "Login protocol version does not match the negotiated version."
        );

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn shutdown_cancels_sessions_waiting_for_the_first_packet() {
        let directory = tempdir().unwrap();
        let mut config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        config.login_timeout = Duration::from_secs(30);
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect(addr, "milkyway-runtime-shutdown").await;

        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        assert!(timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn disconnects_when_client_handshake_times_out() {
        let directory = tempdir().unwrap();
        let auth_key = SigningKey::generate();
        let client_key = SigningKey::generate();
        let claims = serde_json::json!({
            "xid": "2535400000000042",
            "xname": "MilkyWayTimeout",
            "cpk": client_key.verifying_key().to_jwk(),
            "iss": MOJANG_ISSUER,
            "aud": MOJANG_AUDIENCE,
            "exp": unix_now() + 3600,
        });
        let game_server_token = sign_jwt(&auth_key, &claims);
        let credentials = ClientCredentials::new(
            MOJANG_ISSUER.trim_end_matches('/'),
            game_server_token.clone(),
            client_key.clone(),
        );

        let mut config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        config.compression_threshold = 1;
        config.idle_timeout = Duration::from_millis(100);
        config.network.transport.client_auth = ClientAuth::Required(Arc::new(
            JwkSetVerifier::new().with_key(None, auth_key.verifying_key()),
        ));
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client =
            connect_authenticated(addr, "milkyway-runtime-handshake-timeout", credentials).await;

        let version = ProtocolVersion::V1_26_60;
        let request = encode_packet(
            &RequestNetworkSettingsPacket {
                client_network_version: version.number() as i32,
            },
            version,
        )
        .unwrap();
        client.send(&request).await.unwrap();
        let _settings = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();

        let compression = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        let client_token = sign_jwt(
            &client_key,
            &serde_json::json!({ "exp": unix_now() + 3600 }),
        );
        let identity_envelope = serde_json::json!({
            "AuthenticationType": 0,
            "Token": game_server_token,
            "Certificate": serde_json::json!({ "chain": [] }).to_string(),
        });
        let login = LoginPacket {
            client_network_version: version.number() as i32,
            tokens: milkyway_protocol::bedrock::LoginTokens {
                identity: identity_envelope.to_string(),
                client: client_token,
            },
        };
        let login_batch = encode_packet(&login, version).unwrap();
        client
            .send(&compression.encode(&login_batch).unwrap())
            .await
            .unwrap();

        let handshake = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let handshake_batch =
            BedrockBatch::decode(&compression.decode(&handshake.payload).unwrap()).unwrap();
        assert_eq!(
            handshake_batch.packets()[0].id,
            ServerToClientHandshakePacket::ID as u16
        );

        let disconnect_message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let disconnect_batch =
            BedrockBatch::decode(&compression.decode(&disconnect_message.payload).unwrap())
                .unwrap();
        assert_eq!(
            disconnect_batch.packets()[0].id,
            DisconnectPacket::ID as u16
        );
        let mut reader = Reader::new(&disconnect_batch.packets()[0].payload);
        let disconnect = DisconnectPacket::decode_payload(version, &mut reader).unwrap();
        assert_eq!(disconnect.reason, 32);
        assert_eq!(
            disconnect.messages.unwrap().message,
            "Timed out waiting for ClientToServerHandshake."
        );

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn rejects_malformed_request_network_settings_packet() {
        let directory = tempdir().unwrap();
        let config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect(addr, "milkyway-runtime-malformed-settings").await;

        let malformed = BedrockBatch::from_packets(vec![BedrockPacket::new(
            RequestNetworkSettingsPacket::ID as u16,
            Vec::new(),
        )
        .unwrap()])
        .encode()
        .unwrap();
        client.send(&malformed).await.unwrap();

        let response = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let batch = BedrockBatch::decode(&response.payload).unwrap();
        assert_eq!(batch.packets()[0].id, DisconnectPacket::ID as u16);
        let mut reader = Reader::new(&batch.packets()[0].payload);
        let disconnect =
            DisconnectPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap();
        assert_eq!(disconnect.reason, 49);
        assert_eq!(
            disconnect.messages.unwrap().message,
            "Invalid RequestNetworkSettings packet."
        );

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn initial_request_timeout_sends_disconnect() {
        let directory = tempdir().unwrap();
        let mut config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        config.login_timeout = Duration::from_millis(100);
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let client = connect(addr, "milkyway-runtime-timeout").await;

        let message = timeout(Duration::from_secs(5), client.recv())
            .await
            .unwrap()
            .unwrap();
        let batch = BedrockBatch::decode(&message.payload).unwrap();
        let mut reader = Reader::new(&batch.packets()[0].payload);
        let disconnect =
            DisconnectPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap();
        assert_eq!(disconnect.reason, 32);

        client.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }

    #[tokio::test]
    async fn serves_network_settings_for_concurrent_sessions() {
        let directory = tempdir().unwrap();
        let config = ServerConfig::new(network_config(
            directory.path().join("server_identity_key.pem"),
        ));
        let runtime = ServerRuntime::bind(config).await.unwrap();
        let addr = runtime.local_addr();
        let (shutdown, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(runtime.run(shutdown_rx));
        let (first, second) = tokio::join!(
            connect(addr, "milkyway-runtime-first"),
            connect(addr, "milkyway-runtime-second")
        );
        let request = encode_packet(
            &RequestNetworkSettingsPacket {
                client_network_version: 2225,
            },
            ProtocolVersion::V1_26_60,
        )
        .unwrap();
        first.send(&request).await.unwrap();
        second.send(&request).await.unwrap();

        for client in [&first, &second] {
            let message = timeout(Duration::from_secs(5), client.recv())
                .await
                .unwrap()
                .unwrap();
            let batch = BedrockBatch::decode(&message.payload).unwrap();
            assert_eq!(batch.packets()[0].id, 143);
        }

        first.close().await;
        second.close().await;
        shutdown.send(true).unwrap();
        timeout(Duration::from_secs(5), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
    }
}
