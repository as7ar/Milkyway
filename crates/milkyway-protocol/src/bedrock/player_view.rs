use super::binary::{Result, Writer};

pub const ADD_PLAYER_PACKET_ID: u16 = 12;
pub const REMOVE_ACTOR_PACKET_ID: u16 = 14;
pub const MOVE_ACTOR_ABSOLUTE_PACKET_ID: u16 = 18;
pub const PLAYER_LIST_PACKET_ID: u16 = 63;
const SKIN_SIZE: u32 = 64;
const SKIN_PIXEL: [u8; 4] = [0x8D, 0x6E, 0x63, 0xFF];
const SKIN_RESOURCE_PATCH: &str = r#"{"geometry":{"default":"geometry.humanoid.custom"}}"#;
const ACTOR_FLAGS: i64 = 1 << 35 | 1 << 48 | 1 << 49;
const EYE_HEIGHT: f32 = 1.62;

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerView {
    pub uuid: [u8; 16],
    pub runtime_id: u64,
    pub unique_id: i64,
    pub name: String,
    pub xuid: String,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub head_yaw: f32,
    pub on_ground: bool,
}

pub fn encode_player_list_add(player: &PlayerView) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u32(1)?;
    writer.write_var_u32(1)?;
    writer.write_u8(0)?;
    writer.write_mce_uuid(&player.uuid)?;
    writer.write_var_i64(player.unique_id)?;
    writer.write_string(&player.name)?;
    writer.write_string(&player.xuid)?;
    writer.write_string("")?;
    writer.write_string("")?;
    writer.write_slice(&0i32.to_le_bytes())?;

    let skin_id = format!("milkyway.{}", player.xuid);
    writer.write_string(&skin_id)?;
    writer.write_string(SKIN_RESOURCE_PATCH)?;
    writer.write_u32_le(SKIN_SIZE)?;
    writer.write_u32_le(SKIN_SIZE)?;
    writer.write_bytes(&SKIN_PIXEL.repeat((SKIN_SIZE * SKIN_SIZE) as usize))?;
    writer.write_var_u32(0)?;
    writer.write_u32_le(0)?;
    writer.write_u32_le(0)?;
    writer.write_string("")?;
    writer.write_string("")?;
    writer.write_string("0.0.0")?;
    writer.write_string("")?;
    writer.write_string("")?;
    writer.write_string(&skin_id)?;
    writer.write_u8(1)?;
    writer.write_slice(&[0xFF; 4])?;
    writer.write_var_u32(0)?;
    writer.write_var_u32(0)?;
    for flag in [false, false, false, true, true] {
        writer.write_bool(flag)?;
    }
    writer.write_string("false")?;
    writer.write_string("")?;

    for _ in 0..3 {
        writer.write_bool(false)?;
    }
    writer.write_slice(&[0xFF; 4])?;
    Ok(writer.into_inner())
}

pub fn encode_player_list_remove(uuid: &[u8; 16]) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u32(1)?;
    writer.write_var_u32(0)?;
    writer.write_u8(1)?;
    writer.write_mce_uuid(uuid)?;
    Ok(writer.into_inner())
}

pub fn encode_add_player(player: &PlayerView) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_mce_uuid(&player.uuid)?;
    writer.write_string(&player.name)?;
    writer.write_var_u64(player.runtime_id)?;
    writer.write_string("")?;
    for value in player.position.into_iter().chain([0.0; 3]) {
        writer.write_f32_le(value)?;
    }
    for value in [player.pitch, player.yaw, player.head_yaw] {
        writer.write_f32_le(value)?;
    }
    writer.write_slice(&[0, 0, 0, 0])?;
    writer.write_var_u32(0)?;
    writer.write_bool(false)?;
    writer.write_var_u32(0)?;
    writer.write_var_u32(0)?;
    writer.write_var_i32(0)?;
    writer.write_var_u32(1)?;
    writer.write_var_u32(0)?;
    writer.write_var_u32(7)?;
    writer.write_u8(7)?;
    writer.write_var_i64(ACTOR_FLAGS)?;
    writer.write_var_u32(0)?;
    writer.write_var_u32(0)?;
    writer.write_slice(&player.unique_id.to_le_bytes())?;
    writer.write_u8(1)?;
    writer.write_u8(0)?;
    writer.write_var_u32(0)?;
    writer.write_var_u32(0)?;
    writer.write_bool(false)?;
    writer.write_string("")?;
    writer.write_slice(&0i32.to_le_bytes())?;
    Ok(writer.into_inner())
}

pub fn encode_move_actor(player: &PlayerView) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u64(player.runtime_id)?;
    writer.write_u8(u8::from(player.on_ground))?;
    let [x, y, z] = player.position;
    for value in [x, y + EYE_HEIGHT, z] {
        writer.write_f32_le(value)?;
    }
    for angle in [player.pitch, player.yaw, player.head_yaw] {
        writer.write_u8((angle.rem_euclid(360.0) * (256.0 / 360.0)) as u8)?;
    }
    Ok(writer.into_inner())
}

pub fn encode_remove_actor(unique_id: i64) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_i64(unique_id)?;
    Ok(writer.into_inner())
}
