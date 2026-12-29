use super::binary::{CodecError, Reader, Result, Writer, DEFAULT_MAX_STRING_SIZE};
use super::packet::{
    BedrockPacketCodec, LOGIN_PACKET_ID, NETWORK_SETTINGS_PACKET_ID, PLAY_STATUS_PACKET_ID,
    REQUEST_NETWORK_SETTINGS_PACKET_ID,
};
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
            value => Err(CodecError::UnsupportedEnumValue {
                type_name: "PlayStatus",
                value: value as u32 as u64,
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u16)]
pub enum PacketCompressionAlgorithm {
    Zlib = 0,
    Snappy = 1,
    None = u16::MAX,
}

impl TryFrom<u16> for PacketCompressionAlgorithm {
    type Error = CodecError;
    fn try_from(value: u16) -> Result<Self> {
        match value {
            0 => Ok(Self::Zlib),
            1 => Ok(Self::Snappy),
            u16::MAX => Ok(Self::None),
            value => Err(CodecError::UnsupportedEnumValue {
                type_name: "PacketCompressionAlgorithm",
                value: u64::from(value),
            }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum SctpRecoveryProfile {
    Default = 0,
    Fast = 1,
    Balanced = 2,
}

impl TryFrom<u8> for SctpRecoveryProfile {
    type Error = CodecError;
    fn try_from(value: u8) -> Result<Self> {
        match value {
            0 => Ok(Self::Default),
            1 => Ok(Self::Fast),
            2 => Ok(Self::Balanced),
            value => Err(CodecError::UnsupportedEnumValue {
                type_name: "SctpRecoveryProfile",
                value: u64::from(value),
            }),
        }
    }
}

pub const MAX_LOGIN_TOKENS_SIZE: usize = DEFAULT_MAX_STRING_SIZE * 2 + 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum LoginAuthenticationType {
    Full = 0,
    Guest = 1,
    SelfSigned = 2,
}

impl TryFrom<u64> for LoginAuthenticationType {
    type Error = CodecError;

    fn try_from(value: u64) -> Result<Self> {
        match value {
            0 => Ok(Self::Full),
            1 => Ok(Self::Guest),
            2 => Ok(Self::SelfSigned),
            value => Err(CodecError::UnsupportedEnumValue {
                type_name: "LoginAuthenticationType",
                value,
            }),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginIdentityEnvelope {
    pub authentication_type: LoginAuthenticationType,
    pub token: String,
    pub certificate_chain: Vec<String>,
}

impl LoginIdentityEnvelope {
    pub fn parse(input: &str) -> Result<Self> {
        let value: serde_json::Value =
            serde_json::from_str(input).map_err(|_| CodecError::InvalidJson)?;
        validate_json_depth(&value, 0)?;

        let object = value
            .as_object()
            .ok_or(CodecError::InvalidLoginEnvelope("root must be an object"))?;

        let legacy_chain = object.get("chain");
        let authentication_type = match object
            .get("AuthenticationType")
            .and_then(serde_json::Value::as_u64)
        {
            Some(value) => LoginAuthenticationType::try_from(value)?,
            None if legacy_chain.is_some() => LoginAuthenticationType::Full,
            None => {
                return Err(CodecError::InvalidLoginEnvelope(
                    "missing AuthenticationType",
                ))
            }
        };

        let token = match object.get("Token") {
            Some(serde_json::Value::String(token)) => token.clone(),
            Some(_) => return Err(CodecError::InvalidLoginEnvelope("Token must be a string")),
            None => String::new(),
        };

        let certificate_chain = if let Some(certificate) = object.get("Certificate") {
            let certificate = certificate
                .as_str()
                .ok_or(CodecError::InvalidLoginEnvelope(
                    "Certificate must be a JSON string",
                ))?;
            let certificate: serde_json::Value =
                serde_json::from_str(certificate).map_err(|_| CodecError::InvalidJson)?;
            validate_json_depth(&certificate, 0)?;
            parse_certificate_chain(&certificate)?
        } else if let Some(chain) = legacy_chain {
            parse_chain(chain)?
        } else {
            Vec::new()
        };

        if token.is_empty() && certificate_chain.is_empty() {
            return Err(CodecError::InvalidLoginEnvelope(
                "missing Token and certificate chain",
            ));
        }
        if authentication_type == LoginAuthenticationType::SelfSigned && token.is_empty() {
            return Err(CodecError::InvalidLoginEnvelope(
                "SelfSigned authentication requires Token",
            ));
        }

        Ok(Self {
            authentication_type,
            token,
            certificate_chain,
        })
    }
}

fn parse_certificate_chain(certificate: &serde_json::Value) -> Result<Vec<String>> {
    let chain = certificate
        .get("chain")
        .ok_or(CodecError::InvalidLoginEnvelope(
            "Certificate is missing chain",
        ))?;
    parse_chain(chain)
}

fn parse_chain(value: &serde_json::Value) -> Result<Vec<String>> {
    let chain = value
        .as_array()
        .ok_or(CodecError::InvalidLoginEnvelope("chain must be an array"))?;
    if chain.len() > 3 {
        return Err(CodecError::InvalidLoginEnvelope(
            "certificate chain exceeds three tokens",
        ));
    }
    chain
        .iter()
        .map(|token| {
            token
                .as_str()
                .filter(|token| !token.is_empty())
                .map(str::to_owned)
                .ok_or(CodecError::InvalidLoginEnvelope(
                    "chain entries must be non-empty strings",
                ))
        })
        .collect()
}

fn validate_json_depth(value: &serde_json::Value, depth: usize) -> Result<()> {
    match value {
        serde_json::Value::Array(items) => {
            let next = depth + 1;
            if next > 64 {
                return Err(CodecError::InvalidLoginEnvelope(
                    "JSON nesting exceeds 64 levels",
                ));
            }
            for item in items {
                validate_json_depth(item, next)?;
            }
        }
        serde_json::Value::Object(object) => {
            let next = depth + 1;
            if next > 64 {
                return Err(CodecError::InvalidLoginEnvelope(
                    "JSON nesting exceeds 64 levels",
                ));
            }
            for item in object.values() {
                validate_json_depth(item, next)?;
            }
        }
        _ => {}
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginTokens {
    pub identity: String,
    pub client: String,
}

impl LoginTokens {
    pub fn parse_identity_envelope(&self) -> Result<LoginIdentityEnvelope> {
        LoginIdentityEnvelope::parse(&self.identity)
    }

    fn encode(&self) -> Result<Vec<u8>> {
        let mut writer = Writer::new(MAX_LOGIN_TOKENS_SIZE);
        write_little_string(&mut writer, &self.identity)?;
        write_little_string(&mut writer, &self.client)?;
        Ok(writer.into_inner())
    }

    fn decode(input: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(input);
        let identity = read_little_string(&mut reader)?;
        let client = read_little_string(&mut reader)?;
        ensure_consumed(&reader)?;
        Ok(Self { identity, client })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginPacket {
    pub client_network_version: i32,
    pub tokens: LoginTokens,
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
        let tokens = self.tokens.encode()?;
        writer.write_i32_be(self.client_network_version)?;
        writer.write_bytes(&tokens)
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
        let tokens = LoginTokens::decode(&reader.read_bytes(MAX_LOGIN_TOKENS_SIZE)?)?;
        ensure_consumed(reader)?;
        Ok(Self {
            client_network_version,
            tokens,
        })
    }
}

fn write_little_string(writer: &mut Writer, value: &str) -> Result<()> {
    if value.len() > DEFAULT_MAX_STRING_SIZE {
        return Err(CodecError::LengthLimitExceeded {
            length: value.len(),
            limit: DEFAULT_MAX_STRING_SIZE,
        });
    }
    let length = u32::try_from(value.len()).map_err(|_| CodecError::LengthOverflow)?;
    writer.write_u32_le(length)?;
    writer.write_slice(value.as_bytes())
}

fn read_little_string(reader: &mut Reader<'_>) -> Result<String> {
    let length = usize::try_from(reader.read_u32_le()?).map_err(|_| CodecError::LengthOverflow)?;
    if length > DEFAULT_MAX_STRING_SIZE {
        return Err(CodecError::LengthLimitExceeded {
            length,
            limit: DEFAULT_MAX_STRING_SIZE,
        });
    }
    let bytes = reader.read_slice(length)?;
    String::from_utf8(bytes.to_vec()).map_err(|_| CodecError::InvalidUtf8)
}

pub const MAX_HANDSHAKE_TOKEN_SIZE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerToClientHandshakePacket {
    pub token: String,
}

impl BedrockPacketCodec for ServerToClientHandshakePacket {
    const ID: u32 = super::packet::SERVER_TO_CLIENT_HANDSHAKE_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        if self.token.len() > MAX_HANDSHAKE_TOKEN_SIZE {
            return Err(CodecError::LengthLimitExceeded {
                length: self.token.len(),
                limit: MAX_HANDSHAKE_TOKEN_SIZE,
            });
        }
        let length = u32::try_from(self.token.len()).map_err(|_| CodecError::LengthOverflow)?;
        writer.write_var_u32(length)?;
        writer.write_slice(self.token.as_bytes())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let length =
            usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
        if length > MAX_HANDSHAKE_TOKEN_SIZE {
            return Err(CodecError::LengthLimitExceeded {
                length,
                limit: MAX_HANDSHAKE_TOKEN_SIZE,
            });
        }
        let token = String::from_utf8(reader.read_slice(length)?.to_vec())
            .map_err(|_| CodecError::InvalidUtf8)?;
        ensure_consumed(reader)?;
        Ok(Self { token })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ClientToServerHandshakePacket;

impl BedrockPacketCodec for ClientToServerHandshakePacket {
    const ID: u32 = super::packet::CLIENT_TO_SERVER_HANDSHAKE_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, _writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        ensure_consumed(reader)?;
        Ok(Self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisconnectMessages {
    pub message: String,
    pub filtered_message: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DisconnectPacket {
    pub reason: i32,
    pub hide_disconnect_reason: bool,
    pub messages: Option<DisconnectMessages>,
}

impl BedrockPacketCodec for DisconnectPacket {
    const ID: u32 = super::packet::DISCONNECT_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        if self.hide_disconnect_reason != self.messages.is_none() {
            return Err(CodecError::InvalidPacketFields(
                "disconnect messages must be omitted only when hide_disconnect_reason is true",
            ));
        }
        writer.write_var_i32(self.reason)?;
        writer.write_bool(self.hide_disconnect_reason)?;
        if let Some(messages) = &self.messages {
            writer.write_string(&messages.message)?;
            writer.write_string(&messages.filtered_message)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let reason = reader.read_var_i32()?;
        let hide_disconnect_reason = reader.read_bool()?;
        let messages = if hide_disconnect_reason {
            None
        } else {
            Some(DisconnectMessages {
                message: reader.read_string()?,
                filtered_message: reader.read_string()?,
            })
        };
        ensure_consumed(reader)?;
        Ok(Self {
            reason,
            hide_disconnect_reason,
            messages,
        })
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
pub struct RequestNetworkSettingsPacket {
    pub client_network_version: i32,
}

impl BedrockPacketCodec for RequestNetworkSettingsPacket {
    const ID: u32 = REQUEST_NETWORK_SETTINGS_PACKET_ID;
    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_i32_be(self.client_network_version)
    }
    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let packet = Self {
            client_network_version: reader.read_i32_be()?,
        };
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
            return Err(CodecError::VersionFieldMismatch {
                field: "sctp_recovery_profile",
                protocol: version.number(),
            });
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
        ensure_supported_version(version)?;
        let compression_threshold = reader.read_u16_le()?;
        let compression_algorithm = PacketCompressionAlgorithm::try_from(reader.read_u16_le()?)?;
        let client_throttle_enabled = reader.read_bool()?;
        let client_throttle_threshold = reader.read_u8()?;
        let client_throttle_scalar = reader.read_f32_le()?;
        let sctp_recovery_profile = if version.number() >= ProtocolVersion::V1_26_70.number() {
            Some(SctpRecoveryProfile::try_from(reader.read_u8()?)?)
        } else {
            None
        };
        ensure_consumed(reader)?;
        Ok(Self {
            compression_threshold,
            compression_algorithm,
            client_throttle_enabled,
            client_throttle_threshold,
            client_throttle_scalar,
            sctp_recovery_profile,
        })
    }
}

fn ensure_supported_version(version: ProtocolVersion) -> Result<()> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    Ok(())
}

fn ensure_consumed(reader: &Reader<'_>) -> Result<()> {
    if reader.remaining() != 0 {
        return Err(CodecError::TrailingBytes(reader.remaining()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_packet_encodes_the_length_prefixed_little_endian_token_pair() {
        let packet = LoginPacket {
            client_network_version: 2225,
            tokens: LoginTokens {
                identity: "{}".to_owned(),
                client: "x".to_owned(),
            },
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_60, &mut writer)
            .unwrap();
        assert_eq!(
            writer.as_slice(),
            &[0, 0, 0x08, 0xb1, 11, 2, 0, 0, 0, b'{', b'}', 1, 0, 0, 0, b'x']
        );

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            LoginPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(),
            packet
        );
    }

    #[test]
    fn login_packet_rejects_protocol_mismatch_and_oversized_token_envelope() {
        let packet = LoginPacket {
            client_network_version: 2225,
            tokens: LoginTokens {
                identity: String::new(),
                client: String::new(),
            },
        };
        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::VersionFieldMismatch {
                field: "client_network_version",
                ..
            })
        ));
        assert!(writer.is_empty());

        let mut writer = Writer::default();
        writer.write_i32_be(2225).unwrap();
        writer
            .write_var_u32((MAX_LOGIN_TOKENS_SIZE + 1) as u32)
            .unwrap();
        let mut reader = Reader::new(writer.as_slice());
        assert!(matches!(
            LoginPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
    }

    #[test]
    fn login_tokens_reject_oversized_little_endian_strings_and_trailing_bytes() {
        let mut writer = Writer::default();
        writer
            .write_u32_le((DEFAULT_MAX_STRING_SIZE + 1) as u32)
            .unwrap();
        let input = writer.into_inner();
        assert!(matches!(
            LoginTokens::decode(&input),
            Err(CodecError::LengthLimitExceeded { .. })
        ));

        let mut writer = Writer::default();
        write_little_string(&mut writer, "{}").unwrap();
        write_little_string(&mut writer, "x").unwrap();
        writer.write_u8(0xff).unwrap();
        assert_eq!(
            LoginTokens::decode(writer.as_slice()),
            Err(CodecError::TrailingBytes(1))
        );
    }

    #[test]
    fn play_status_uses_big_endian_i32_values() {
        let packet = PlayStatusPacket {
            status: PlayStatus::LoginSuccess,
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_60, &mut writer)
            .unwrap();
        assert_eq!(writer.as_slice(), &[0, 0, 0, 0]);
        let mut reader = Reader::new(&[0, 0, 0, 3]);
        assert_eq!(
            PlayStatusPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(),
            PlayStatusPacket {
                status: PlayStatus::PlayerSpawn
            }
        );
        let mut reader = Reader::new(&[0, 0, 0, 10]);
        assert!(matches!(
            PlayStatusPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::UnsupportedEnumValue {
                type_name: "PlayStatus",
                ..
            })
        ));
    }

    #[test]
    fn request_network_settings_uses_big_endian_client_version() {
        let packet = RequestNetworkSettingsPacket {
            client_network_version: 2259,
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        assert_eq!(writer.as_slice(), &[0, 0, 0x08, 0xd3]);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            RequestNetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader)
                .unwrap(),
            packet
        );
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
        old.encode_payload(ProtocolVersion::V1_26_60, &mut writer)
            .unwrap();
        assert_eq!(writer.len(), 10);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(),
            old
        );

        let new = NetworkSettingsPacket {
            compression_threshold: 512,
            compression_algorithm: PacketCompressionAlgorithm::Zlib,
            client_throttle_enabled: true,
            client_throttle_threshold: 8,
            client_throttle_scalar: 0.5,
            sctp_recovery_profile: Some(SctpRecoveryProfile::Balanced),
        };
        let mut writer = Writer::default();
        new.encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        assert_eq!(writer.len(), 11);
        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader).unwrap(),
            new
        );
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
        assert_eq!(
            packet.encode_payload(version, &mut writer),
            Err(CodecError::UnsupportedProtocolVersion(2272))
        );
        assert!(writer.is_empty());
        let mut reader = Reader::new(&[1, 2, 3]);
        assert_eq!(
            NetworkSettingsPacket::decode_payload(version, &mut reader),
            Err(CodecError::UnsupportedProtocolVersion(2272))
        );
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
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer),
            Err(CodecError::VersionFieldMismatch { .. })
        ));
        assert!(writer.is_empty());
        assert!(matches!(
            PacketCompressionAlgorithm::try_from(42),
            Err(CodecError::UnsupportedEnumValue { .. })
        ));
        let mut reader = Reader::new(&[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xAA]);
        assert_eq!(
            NetworkSettingsPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::TrailingBytes(1))
        );
    }

    #[test]
    fn parses_modern_full_authentication_envelope() {
        let identity = serde_json::json!({
            "AuthenticationType": 0,
            "Token": "multiplayer.jwt",
            "Certificate": "{\"chain\":[]}"
        })
        .to_string();
        let envelope = LoginIdentityEnvelope::parse(&identity).unwrap();
        assert_eq!(envelope.authentication_type, LoginAuthenticationType::Full);
        assert_eq!(envelope.token, "multiplayer.jwt");
        assert!(envelope.certificate_chain.is_empty());
    }

    #[test]
    fn parses_self_signed_and_legacy_chain_envelopes() {
        let offline = serde_json::json!({
            "AuthenticationType": 2,
            "Token": "self-signed.jwt",
            "Certificate": "{\"chain\":[]}"
        })
        .to_string();
        let parsed = LoginIdentityEnvelope::parse(&offline).unwrap();
        assert_eq!(
            parsed.authentication_type,
            LoginAuthenticationType::SelfSigned
        );
        assert_eq!(parsed.token, "self-signed.jwt");

        let legacy = r#"{"chain":["one","two","three"]}"#;
        let parsed = LoginIdentityEnvelope::parse(legacy).unwrap();
        assert_eq!(parsed.authentication_type, LoginAuthenticationType::Full);
        assert_eq!(parsed.certificate_chain, ["one", "two", "three"]);
    }

    #[test]
    fn preserves_guest_type_for_auth_policy_to_reject() {
        let guest = r#"{"AuthenticationType":1,"Token":"guest.jwt"}"#;
        let parsed = LoginIdentityEnvelope::parse(guest).unwrap();
        assert_eq!(parsed.authentication_type, LoginAuthenticationType::Guest);
    }

    #[test]
    fn rejects_invalid_auth_envelopes_and_excessive_json_depth() {
        assert_eq!(
            LoginIdentityEnvelope::parse("{"),
            Err(CodecError::InvalidJson)
        );
        assert!(matches!(
            LoginIdentityEnvelope::parse(r#"{"AuthenticationType":3,"Token":"x"}"#),
            Err(CodecError::UnsupportedEnumValue {
                type_name: "LoginAuthenticationType",
                ..
            })
        ));
        assert!(matches!(
            LoginIdentityEnvelope::parse(
                r#"{"AuthenticationType":0,"Token":"x","Certificate":"{}"}"#
            ),
            Err(CodecError::InvalidLoginEnvelope(_))
        ));

        let mut nested = "null".to_owned();
        for _ in 0..65 {
            nested = format!("[{nested}]");
        }
        let nested: serde_json::Value = serde_json::from_str(&nested).unwrap();
        let certificate = serde_json::json!({"chain": [], "nested": nested}).to_string();
        let identity = serde_json::json!({
            "AuthenticationType": 0,
            "Token": "x",
            "Certificate": certificate
        })
        .to_string();
        assert!(matches!(
            LoginIdentityEnvelope::parse(&identity),
            Err(CodecError::InvalidLoginEnvelope(
                "JSON nesting exceeds 64 levels"
            ))
        ));
    }

    #[test]
    fn server_to_client_handshake_uses_bounded_web_token_string() {
        let packet = ServerToClientHandshakePacket {
            token: "header.payload.signature".to_owned(),
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_60, &mut writer)
            .unwrap();
        assert_eq!(writer.as_slice()[0], packet.token.len() as u8);
        assert_eq!(&writer.as_slice()[1..], packet.token.as_bytes());

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            ServerToClientHandshakePacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader)
                .unwrap(),
            packet
        );
    }

    #[test]
    fn server_to_client_handshake_rejects_oversized_and_invalid_tokens() {
        let packet = ServerToClientHandshakePacket {
            token: "x".repeat(MAX_HANDSHAKE_TOKEN_SIZE + 1),
        };
        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
        assert!(writer.is_empty());

        let mut reader = Reader::new(&[1, 0xff]);
        assert_eq!(
            ServerToClientHandshakePacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader),
            Err(CodecError::InvalidUtf8)
        );
    }

    #[test]
    fn client_to_server_handshake_has_no_payload() {
        let packet = ClientToServerHandshakePacket;
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        assert!(writer.is_empty());

        let mut reader = Reader::new(&[]);
        assert_eq!(
            ClientToServerHandshakePacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader)
                .unwrap(),
            packet
        );
        let mut reader = Reader::new(&[0]);
        assert_eq!(
            ClientToServerHandshakePacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader),
            Err(CodecError::TrailingBytes(1))
        );
    }

    #[test]
    fn disconnect_packet_encodes_reason_and_conditional_messages() {
        let packet = DisconnectPacket {
            reason: 46,
            hide_disconnect_reason: false,
            messages: Some(DisconnectMessages {
                message: "bad".to_owned(),
                filtered_message: String::new(),
            }),
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_60, &mut writer)
            .unwrap();
        assert_eq!(writer.as_slice(), &[0x5c, 0, 3, b'b', b'a', b'd', 0]);

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(
            DisconnectPacket::decode_payload(ProtocolVersion::V1_26_60, &mut reader).unwrap(),
            packet
        );

        let hidden = DisconnectPacket {
            reason: 0,
            hide_disconnect_reason: true,
            messages: None,
        };
        let mut writer = Writer::default();
        hidden
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        assert_eq!(writer.as_slice(), &[0, 1]);
    }

    #[test]
    fn disconnect_packet_rejects_inconsistent_conditional_fields() {
        let packet = DisconnectPacket {
            reason: 46,
            hide_disconnect_reason: false,
            messages: None,
        };
        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
        assert!(writer.is_empty());

        let packet = DisconnectPacket {
            reason: 46,
            hide_disconnect_reason: true,
            messages: Some(DisconnectMessages {
                message: "hidden".to_owned(),
                filtered_message: String::new(),
            }),
        };
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
    }
}
