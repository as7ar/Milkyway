use super::binary::{Reader, Writer};
use super::version::ProtocolVersion;

pub const REQUEST_NETWORK_SETTINGS_PACKET_ID: u32 = 193;
pub const NETWORK_SETTINGS_PACKET_ID: u32 = 143;
pub const LOGIN_PACKET_ID: u32 = 1;
pub const PLAY_STATUS_PACKET_ID: u32 = 2;
pub const SERVER_TO_CLIENT_HANDSHAKE_PACKET_ID: u32 = 3;
pub const CLIENT_TO_SERVER_HANDSHAKE_PACKET_ID: u32 = 4;
pub const DISCONNECT_PACKET_ID: u32 = 5;
pub const RESOURCE_PACKS_INFO_PACKET_ID: u32 = 6;
pub const RESOURCE_PACK_STACK_PACKET_ID: u32 = 7;
pub const RESOURCE_PACK_CLIENT_RESPONSE_PACKET_ID: u32 = 8;
pub const LEVEL_CHUNK_PACKET_ID: u32 = 58;
pub const START_GAME_PACKET_ID: u32 = 11;
pub const PLAYER_AUTH_INPUT_PACKET_ID: u32 = 144;
pub const CORRECT_PLAYER_MOVE_PREDICTION_PACKET_ID: u32 = 161;
pub const NETWORK_CHUNK_PUBLISHER_UPDATE_PACKET_ID: u32 = 121;
pub const REQUEST_CHUNK_RADIUS_PACKET_ID: u32 = 69;
pub const CHUNK_RADIUS_UPDATED_PACKET_ID: u32 = 70;
pub const SERVERBOUND_LOADING_SCREEN_PACKET_ID: u32 = 312;
pub const SET_LOCAL_PLAYER_AS_INITIALIZED_PACKET_ID: u32 = 113;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PacketDirection {
    ClientToServer,
    ServerToClient,
    Bidirectional,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PacketDescriptor {
    pub id: u32,
    pub name: &'static str,
    pub direction: PacketDirection,
    pub first_protocol: ProtocolVersion,
    pub last_protocol: ProtocolVersion,
}

impl PacketDescriptor {
    pub const fn supports(self, version: ProtocolVersion) -> bool {
        version.0 >= self.first_protocol.0 && version.0 <= self.last_protocol.0
    }
}

const PACKET_DESCRIPTORS: &[PacketDescriptor] = &[
    PacketDescriptor {
        id: SET_LOCAL_PLAYER_AS_INITIALIZED_PACKET_ID,
        name: "SetLocalPlayerAsInitialized",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: REQUEST_CHUNK_RADIUS_PACKET_ID,
        name: "RequestChunkRadius",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: CHUNK_RADIUS_UPDATED_PACKET_ID,
        name: "ChunkRadiusUpdated",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: SERVERBOUND_LOADING_SCREEN_PACKET_ID,
        name: "ServerboundLoadingScreen",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: NETWORK_CHUNK_PUBLISHER_UPDATE_PACKET_ID,
        name: "NetworkChunkPublisherUpdate",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },

    PacketDescriptor {
        id: START_GAME_PACKET_ID,
        name: "StartGame",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: LEVEL_CHUNK_PACKET_ID,
        name: "LevelChunk",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: RESOURCE_PACKS_INFO_PACKET_ID,
        name: "ResourcePacksInfo",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: RESOURCE_PACK_STACK_PACKET_ID,
        name: "ResourcePackStack",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: RESOURCE_PACK_CLIENT_RESPONSE_PACKET_ID,
        name: "ResourcePackClientResponse",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: DISCONNECT_PACKET_ID,
        name: "Disconnect",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: SERVER_TO_CLIENT_HANDSHAKE_PACKET_ID,
        name: "ServerToClientHandshake",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: CLIENT_TO_SERVER_HANDSHAKE_PACKET_ID,
        name: "ClientToServerHandshake",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: LOGIN_PACKET_ID,
        name: "Login",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: PLAY_STATUS_PACKET_ID,
        name: "PlayStatus",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: REQUEST_NETWORK_SETTINGS_PACKET_ID,
        name: "RequestNetworkSettings",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: NETWORK_SETTINGS_PACKET_ID,
        name: "NetworkSettings",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: PLAYER_AUTH_INPUT_PACKET_ID,
        name: "PlayerAuthInput",
        direction: PacketDirection::ClientToServer,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
    PacketDescriptor {
        id: CORRECT_PLAYER_MOVE_PREDICTION_PACKET_ID,
        name: "CorrectPlayerMovePrediction",
        direction: PacketDirection::ServerToClient,
        first_protocol: ProtocolVersion::V1_26_60,
        last_protocol: ProtocolVersion::V1_26_70,
    },
];

#[derive(Debug, Clone, Copy)]
pub struct PacketRegistry {
    version: ProtocolVersion,
}

impl PacketRegistry {
    pub fn new(version: ProtocolVersion) -> Option<Self> {
        ProtocolVersion::from_number(version.number()).map(|_| Self { version })
    }

    pub const fn version(self) -> ProtocolVersion {
        self.version
    }

    pub fn get_by_id(self, id: u32) -> Option<&'static PacketDescriptor> {
        PACKET_DESCRIPTORS
            .iter()
            .find(|packet| packet.id == id && packet.supports(self.version))
    }

    pub fn get_by_name(self, name: &str) -> Option<&'static PacketDescriptor> {
        PACKET_DESCRIPTORS
            .iter()
            .find(|packet| packet.name == name && packet.supports(self.version))
    }

    pub fn packets(self) -> impl Iterator<Item = &'static PacketDescriptor> {
        PACKET_DESCRIPTORS
            .iter()
            .filter(move |packet| packet.supports(self.version))
    }
}

pub trait BedrockPacketCodec: Sized {
    const ID: u32;

    fn encode_payload(
        &self,
        version: ProtocolVersion,
        writer: &mut Writer,
    ) -> super::binary::Result<()>;
    fn decode_payload(
        version: ProtocolVersion,
        reader: &mut Reader<'_>,
    ) -> super::binary::Result<Self>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_resolves_packet_ids_and_directions_for_supported_versions() {
        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let registry = PacketRegistry::new(version).unwrap();
            let request = registry
                .get_by_id(REQUEST_NETWORK_SETTINGS_PACKET_ID)
                .unwrap();
            let settings = registry.get_by_name("NetworkSettings").unwrap();

            assert_eq!(request.direction, PacketDirection::ClientToServer);
            assert_eq!(settings.id, NETWORK_SETTINGS_PACKET_ID);
            assert_eq!(settings.direction, PacketDirection::ServerToClient);
            assert_eq!(registry.packets().count(), 19);
            let publisher = registry.get_by_id(NETWORK_CHUNK_PUBLISHER_UPDATE_PACKET_ID).unwrap();
            assert_eq!(publisher.name, "NetworkChunkPublisherUpdate");
            assert_eq!(publisher.direction, PacketDirection::ServerToClient);
            let movement = registry.get_by_id(PLAYER_AUTH_INPUT_PACKET_ID).unwrap();
            assert_eq!(movement.name, "PlayerAuthInput");
            assert_eq!(movement.direction, PacketDirection::ClientToServer);
            let correction = registry.get_by_id(CORRECT_PLAYER_MOVE_PREDICTION_PACKET_ID).unwrap();
            assert_eq!(correction.name, "CorrectPlayerMovePrediction");
            assert_eq!(correction.direction, PacketDirection::ServerToClient);
        }
    }

    #[test]
    fn registry_rejects_unsupported_protocol_versions() {
        assert!(PacketRegistry::new(ProtocolVersion(2272)).is_none());
    }
}
