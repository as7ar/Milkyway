use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::BedrockPacketCodec;
use super::version::ProtocolVersion;

pub const TEXT_TYPE_RAW: u8 = 0;
pub const TEXT_TYPE_CHAT: u8 = 1;
const CATEGORY_MESSAGE_ONLY: u8 = 0;
const CATEGORY_AUTHORED: u8 = 1;

/// Chat and system message packet; translated text variants are not supported.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextPacket {
    pub text_type: u8,
    pub source_name: String,
    pub message: String,
    pub xuid: String,
}

impl TextPacket {
    /// Builds an unattributed server message.
    pub fn raw(message: impl Into<String>) -> Self {
        Self {
            text_type: TEXT_TYPE_RAW,
            source_name: String::new(),
            message: message.into(),
            xuid: String::new(),
        }
    }
}

impl BedrockPacketCodec for TextPacket {
    const ID: u32 = 9;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        let category = match self.text_type {
            TEXT_TYPE_RAW => CATEGORY_MESSAGE_ONLY,
            TEXT_TYPE_CHAT => CATEGORY_AUTHORED,
            _ => return Err(CodecError::UnsupportedPacketFeature("text type")),
        };
        writer.write_bool(false)?;
        writer.write_u8(category)?;
        writer.write_u8(self.text_type)?;
        if self.text_type == TEXT_TYPE_CHAT {
            writer.write_string(&self.source_name)?;
        }
        writer.write_string(&self.message)?;
        writer.write_string(&self.xuid)?;
        writer.write_string("")?;
        writer.write_bool(false)
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        let _needs_translation = reader.read_bool()?;
        let _category = reader.read_u8()?;
        let text_type = reader.read_u8()?;
        let source_name = match text_type {
            TEXT_TYPE_RAW => String::new(),
            TEXT_TYPE_CHAT => reader.read_string()?,
            _ => return Err(CodecError::UnsupportedPacketFeature("text type")),
        };
        let message = reader.read_string()?;
        let xuid = reader.read_string()?;
        let _platform_chat_id = reader.read_string()?;
        if reader.read_bool()? {
            reader.read_string()?;
        }
        Ok(Self {
            text_type,
            source_name,
            message,
            xuid,
        })
    }
}
