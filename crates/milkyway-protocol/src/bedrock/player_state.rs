use super::binary::{Result, Writer};

const UPDATE_ATTRIBUTES_PACKET_ID: u16 = 29;
const SET_ACTOR_DATA_PACKET_ID: u16 = 39;
const UPDATE_ABILITIES_PACKET_ID: u16 = 187;
const MEMBER_PERMISSION: u8 = 1;
const BASE_ABILITY_LAYER: u16 = 1;
const ALL_ABILITIES: u32 = (1 << 20) - 1;
const MEMBER_ABILITIES: u32 = 0x3F;
const METADATA_INT64: u8 = 7;
const ACTOR_FLAGS: i64 = 1 << 35 | 1 << 48 | 1 << 49;

pub fn initial_player_state_packets(runtime_id: u64, unique_id: i64) -> Result<[(u16, Vec<u8>); 3]> {
    let mut abilities = Writer::default();
    abilities.write_slice(&unique_id.to_le_bytes())?;
    abilities.write_u8(MEMBER_PERMISSION)?;
    abilities.write_u8(0)?;
    abilities.write_var_u32(1)?;
    abilities.write_slice(&BASE_ABILITY_LAYER.to_le_bytes())?;
    abilities.write_u32_le(ALL_ABILITIES)?;
    abilities.write_u32_le(MEMBER_ABILITIES)?;
    for speed in [0.05, 1.0, 0.1] {
        abilities.write_f32_le(speed)?;
    }

    let attributes = [
        ("minecraft:health", 20.0, 20.0),
        ("minecraft:player.hunger", 20.0, 20.0),
        ("minecraft:movement", f32::MAX, 0.1),
    ];
    let mut update = Writer::default();
    update.write_var_u64(runtime_id)?;
    update.write_var_u32(attributes.len() as u32)?;
    for (name, max, value) in attributes {
        for number in [0.0, max, value, 0.0, max, value] {
            update.write_f32_le(number)?;
        }
        update.write_string(name)?;
        update.write_var_u32(0)?;
    }
    update.write_var_u64(0)?;

    let mut actor = Writer::default();
    actor.write_var_u64(runtime_id)?;
    actor.write_var_u32(1)?;
    actor.write_var_u32(0)?;
    actor.write_var_u32(u32::from(METADATA_INT64))?;
    actor.write_u8(METADATA_INT64)?;
    actor.write_var_i64(ACTOR_FLAGS)?;
    actor.write_var_u32(0)?;
    actor.write_var_u32(0)?;
    actor.write_var_u64(0)?;

    Ok([
        (UPDATE_ABILITIES_PACKET_ID, abilities.into_inner()),
        (UPDATE_ATTRIBUTES_PACKET_ID, update.into_inner()),
        (SET_ACTOR_DATA_PACKET_ID, actor.into_inner()),
    ])
}
