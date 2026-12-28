use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{BedrockPacketCodec, LOGIN_PACKET_ID, NETWORK_SETTINGS_PACKET_ID, PLAY_STATUS_PACKET_ID, REQUEST_NETWORK_SETTINGS_PACKET_ID};
use super::version::ProtocolVersion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i32)]
pub enum PlayStatus {
    LoginSuccess = 0,
    LoginFailedClientOld = 1,
    LoginFailedServerOld = 2,
    PlayerSpawn = 3,
    LoginFailedInvalidTenant = 4,
    LoginFailedEditionMismatchEduToVanilla = 5,
    LoginFailedEditionMismatchVanillaToEdu = 6,
    LoginFailedServerFullSubClient = 7,
    LoginFailedEditorMismatchEditorToVanilla = 8,
    LoginFailedEditorMismatchVanillaToEditor = 9,
}

impl TryFrom<i32> for PlayStatus {
    type Error = CodecError;
    fn try_from(value: i32) -> Result<Self> {
        match value {
            0 => Ok(Self::LoginSuccess),
            1 => Ok(Self::LoginFailedClientOld),
            2 => Ok(Self::LoginFailedServerOld),
            3 => Ok(Self::PlayerSpawn),
            4 => Ok(Self::LoginFailedInvalidTenant),
            5 => Ok(Self::LoginFailedEditionMismatchEduToVanilla),
            6 => Ok(Self::LoginFailedEditionMismatchVanillaToEdu),
            7 => Ok(Self::LoginFailedServerFullSubClient),
            8 => Ok(Self::LoginFailedEditorMismatchEditorToVanilla),
            9 => Ok(Self::LoginFailedEditorMismatchVanillaToEditor),
            value => Err(CodecError::UnsupportedEnumValue { type_name: "PlayStatus", value: value as u32 as u64 }),
        }
    }
}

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

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPacket {
    pub client_network_version: i32,
    pub connection_request: String,
}

impl BedrockPacketCodec for LoginPacket {
    const ID: u32 = LOGIN_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        if self.client_network_version != version.number() as i32 {
            return Err(CodecError::VersionFieldMismatch {
                field: "client_network_version",
                protocol: version.number(),
            });
        }
        writer.write_i32_be(self.client_network_version)?;
        writer.write_string(&self.connection_request)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let client_network_version = reader.read_i32_be()?;
        if client_network_version != version.number() as i32 {
            return Err(CodecError::VersionFieldMismatch {
                field: "client_network_version",
                protocol: version.number(),
            });
        }
        let connection_request = reader.read_string()?;
        ensure_consumed(reader)?;
        Ok(Self { client_network_version, connection_request })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayStatusPacket {
    pub status: PlayStatus,
}

impl BedrockPacketCodec for PlayStatusPacket {
    const ID: u32 = PLAY_STATUS_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_i32_be(self.status as i32)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let status = PlayStatus::try_from(reader.read_i32_be()?)?;
        ensure_consumed(reader)?;
        Ok(Self { status })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RequestNetworkSettingsPacket { pub client_network_version: i32 }

impl BedrockPacketCodec for RequestNetworkSettingsPacket {
    const ID: u32 = REQUEST_NETWORK_SETTINGS_PACKET_ID;
    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_i32_be(self.client_network_version)
    }
    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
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
        ensure_supported_version(version)?;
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

fn ensure_supported_version(version: ProtocolVersion) -> Result<()> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    Ok(())
}

fn ensure_consumed(reader: &Reader<'_>) -> Result<()> {
    if reader.remaining() != 0 { return Err(CodecError::TrailingBytes(reader.remaining())); }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_packet_uses_big_endian_version_and_bounded_connection_request_string() {
        let packet = LoginPacket {
            client_network_version: 2225,
            connection_request: "{\"chain\":[]}".to_owned(),
        };
        let mut writer = Writer::default();
        packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer).unwrap();
        assert_eq!(&writer.as_slice()[..4], &[0, 0, 0x08, 0xb1]);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(LoginPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(), packet);
    }

    #[test]
    fn login_packet_rejects_protocol_mismatch_and_oversized_connection_request() {
        let packet = LoginPacket { client_network_version: 2225, connection_request: String::new() };
        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::VersionFieldMismatch { field: "client_network_version", .. })
        ));
        assert!(writer.is_empty());

        let mut payload = vec![0, 0, 0x08, 0xb1];
        payload.extend_from_slice(&[0x81, 0x80, 0x40]);
        let mut reader = Reader::new(&payload);
        assert!(matches!(
            LoginPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
    }

    #[test]
    fn play_status_uses_big_endian_i32_values() {
        let packet = PlayStatusPacket { status: PlayStatus::LoginSuccess };
        let mut writer = Writer::default();
        packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer).unwrap();
        assert_eq!(writer.as_slice(), &[0, 0, 0, 0]);
        let mut reader = Reader::new(&[0, 0, 0, 3]);
        assert_eq!(
            PlayStatusPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(),
            PlayStatusPacket { status: PlayStatus::PlayerSpawn }
        );
        let mut reader = Reader::new(&[0, 0, 0, 10]);
        assert!(matches!(
            PlayStatusPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::UnsupportedEnumValue { type_name: "PlayStatus", .. })
        ));
    }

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
