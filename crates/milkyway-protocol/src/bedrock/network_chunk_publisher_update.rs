use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{BedrockPacketCodec, NETWORK_CHUNK_PUBLISHER_UPDATE_PACKET_ID};
use super::version::ProtocolVersion;

pub const MAX_SAVED_CHUNKS: usize = 4096;
pub const MAX_CHUNK_PUBLISHER_RADIUS: u32 = 16_384;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NetworkChunkPublisherUpdatePacket {
    pub position: [i32; 3],
    pub radius: u32,
    pub saved_chunks: Vec<(i32, i32)>,
}

impl BedrockPacketCodec for NetworkChunkPublisherUpdatePacket {
    const ID: u32 = NETWORK_CHUNK_PUBLISHER_UPDATE_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        validate_packet(self)?;
        for coordinate in self.position {
            writer.write_var_i32(coordinate)?;
        }
        writer.write_var_u32(self.radius)?;
        writer.write_u32_le(
            u32::try_from(self.saved_chunks.len()).map_err(|_| CodecError::LengthOverflow)?,
        )?;
        for (chunk_x, chunk_z) in &self.saved_chunks {
            writer.write_var_i32(*chunk_x)?;
            writer.write_var_i32(*chunk_z)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let position = [
            reader.read_var_i32()?,
            reader.read_var_i32()?,
            reader.read_var_i32()?,
        ];
        let radius = reader.read_var_u32()?;
        let saved_chunk_count = usize::try_from(reader.read_u32_le()?)
            .map_err(|_| CodecError::LengthOverflow)?;
        if saved_chunk_count > MAX_SAVED_CHUNKS {
            return Err(CodecError::LengthLimitExceeded {
                length: saved_chunk_count,
                limit: MAX_SAVED_CHUNKS,
            });
        }
        let mut saved_chunks = Vec::with_capacity(saved_chunk_count);
        for _ in 0..saved_chunk_count {
            saved_chunks.push((reader.read_var_i32()?, reader.read_var_i32()?));
        }
        if !reader.is_empty() {
            return Err(CodecError::TrailingBytes(reader.remaining()));
        }
        let packet = Self { position, radius, saved_chunks };
        validate_packet(&packet)?;
        Ok(packet)
    }
}

fn validate_packet(packet: &NetworkChunkPublisherUpdatePacket) -> Result<()> {
    if packet.radius > MAX_CHUNK_PUBLISHER_RADIUS {
        return Err(CodecError::InvalidPacketFields(
            "chunk publisher radius exceeds the supported limit",
        ));
    }
    if packet.saved_chunks.len() > MAX_SAVED_CHUNKS {
        return Err(CodecError::LengthLimitExceeded {
            length: packet.saved_chunks.len(),
            limit: MAX_SAVED_CHUNKS,
        });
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
    fn network_chunk_publisher_update_matches_wire_layout() {
        let packet = NetworkChunkPublisherUpdatePacket {
            position: [-1, 64, -2],
            radius: 80,
            saved_chunks: Vec::new(),
        };
        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            assert_eq!(writer.as_slice(), &[1, 128, 1, 3, 0x50, 0, 0, 0, 0]);
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                NetworkChunkPublisherUpdatePacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
        }
    }

    #[test]
    fn network_chunk_publisher_update_round_trips_saved_chunks() {
        let packet = NetworkChunkPublisherUpdatePacket {
            position: [32, 70, -48],
            radius: 80,
            saved_chunks: vec![(2, -3), (-4, 5)],
        };
        let mut writer = Writer::default();
        packet.encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            NetworkChunkPublisherUpdatePacket::decode_payload(
                ProtocolVersion::V1_26_70, &mut reader
            ).unwrap(),
            packet
        );
    }

    #[test]
    fn network_chunk_publisher_update_rejects_excessive_saved_chunks_and_radius() {
        let packet = NetworkChunkPublisherUpdatePacket {
            saved_chunks: vec![(0, 0); MAX_SAVED_CHUNKS + 1],
            ..NetworkChunkPublisherUpdatePacket::default()
        };
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default()),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
        let packet = NetworkChunkPublisherUpdatePacket {
            radius: MAX_CHUNK_PUBLISHER_RADIUS + 1,
            ..NetworkChunkPublisherUpdatePacket::default()
        };
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default()),
            Err(CodecError::InvalidPacketFields(_))
        ));
        let mut writer = Writer::default();
        writer.write_var_i32(0).unwrap();
        writer.write_var_i32(0).unwrap();
        writer.write_var_i32(0).unwrap();
        writer.write_var_u32(80).unwrap();
        writer.write_u32_le((MAX_SAVED_CHUNKS + 1) as u32).unwrap();
        assert!(matches!(
            NetworkChunkPublisherUpdatePacket::decode_payload(
                ProtocolVersion::V1_26_70,
                &mut Reader::new(writer.as_slice())
            ),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
    }
}
