use super::{
    binary::{CodecError, Reader, Result, Writer},
    packet::BedrockPacketCodec,
    version::ProtocolVersion,
};

pub const REQUEST_CHUNK_RADIUS_PACKET_ID: u32 = 69;
pub const CHUNK_RADIUS_UPDATED_PACKET_ID: u32 = 70;
pub const SERVERBOUND_LOADING_SCREEN_PACKET_ID: u32 = 312;
pub const SET_LOCAL_PLAYER_AS_INITIALIZED_PACKET_ID: u32 = 113;

fn ensure_supported_version(version: ProtocolVersion) -> Result<()> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestChunkRadiusPacket {
    pub radius: i32,
    pub max_radius: u8,
}

impl BedrockPacketCodec for RequestChunkRadiusPacket {
    const ID: u32 = REQUEST_CHUNK_RADIUS_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        if self.radius < 0 {
            return Err(CodecError::InvalidPacketFields("requested chunk radius cannot be negative"));
        }
        writer.write_var_i32(self.radius)?;
        writer.write_u8(self.max_radius)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let radius = reader.read_var_i32()?;
        if radius < 0 {
            return Err(CodecError::InvalidPacketFields("requested chunk radius cannot be negative"));
        }
        Ok(Self {
            radius,
            max_radius: reader.read_u8()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChunkRadiusUpdatedPacket {
    pub radius: i32,
}

impl BedrockPacketCodec for ChunkRadiusUpdatedPacket {
    const ID: u32 = CHUNK_RADIUS_UPDATED_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        if self.radius < 0 {
            return Err(CodecError::InvalidPacketFields("granted chunk radius cannot be negative"));
        }
        writer.write_var_i32(self.radius)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let radius = reader.read_var_i32()?;
        if radius < 0 {
            return Err(CodecError::InvalidPacketFields("granted chunk radius cannot be negative"));
        }
        Ok(Self { radius })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetLocalPlayerAsInitializedPacket {
    pub runtime_entity_id: u64,
}

impl BedrockPacketCodec for SetLocalPlayerAsInitializedPacket {
    const ID: u32 = SET_LOCAL_PLAYER_AS_INITIALIZED_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_var_u64(self.runtime_entity_id)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        Ok(Self {
            runtime_entity_id: reader.read_var_u64()?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerboundLoadingScreenType {
    StartLoadingScreen,
    EndLoadingScreen,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ServerboundLoadingScreenPacket {
    pub loading_screen_type: ServerboundLoadingScreenType,
    pub loading_screen_id: Option<u32>,
}

impl BedrockPacketCodec for ServerboundLoadingScreenPacket {
    const ID: u32 = SERVERBOUND_LOADING_SCREEN_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        let value = match self.loading_screen_type {
            ServerboundLoadingScreenType::StartLoadingScreen => 1,
            ServerboundLoadingScreenType::EndLoadingScreen => 2,
        };
        writer.write_var_i32(value)?;
        writer.write_bool(self.loading_screen_id.is_some())?;
        if let Some(id) = self.loading_screen_id {
            writer.write_u32_le(id)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let loading_screen_type = match reader.read_var_i32()? {
            1 => ServerboundLoadingScreenType::StartLoadingScreen,
            2 => ServerboundLoadingScreenType::EndLoadingScreen,
            value => {
                return Err(CodecError::UnsupportedEnumValue {
                    type_name: "ServerboundLoadingScreenType",
                    value: value as u64,
                });
            }
        };
        let loading_screen_id = if reader.read_bool()? {
            Some(reader.read_u32_le()?)
        } else {
            None
        };
        Ok(Self {
            loading_screen_type,
            loading_screen_id,
        })
    }
}

/// Client report for a server packet that could not be processed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PacketViolationWarningPacket {
    pub violation_type: i32,
    pub severity: i32,
    pub packet_id: i32,
    pub context: String,
}

impl BedrockPacketCodec for PacketViolationWarningPacket {
    const ID: u32 = 156;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_var_i32(self.violation_type)?;
        writer.write_var_i32(self.severity)?;
        writer.write_var_i32(self.packet_id)?;
        writer.write_string(&self.context)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        Ok(Self {
            violation_type: reader.read_var_i32()?,
            severity: reader.read_var_i32()?,
            packet_id: reader.read_var_i32()?,
            context: reader.read_string()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round_trip<P: BedrockPacketCodec + PartialEq + std::fmt::Debug>(
        packet: P,
        version: ProtocolVersion,
    ) {
        let mut writer = Writer::default();
        packet.encode_payload(version, &mut writer).unwrap();
        let bytes = writer.into_inner();
        let mut reader = Reader::new(&bytes);
        let decoded = P::decode_payload(version, &mut reader).unwrap();
        assert_eq!(decoded, packet);
        assert!(reader.is_empty());
    }

    #[test]
    fn round_trips_local_player_initialization_runtime_id() {
        for runtime_entity_id in [0, 1, u32::MAX as u64 + 1, u64::MAX] {
            round_trip(
                SetLocalPlayerAsInitializedPacket { runtime_entity_id },
                ProtocolVersion::V1_26_70,
            );
        }
    }

    #[test]
    fn round_trips_chunk_radius_packets() {
        let version = ProtocolVersion::V1_26_60;
        round_trip(
            RequestChunkRadiusPacket {
                radius: 8,
                max_radius: 8,
            },
            version,
        );
        round_trip(ChunkRadiusUpdatedPacket { radius: 2 }, version);
    }

    #[test]
    fn loading_screen_uses_protocol_enum_values_one_and_two() {
        let version = ProtocolVersion::V1_26_70;
        for (loading_screen_type, expected) in [
            (ServerboundLoadingScreenType::StartLoadingScreen, vec![2, 0]),
            (ServerboundLoadingScreenType::EndLoadingScreen, vec![4, 0]),
        ] {
            let packet = ServerboundLoadingScreenPacket {
                loading_screen_type,
                loading_screen_id: None,
            };
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            assert_eq!(writer.as_slice(), expected);

            let mut reader = Reader::new(&expected);
            assert_eq!(
                ServerboundLoadingScreenPacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
            assert!(reader.is_empty());
        }
    }

    #[test]
    fn rejects_negative_chunk_radius_and_unknown_loading_screen_types() {
        let mut reader = Reader::new(&[1, 0]);
        assert!(RequestChunkRadiusPacket::decode_payload(
            ProtocolVersion::V1_26_60,
            &mut reader
        )
        .is_err());

        let mut reader = Reader::new(&[6, 0]);
        assert!(ServerboundLoadingScreenPacket::decode_payload(
            ProtocolVersion::V1_26_60,
            &mut reader
        )
        .is_err());
    }
}
