use super::{
    binary::{CodecError, Reader, Result, Writer},
    packet::BedrockPacketCodec,
    version::ProtocolVersion,
};

pub const CLIENT_CACHE_BLOB_STATUS_PACKET_ID: u32 = 135;
pub const MAX_CLIENT_CACHE_BLOB_IDS: usize = 4095;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ClientCacheBlobStatusPacket {
    pub missing_ids: Vec<u64>,
    pub found_ids: Vec<u64>,
}

impl BedrockPacketCodec for ClientCacheBlobStatusPacket {
    const ID: u32 = CLIENT_CACHE_BLOB_STATUS_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        for ids in [&self.missing_ids, &self.found_ids] {
            if ids.len() > MAX_CLIENT_CACHE_BLOB_IDS {
                return Err(CodecError::LengthLimitExceeded {
                    length: ids.len(),
                    limit: MAX_CLIENT_CACHE_BLOB_IDS,
                });
            }
            writer.write_var_u32(
                u32::try_from(ids.len()).map_err(|_| CodecError::LengthOverflow)?,
            )?;
            for id in ids {
                writer.write_u64_le(*id)?;
            }
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let missing_ids = read_ids(reader)?;
        let found_ids = read_ids(reader)?;
        if !reader.is_empty() {
            return Err(CodecError::TrailingBytes(reader.remaining()));
        }
        Ok(Self {
            missing_ids,
            found_ids,
        })
    }
}

fn read_ids(reader: &mut Reader<'_>) -> Result<Vec<u64>> {
    let count = usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
    if count > MAX_CLIENT_CACHE_BLOB_IDS {
        return Err(CodecError::LengthLimitExceeded {
            length: count,
            limit: MAX_CLIENT_CACHE_BLOB_IDS,
        });
    }
    let mut ids = Vec::with_capacity(count.min(256));
    for _ in 0..count {
        ids.push(reader.read_u64_le()?);
    }
    Ok(ids)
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
    fn round_trips_missing_and_found_blob_ids() {
        let packet = ClientCacheBlobStatusPacket {
            missing_ids: vec![0x0102_0304_0506_0708, u64::MAX],
            found_ids: vec![0x8877_6655_4433_2211],
        };
        let version = ProtocolVersion::V1_26_70;
        let mut writer = Writer::default();
        packet.encode_payload(version, &mut writer).unwrap();

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            ClientCacheBlobStatusPacket::decode_payload(version, &mut reader).unwrap(),
            packet
        );
        assert!(reader.is_empty());
    }

    #[test]
    fn accepts_empty_blob_status_lists() {
        let mut reader = Reader::new(&[0, 0]);
        assert_eq!(
            ClientCacheBlobStatusPacket::decode_payload(
                ProtocolVersion::V1_26_70,
                &mut reader
            )
            .unwrap(),
            ClientCacheBlobStatusPacket::default()
        );
    }

    #[test]
    fn rejects_oversized_blob_status_lists_and_trailing_bytes() {
        let mut oversized = Writer::default();
        oversized
            .write_var_u32((MAX_CLIENT_CACHE_BLOB_IDS + 1) as u32)
            .unwrap();
        oversized.write_var_u32(0).unwrap();
        let mut reader = Reader::new(oversized.as_slice());
        assert!(matches!(
            ClientCacheBlobStatusPacket::decode_payload(
                ProtocolVersion::V1_26_70,
                &mut reader
            ),
            Err(CodecError::LengthLimitExceeded { .. })
        ));

        let mut reader = Reader::new(&[0, 0, 0]);
        assert_eq!(
            ClientCacheBlobStatusPacket::decode_payload(
                ProtocolVersion::V1_26_70,
                &mut reader
            ),
            Err(CodecError::TrailingBytes(1))
        );
    }
}
