use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{BedrockPacketCodec, LEVEL_CHUNK_PACKET_ID};
use super::version::ProtocolVersion;

pub const MAX_LEVEL_CHUNK_SUB_CHUNKS: u32 = 64;
pub const MAX_LEVEL_CHUNK_DATA_SIZE: usize = 1024 * 1024;
const MAX_CACHE_METADATA_ENTRIES: usize = MAX_LEVEL_CHUNK_SUB_CHUNKS as usize + 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelChunkPacket {
    pub chunk_x: i32,
    pub chunk_z: i32,
    pub dimension: i32,
    pub sub_chunk_count: u32,
    pub client_sub_chunk_limit: Option<i32>,
    pub cache_enabled: bool,
    pub cache_metadata: Vec<u64>,
    pub serialized_chunk_data: Vec<u8>,
    pub client_biome_update: bool,
}

impl Default for LevelChunkPacket {
    fn default() -> Self {
        Self {
            chunk_x: 0,
            chunk_z: 0,
            dimension: 0,
            sub_chunk_count: 0,
            client_sub_chunk_limit: None,
            cache_enabled: false,
            cache_metadata: Vec::new(),
            serialized_chunk_data: Vec::new(),
            client_biome_update: false,
        }
    }
}

impl BedrockPacketCodec for LevelChunkPacket {
    const ID: u32 = LEVEL_CHUNK_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        validate_packet(self)?;

        writer.write_var_i32(self.chunk_x)?;
        writer.write_var_i32(self.chunk_z)?;
        writer.write_var_i32(self.dimension)?;
        writer.write_var_u32(self.sub_chunk_count)?;
        if let Some(limit) = self.client_sub_chunk_limit {
            writer.write_bool(true)?;
            writer.write_var_i32(limit)?;
        } else {
            writer.write_bool(false)?;
        }
        writer.write_bool(self.cache_enabled)?;
        writer.write_var_u32(self.cache_metadata.len() as u32)?;
        for metadata in &self.cache_metadata {
            writer.write_u64_le(*metadata)?;
        }
        writer.write_bytes(&self.serialized_chunk_data)?;
        writer.write_bool(self.client_biome_update)?;
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let chunk_x = reader.read_var_i32()?;
        let chunk_z = reader.read_var_i32()?;
        let dimension = reader.read_var_i32()?;
        let sub_chunk_count = reader.read_var_u32()?;
        let client_sub_chunk_limit = if reader.read_bool()? {
            Some(reader.read_var_i32()?)
        } else {
            None
        };
        let cache_enabled = reader.read_bool()?;
        let metadata_count =
            usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
        if metadata_count > MAX_CACHE_METADATA_ENTRIES {
            return Err(CodecError::LengthLimitExceeded {
                length: metadata_count,
                limit: MAX_CACHE_METADATA_ENTRIES,
            });
        }
        let mut cache_metadata = Vec::with_capacity(metadata_count);
        for _ in 0..metadata_count {
            cache_metadata.push(reader.read_u64_le()?);
        }
        let serialized_chunk_data = reader.read_bytes(MAX_LEVEL_CHUNK_DATA_SIZE)?;
        let client_biome_update = reader.read_bool()?;
        if !reader.is_empty() {
            return Err(CodecError::TrailingBytes(reader.remaining()));
        }

        let packet = Self {
            chunk_x,
            chunk_z,
            dimension,
            sub_chunk_count,
            client_sub_chunk_limit,
            cache_enabled,
            cache_metadata,
            serialized_chunk_data,
            client_biome_update,
        };
        validate_packet(&packet)?;
        Ok(packet)
    }
}

fn validate_packet(packet: &LevelChunkPacket) -> Result<()> {
    let request_mode = packet.sub_chunk_count == u32::MAX;
    if packet.sub_chunk_count > MAX_LEVEL_CHUNK_SUB_CHUNKS && !request_mode {
        return Err(CodecError::InvalidPacketFields(
            "sub_chunk_count exceeds the supported limit",
        ));
    }
    if request_mode != packet.client_sub_chunk_limit.is_some() {
        return Err(CodecError::InvalidPacketFields(
            "client_sub_chunk_limit must be present only in sub-chunk request mode",
        ));
    }
    if packet.cache_metadata.len() > MAX_CACHE_METADATA_ENTRIES {
        return Err(CodecError::LengthLimitExceeded {
            length: packet.cache_metadata.len(),
            limit: MAX_CACHE_METADATA_ENTRIES,
        });
    }
    if packet.cache_enabled {
        if request_mode || packet.cache_metadata.len() != packet.sub_chunk_count as usize + 1 {
            return Err(CodecError::InvalidPacketFields(
                "cache metadata must contain one hash per sub-chunk plus the biome blob",
            ));
        }
    } else if !packet.cache_metadata.is_empty() {
        return Err(CodecError::InvalidPacketFields(
            "cache metadata is not allowed when caching is disabled",
        ));
    }
    if packet.serialized_chunk_data.len() > MAX_LEVEL_CHUNK_DATA_SIZE {
        return Err(CodecError::LengthLimitExceeded {
            length: packet.serialized_chunk_data.len(),
            limit: MAX_LEVEL_CHUNK_DATA_SIZE,
        });
    }
    if let Some(limit) = packet.client_sub_chunk_limit {
        if limit < -1 || limit > MAX_LEVEL_CHUNK_SUB_CHUNKS as i32 {
            return Err(CodecError::InvalidPacketFields(
                "client_sub_chunk_limit is outside the supported range",
            ));
        }
    }
    Ok(())
}

fn ensure_supported_version(version: ProtocolVersion) -> Result<()> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_chunk_packet_round_trips_signed_coordinates_and_payload() {
        let packet = LevelChunkPacket {
            chunk_x: -12,
            chunk_z: 24,
            dimension: -1,
            sub_chunk_count: 2,
            client_sub_chunk_limit: None,
            cache_enabled: false,
            cache_metadata: Vec::new(),
            serialized_chunk_data: vec![0, 1, 2, 3, 0xff],
            client_biome_update: true,
        };

        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                LevelChunkPacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
        }
    }

    #[test]
    fn level_chunk_supports_explicit_sub_chunk_request_mode() {
        let packet = LevelChunkPacket {
            sub_chunk_count: u32::MAX,
            client_sub_chunk_limit: Some(-1),
            ..LevelChunkPacket::default()
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            LevelChunkPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader).unwrap(),
            packet
        );

        let invalid = LevelChunkPacket {
            sub_chunk_count: u32::MAX,
            ..LevelChunkPacket::default()
        };
        assert!(invalid
            .encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default())
            .is_err());
    }

    #[test]
    fn level_chunk_cache_metadata_requires_exact_blob_count() {
        let packet = LevelChunkPacket {
            sub_chunk_count: 2,
            cache_enabled: true,
            cache_metadata: vec![1, 2],
            ..LevelChunkPacket::default()
        };
        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
        assert!(writer.is_empty());
    }

    #[test]
    fn level_chunk_rejects_oversized_counts_and_data() {
        let packet = LevelChunkPacket {
            sub_chunk_count: MAX_LEVEL_CHUNK_SUB_CHUNKS + 1,
            ..LevelChunkPacket::default()
        };
        let mut writer = Writer::default();
        assert!(packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .is_err());

        let packet = LevelChunkPacket {
            serialized_chunk_data: vec![0; MAX_LEVEL_CHUNK_DATA_SIZE + 1],
            ..LevelChunkPacket::default()
        };
        assert!(packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default())
            .is_err());
    }
}
