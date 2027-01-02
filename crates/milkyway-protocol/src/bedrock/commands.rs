use super::binary::{CodecError, Result, Writer};
use super::version::ProtocolVersion;

pub const AVAILABLE_COMMANDS_PACKET_ID: u16 = 76;
pub const COMMAND_REQUEST_PACKET_ID: u16 = 77;
pub const UPDATE_BLOCK_PACKET_ID: u16 = 21;
pub const LEVEL_EVENT_PACKET_ID: u16 = 25;
pub const LEVEL_EVENT_BLOCK_DESTROYED: i32 = 2001;
pub const LEVEL_EVENT_START_CRACKING: i32 = 3600;
pub const LEVEL_EVENT_STOP_CRACKING: i32 = 3601;
const RAW_TEXT_PARAMETER: u32 = 0x0010_0000 | RAW_TEXT_TYPE;
const RAW_TEXT_TYPE: u32 = 70;
const NO_ALIASES: u32 = u32::MAX;
const BLOCK_UPDATE_FLAGS: u32 = 3;

pub fn encode_available_commands(version: ProtocolVersion, commands: &[(String, String)]) -> Result<Vec<u8>> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    let mut writer = Writer::default();
    for _ in 0..5 {
        writer.write_var_u32(0)?;
    }
    writer.write_var_u32(u32::try_from(commands.len()).map_err(|_| CodecError::LengthOverflow)?)?;
    for (name, description) in commands {
        writer.write_string(name)?;
        writer.write_string(description)?;
        writer.write_slice(&0u16.to_le_bytes())?;
        writer.write_string("any")?;
        writer.write_u32_le(NO_ALIASES)?;
        writer.write_var_u32(0)?;
        writer.write_var_u32(1)?;
        writer.write_bool(false)?;
        writer.write_var_u32(1)?;
        writer.write_string("args")?;
        writer.write_u32_le(RAW_TEXT_PARAMETER)?;
        writer.write_bool(true)?;
        writer.write_u8(0)?;
    }
    writer.write_var_u32(0)?;
    writer.write_var_u32(0)?;
    Ok(writer.into_inner())
}

pub fn encode_level_event(event: i32, position: [i32; 3], data: i32) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_i32(event)?;
    for value in position {
        writer.write_f32_le(value as f32)?;
    }
    writer.write_var_i32(data)?;
    Ok(writer.into_inner())
}

pub fn encode_update_block(position: [i32; 3], block_hash: u32) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    for value in position {
        writer.write_var_i32(value)?;
    }
    writer.write_var_u32(block_hash)?;
    writer.write_var_u32(BLOCK_UPDATE_FLAGS)?;
    writer.write_var_u32(0)?;
    Ok(writer.into_inner())
}
