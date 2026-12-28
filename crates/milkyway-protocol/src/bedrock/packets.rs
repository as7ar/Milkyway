use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{BedrockPacketCodec, NETWORK_SETTINGS_PACKET_ID, REQUEST_NETWORK_SETTINGS_PACKET_ID};
use super::version::ProtocolVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum PacketCompressionAlgorithm { Zlib = 0, Snappy = 1, None = u16::MAX }

impl TryFrom<u16> for PacketCompressionAlgorithm {
    type Error = CodecError;
    fn try_from(value: u16) -> Result<Self> {
        match value {
            0 => Ok(Self::Zlib),
            1 => Ok(Self::Snappy),
            u16::MAX => Ok(Self::None),
            value => Err(CodecError::UnsupportedEnumValue { type_name: "PacketCompressionAlgorithm", value: u64::from(value) }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SctpRecoveryProfile { Default = 0, Fast = 1, Balanced = 2 }

impl TryFrom<u8> for SctpRecoveryProfile {
    type Error = CodecError;
    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Default),
            1 => Ok(Self::Fast),
            2 => Ok(Self::Balanced),
            value => Err(CodecError::UnsupportedEnumValue { type_name: "SctpRecoveryProfile", value: u64::from(value) }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestNetworkSettingsPacket { pub client_network_version: i32 }

impl BedrockPacketCodec for RequestNetworkSettingsPacket {
    const ID: u32 = REQUEST_NETWORK_SETTINGS_PACKET_ID;
    fn encode_payload(&self, _version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        writer.write_i32_be(self.client_network_version)
    }
    fn decode_payload(_version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        let packet = Self { client_network_version: reader.read_i32_be()? };
        ensure_consumed(reader)?;
        Ok(packet)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NetworkSettingsPacket {
    pub compression_threshold: u16,
    pub compression_algorithm: PacketCompressionAlgorithm,
    pub client_throttle_enabled: bool,
    pub client_throttle_threshold: u8,
    pub client_throttle_scalar: f32,
    pub sctp_recovery_profile: Option<SctpRecoveryProfile>,
}

impl BedrockPacketCodec for NetworkSettingsPacket {
    const ID: u32 = NETWORK_SETTINGS_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        let has_profile = version.number() >= ProtocolVersion::V1_26_70.number();
        if has_profile != self.sctp_recovery_profile.is_some() {
            return Err(CodecError::VersionFieldMismatch { field: "sctp_recovery_profile", protocol: version.number() });
        }
        writer.write_u16_le(self.compression_threshold)?;
        writer.write_u16_le(self.compression_algorithm as u16)?;
        writer.write_bool(self.client_throttle_enabled)?;
        writer.write_u8(self.client_throttle_threshold)?;
        writer.write_f32_le(self.client_throttle_scalar)?;
        if let Some(profile) = self.sctp_recovery_profile {
            writer.write_u8(profile as u8)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        let compression_threshold = reader.read_u16_le()?;
        let compression_algorithm = PacketCompressionAlgorithm::try_from(reader.read_u16_le()?)?;
        let client_throttle_enabled = reader.read_bool()?;
        let client_throttle_threshold = reader.read_u8()?;
        let client_throttle_scalar = reader.read_f32_le()?;
        let sctp_recovery_profile = if version.number() >= ProtocolVersion::V1_26_70.number() {
            Some(SctpRecoveryProfile::try_from(reader.read_u8()?)?)
        } else { None };
        ensure_consumed(reader)?;
        Ok(Self { compression_threshold, compression_algorithm, client_throttle_enabled, client_throttle_threshold, client_throttle_scalar, sctp_recovery_profile })
    }
}

fn ensure_consumed(reader: &Reader<'_>) -> Result<()> {
    if reader.remaining() != 0 { return Err(CodecError::TrailingBytes(reader.remaining())); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_network_settings_uses_big_endian_client_version() {
        let packet = RequestNetworkSettingsPacket { client_network_version: 2259 };
        let mut writer = Writer::default();
        packet.encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();
        assert_eq!(writer.as_slice(), &[0, 0, 0x08, 0xd3]);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(RequestNetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader).unwrap(), packet);
    }

    #[test]
    fn network_settings_round_trips_both_protocol_layouts() {
        let old = NetworkSettingsPacket {
            compression_threshold: 512,
            compression_algorithm: PacketCompressionAlgorithm::None,
            client_throttle_enabled: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
            sctp_recovery_profile: None,
        };
        let mut writer = Writer::default();
        old.encode_payload(ProtocolVersion::V1_26_60, &mut writer).unwrap();
        assert_eq!(writer.len(), 10);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(), old);

        let new = NetworkSettingsPacket {
            compression_threshold: 512,
            compression_algorithm: PacketCompressionAlgorithm::Zlib,
            client_throttle_enabled: true,
            client_throttle_threshold: 8,
            client_throttle_scalar: 0.5,
            sctp_recovery_profile: Some(SctpRecoveryProfile::Balanced),
        };
        let mut writer = Writer::default();
        new.encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();
        assert_eq!(writer.len(), 11);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader).unwrap(), new);
    }

    #[test]
    fn rejects_unsupported_protocol_versions_before_reading_or_writing() {
        let packet = NetworkSettingsPacket {
            compression_threshold: 0,
            compression_algorithm: PacketCompressionAlgorithm::None,
            client_throttle_enabled: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
            sctp_recovery_profile: None,
        };
        let version = ProtocolVersion(2272);
        let mut writer = Writer::default();
        assert_eq!(packet.encode_payload(version, &mut writer), Err(CodecError::UnsupportedProtocolVersion(2272)));
        assert!(writer.is_empty());
        let mut reader = Reader::new(&[1, 2, 3]);
        assert_eq!(NetworkSettingsPacket::decode_payload(version, &mut reader), Err(CodecError::UnsupportedProtocolVersion(2272)));
        assert_eq!(reader.position(), 0);
    }

    #[test]
    fn rejects_version_mismatch_unknown_enums_and_trailing_bytes() {
        let packet = NetworkSettingsPacket {
            compression_threshold: 512,
            compression_algorithm: PacketCompressionAlgorithm::Zlib,
            client_throttle_enabled: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
            sctp_recovery_profile: Some(SctpRecoveryProfile::Default),
        };
        let mut writer = Writer::default();
        assert!(matches!(packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer), Err(CodecError::VersionFieldMismatch { .. })));
        assert!(writer.is_empty());
        assert!(matches!(PacketCompressionAlgorithm::try_from(42), Err(CodecError::UnsupportedEnumValue { .. })));
        let mut reader = Reader::new(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xAA]);
        assert_eq!(NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader), Err(CodecError::TrailingBytes(1)));
    }
}
