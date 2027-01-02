use super::binary::{CodecError, Reader, Result, Writer};
use super::inventory::{read_item_stack_request, read_item_use, ItemStackRequest, ItemUse};
use super::packet::BedrockPacketCodec;
use super::version::ProtocolVersion;

pub const MAX_PLAYER_AUTH_INPUT_FLAGS: usize = 66;
pub const MAX_PLAYER_BLOCK_ACTIONS: usize = 100;
pub const PLAYER_ACTION_START_BREAK: i32 = 0;
pub const PLAYER_ACTION_ABORT_BREAK: i32 = 1;
pub const PLAYER_ACTION_STOP_BREAK: i32 = 2;
pub const PLAYER_ACTION_PREDICT_DESTROY_BLOCK: i32 = 26;
pub const PLAYER_ACTION_CONTINUE_DESTROY_BLOCK: i32 = 27;
const ITEM_USE_FLAG: i32 = 34;
const BLOCK_ACTIONS_FLAG: i32 = 35;
const ITEM_STACK_REQUEST_FLAG: i32 = 36;
const VEHICLE_FLAG: i32 = 45;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlayerBlockAction {
    pub action: i32,
    pub position: [i32; 3],
    pub face: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAuthVec2 {
    pub x: f32,
    pub y: f32,
}

impl PlayerAuthVec2 {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    fn validate(self) -> Result<()> {
        if !self.x.is_finite() || !self.y.is_finite() {
            return Err(CodecError::InvalidPacketFields("PlayerAuthInput contains a non-finite Vec2"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerAuthVec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl PlayerAuthVec3 {
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn validate(self) -> Result<()> {
        if !self.x.is_finite() || !self.y.is_finite() || !self.z.is_finite() {
            return Err(CodecError::InvalidPacketFields("PlayerAuthInput contains a non-finite Vec3"));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayerAuthInputPacket {
    pub rotation: PlayerAuthVec2,
    pub position: PlayerAuthVec3,
    pub move_vector: PlayerAuthVec2,
    pub head_rotation: f32,
    pub input_flags: Vec<i32>,
    pub input_mode: u32,
    pub play_mode: u32,
    pub interaction_model: i32,
    pub interact_rotation: PlayerAuthVec2,
    pub client_tick: u64,
    pub position_delta: PlayerAuthVec3,
    pub item_use: Option<ItemUse>,
    pub item_stack_request: Option<ItemStackRequest>,
    pub block_actions: Vec<PlayerBlockAction>,
    pub analog_move_vector: PlayerAuthVec2,
    pub camera_orientation: PlayerAuthVec3,
    pub raw_move_vector: PlayerAuthVec2,
}

impl PlayerAuthInputPacket {
    pub fn decode(version: ProtocolVersion, payload: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(payload);
        let packet = Self::decode_payload(version, &mut reader)?;
        if !reader.is_empty() {
            return Err(CodecError::TrailingBytes(reader.remaining()));
        }
        Ok(packet)
    }

    pub fn has_input_flag(&self, flag: i32) -> bool {
        self.input_flags.contains(&flag)
    }

    fn validate_version(version: ProtocolVersion) -> Result<()> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        Ok(())
    }

    fn validate_flags(flags: &[i32]) -> Result<()> {
        if flags.len() > MAX_PLAYER_AUTH_INPUT_FLAGS {
            return Err(CodecError::LengthLimitExceeded {
                length: flags.len(),
                limit: MAX_PLAYER_AUTH_INPUT_FLAGS,
            });
        }

        let mut seen = std::collections::HashSet::with_capacity(flags.len());
        for flag in flags {
            if !matches!(*flag, 0..=65) {
                return Err(CodecError::UnsupportedEnumValue {
                    type_name: "PlayerAuthInputData",
                    value: u64::try_from(*flag).unwrap_or(u64::MAX),
                });
            }
            if !seen.insert(*flag) {
                return Err(CodecError::InvalidPacketFields("PlayerAuthInput contains duplicate input flags"));
            }
        }
        Ok(())
    }

    fn reject_unsupported_optional_fields(&self) -> Result<()> {
        if self.has_input_flag(ITEM_USE_FLAG) {
            return Err(CodecError::UnsupportedPacketFeature("item use transaction in PlayerAuthInput"));
        }
        if self.has_input_flag(BLOCK_ACTIONS_FLAG) == self.block_actions.is_empty() {
            return Err(CodecError::InvalidPacketFields(
                "PlayerAuthInput block actions do not match input flags",
            ));
        }
        if self.has_input_flag(ITEM_STACK_REQUEST_FLAG) {
            return Err(CodecError::UnsupportedPacketFeature("item stack request in PlayerAuthInput"));
        }
        if self.has_input_flag(VEHICLE_FLAG) {
            return Err(CodecError::UnsupportedPacketFeature("client-predicted vehicle in PlayerAuthInput"));
        }
        Ok(())
    }

    fn read_presence(&self, reader: &mut Reader<'_>, flag: i32) -> Result<bool> {
        let present = reader.read_bool()?;
        if present != self.has_input_flag(flag) {
            return Err(CodecError::InvalidPacketFields(
                "PlayerAuthInput optional field presence does not match input flags",
            ));
        }
        Ok(present)
    }

    fn read_optional_fields(&mut self, reader: &mut Reader<'_>) -> Result<()> {
        if self.read_presence(reader, ITEM_USE_FLAG)? {
            self.item_use = Some(read_item_use(reader)?);
        }
        if self.read_presence(reader, ITEM_STACK_REQUEST_FLAG)? {
            let request = read_item_stack_request(reader)?;
            if !request.is_supported() && reader.is_empty() {
                return Err(CodecError::UnsupportedPacketFeature("item stack request in PlayerAuthInput"));
            }
            self.item_stack_request = Some(request);
        }
        if self.read_presence(reader, BLOCK_ACTIONS_FLAG)? {
            self.block_actions = read_block_actions(reader)?;
        }
        for _ in 0..2 {
            if self.read_presence(reader, VEHICLE_FLAG)? {
                return Err(CodecError::UnsupportedPacketFeature("client-predicted vehicle in PlayerAuthInput"));
            }
        }
        Ok(())
    }

    fn validate_values(&self, version: ProtocolVersion) -> Result<()> {
        self.rotation.validate()?;
        self.position.validate()?;
        self.move_vector.validate()?;
        self.interact_rotation.validate()?;
        self.position_delta.validate()?;
        self.analog_move_vector.validate()?;
        self.camera_orientation.validate()?;
        self.raw_move_vector.validate()?;
        if !self.head_rotation.is_finite() {
            return Err(CodecError::InvalidPacketFields("PlayerAuthInput head rotation is non-finite"));
        }
        let valid_input_mode = match version {
            ProtocolVersion::V1_26_60 => matches!(self.input_mode, 0 | 1 | 2 | 3 | 4),
            ProtocolVersion::V1_26_70 => matches!(self.input_mode, 0 | 1 | 2 | 3 | 5),
            _ => false,
        };
        if !valid_input_mode
            || !matches!(self.play_mode, 0 | 1 | 2 | 7)
            || !matches!(self.interaction_model, 0..=2)
        {
            return Err(CodecError::InvalidPacketFields("PlayerAuthInput contains an unsupported input mode"));
        }
        Ok(())
    }
}

impl BedrockPacketCodec for PlayerAuthInputPacket {
    const ID: u32 = super::packet::PLAYER_AUTH_INPUT_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        Self::validate_version(version)?;
        Self::validate_flags(&self.input_flags)?;
        self.reject_unsupported_optional_fields()?;
        self.validate_values(version)?;

        write_vec2(writer, self.rotation)?;
        write_vec3(writer, self.position)?;
        write_vec2(writer, self.move_vector)?;
        writer.write_f32_le(self.head_rotation)?;
        writer.write_var_u32(u32::try_from(self.input_flags.len()).map_err(|_| CodecError::LengthOverflow)?)?;
        for flag in &self.input_flags {
            writer.write_var_i32(*flag)?;
        }
        writer.write_var_u32(self.input_mode)?;
        writer.write_var_u32(self.play_mode)?;
        writer.write_var_i32(self.interaction_model)?;
        write_vec2(writer, self.interact_rotation)?;
        writer.write_var_u64(self.client_tick)?;
        write_vec3(writer, self.position_delta)?;
        writer.write_bool(false)?;
        writer.write_bool(false)?;
        writer.write_bool(!self.block_actions.is_empty())?;
        if !self.block_actions.is_empty() {
            write_block_actions(writer, &self.block_actions)?;
        }
        writer.write_bool(false)?;
        writer.write_bool(false)?;
        write_vec2(writer, self.analog_move_vector)?;
        write_vec3(writer, self.camera_orientation)?;
        write_vec2(writer, self.raw_move_vector)?;
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        Self::validate_version(version)?;
        let rotation = read_vec2(reader)?;
        let position = read_vec3(reader)?;
        let move_vector = read_vec2(reader)?;
        let head_rotation = reader.read_f32_le()?;
        let flag_count = usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
        if flag_count > MAX_PLAYER_AUTH_INPUT_FLAGS {
            return Err(CodecError::LengthLimitExceeded {
                length: flag_count,
                limit: MAX_PLAYER_AUTH_INPUT_FLAGS,
            });
        }
        let mut input_flags = Vec::with_capacity(flag_count);
        for _ in 0..flag_count {
            input_flags.push(reader.read_var_i32()?);
        }
        Self::validate_flags(&input_flags)?;

        let input_mode = reader.read_var_u32()?;
        let play_mode = reader.read_var_u32()?;
        let interaction_model = reader.read_var_i32()?;
        let interact_rotation = read_vec2(reader)?;
        let client_tick = reader.read_var_u64()?;
        let position_delta = read_vec3(reader)?;

        let mut packet = Self {
            rotation,
            position,
            move_vector,
            head_rotation,
            input_flags,
            input_mode,
            play_mode,
            interaction_model,
            interact_rotation,
            client_tick,
            position_delta,
            item_use: None,
            item_stack_request: None,
            block_actions: Vec::new(),
            analog_move_vector: PlayerAuthVec2::new(0.0, 0.0),
            camera_orientation: PlayerAuthVec3::new(0.0, 0.0, 0.0),
            raw_move_vector: PlayerAuthVec2::new(0.0, 0.0),
        };
        packet.read_optional_fields(reader)?;

        let packet = Self {
            analog_move_vector: read_vec2(reader)?,
            camera_orientation: read_vec3(reader)?,
            raw_move_vector: read_vec2(reader)?,
            ..packet
        };
        packet.validate_values(version)?;
        Ok(packet)
    }
}

fn read_block_actions(reader: &mut Reader<'_>) -> Result<Vec<PlayerBlockAction>> {
    let count = usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
    if count > MAX_PLAYER_BLOCK_ACTIONS {
        return Err(CodecError::LengthLimitExceeded {
            length: count,
            limit: MAX_PLAYER_BLOCK_ACTIONS,
        });
    }
    let mut actions = Vec::with_capacity(count);
    for _ in 0..count {
        actions.push(PlayerBlockAction {
            action: reader.read_var_i32()?,
            position: [reader.read_var_i32()?, reader.read_var_i32()?, reader.read_var_i32()?],
            face: reader.read_var_i32()?,
        });
    }
    Ok(actions)
}

fn write_block_actions(writer: &mut Writer, actions: &[PlayerBlockAction]) -> Result<()> {
    if actions.len() > MAX_PLAYER_BLOCK_ACTIONS {
        return Err(CodecError::LengthLimitExceeded {
            length: actions.len(),
            limit: MAX_PLAYER_BLOCK_ACTIONS,
        });
    }
    writer.write_var_u32(actions.len() as u32)?;
    for action in actions {
        writer.write_var_i32(action.action)?;
        for value in action.position {
            writer.write_var_i32(value)?;
        }
        writer.write_var_i32(action.face)?;
    }
    Ok(())
}

fn read_vec2(reader: &mut Reader<'_>) -> Result<PlayerAuthVec2> {
    Ok(PlayerAuthVec2::new(reader.read_f32_le()?, reader.read_f32_le()?))
}

fn read_vec3(reader: &mut Reader<'_>) -> Result<PlayerAuthVec3> {
    Ok(PlayerAuthVec3::new(
        reader.read_f32_le()?,
        reader.read_f32_le()?,
        reader.read_f32_le()?,
    ))
}

fn write_vec2(writer: &mut Writer, value: PlayerAuthVec2) -> Result<()> {
    writer.write_f32_le(value.x)?;
    writer.write_f32_le(value.y)
}

fn write_vec3(writer: &mut Writer, value: PlayerAuthVec3) -> Result<()> {
    writer.write_f32_le(value.x)?;
    writer.write_f32_le(value.y)?;
    writer.write_f32_le(value.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> PlayerAuthInputPacket {
        PlayerAuthInputPacket {
            rotation: PlayerAuthVec2::new(12.0, 90.0),
            position: PlayerAuthVec3::new(10.5, 64.0, -3.25),
            move_vector: PlayerAuthVec2::new(0.0, 1.0),
            head_rotation: 90.0,
            input_flags: vec![10, 20],
            input_mode: 1,
            play_mode: 0,
            interaction_model: 1,
            interact_rotation: PlayerAuthVec2::new(12.0, 90.0),
            client_tick: 123456,
            position_delta: PlayerAuthVec3::new(0.0, 0.0, 0.1),
            item_use: None,
            item_stack_request: None,
            block_actions: Vec::new(),
            analog_move_vector: PlayerAuthVec2::new(0.0, 1.0),
            camera_orientation: PlayerAuthVec3::new(0.0, 0.0, 1.0),
            raw_move_vector: PlayerAuthVec2::new(0.0, 1.0),
        }
    }

    #[test]
    fn round_trips_supported_movement_fields_for_both_protocol_versions() {
        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let original = packet();
            let mut writer = Writer::default();
            original.encode_payload(version, &mut writer).unwrap();
            let decoded = PlayerAuthInputPacket::decode(version, writer.as_slice()).unwrap();
            assert_eq!(decoded, original);
            assert!(decoded.has_input_flag(10));
            assert_eq!(decoded.client_tick, 123456);
        }
    }

    #[test]
    fn rejects_encoding_optional_item_and_vehicle_payloads() {
        for flag in [34, 36, 45] {
            let mut value = packet();
            value.input_flags.push(flag);
            let mut writer = Writer::default();
            assert!(matches!(
                value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
                Err(CodecError::UnsupportedPacketFeature(_))
            ));
        }
    }

    fn breaking_packet() -> PlayerAuthInputPacket {
        let mut value = packet();
        value.input_flags.push(BLOCK_ACTIONS_FLAG);
        value.block_actions = vec![
            PlayerBlockAction { action: PLAYER_ACTION_PREDICT_DESTROY_BLOCK, position: [-1, 63, 200], face: 1 },
            PlayerBlockAction { action: PLAYER_ACTION_CONTINUE_DESTROY_BLOCK, position: [-1, 62, 200], face: 1 },
        ];
        value
    }

    #[test]
    fn round_trips_block_actions_for_both_protocol_versions() {
        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let original = breaking_packet();
            let mut writer = Writer::default();
            original.encode_payload(version, &mut writer).unwrap();
            assert_eq!(PlayerAuthInputPacket::decode(version, writer.as_slice()).unwrap(), original);
        }
    }

    #[test]
    fn rejects_mismatched_truncated_and_excessive_block_actions() {
        let mut value = packet();
        value.input_flags.push(BLOCK_ACTIONS_FLAG);
        let mut writer = Writer::default();
        assert!(matches!(
            value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));

        assert!(matches!(
            packet().read_optional_fields(&mut Reader::new(&[0, 0, 1, 0])),
            Err(CodecError::InvalidPacketFields(_))
        ));
        let mut value = breaking_packet();
        assert!(matches!(
            value.read_optional_fields(&mut Reader::new(&[0, 0, 0])),
            Err(CodecError::InvalidPacketFields(_))
        ));
        assert!(matches!(
            value.read_optional_fields(&mut Reader::new(&[0, 0, 1, 101])),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
        assert!(value.read_optional_fields(&mut Reader::new(&[0, 0, 1, 1, 0])).is_err());

        let mut value = packet();
        value.input_flags.push(ITEM_USE_FLAG);
        assert!(matches!(
            value.read_optional_fields(&mut Reader::new(&[0])),
            Err(CodecError::InvalidPacketFields(_))
        ));
    }

    #[test]
    fn reads_item_use_and_mining_requests_before_block_actions() {
        let mut value = packet();
        value.input_flags.extend([ITEM_USE_FLAG, ITEM_STACK_REQUEST_FLAG, BLOCK_ACTIONS_FLAG]);
        let mut payload = vec![1, 0, 0, 0];
        payload.extend([0, 1, 1, 126, 4, 1, 4, 0]);
        payload.extend([0; 8 + 24 + 3]);
        payload.extend([1, 1, 1, 9, 11, 4, 0, 7, 0, 0, 0, 0, 0, 0, 0, 0]);
        payload.extend([1, 1, 0, 1, 126, 4, 2, 0, 0]);
        let mut reader = Reader::new(&payload);
        value.read_optional_fields(&mut reader).unwrap();
        assert!(reader.is_empty());
        assert_eq!(value.item_use.unwrap().position, [-1, 63, 2]);
        assert_eq!(
            value.item_stack_request.unwrap().actions,
            vec![crate::bedrock::StackAction::MineBlock { hotbar_slot: 2, stack_id: 7 }]
        );
        assert_eq!(value.block_actions[0].position, [-1, 63, 2]);
    }

    #[test]
    fn rejects_unknown_duplicate_and_excessive_input_flags() {
        let mut value = packet();
        value.input_flags = vec![10, 10];
        let mut writer = Writer::default();
        assert!(matches!(
            value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
        value.input_flags = vec![66];
        assert!(matches!(
            value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::UnsupportedEnumValue { .. })
        ));
        value.input_flags = vec![10; MAX_PLAYER_AUTH_INPUT_FLAGS + 1];
        assert!(matches!(
            value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
    }

    #[test]
    fn validates_input_enums_against_the_selected_protocol_version() {
        let mut value = packet();
        value.input_mode = 4;
        let mut writer = Writer::default();
        value.encode_payload(ProtocolVersion::V1_26_60, &mut writer).unwrap();
        assert!(value.encode_payload(ProtocolVersion::V1_26_70, &mut writer).is_err());

        value.input_mode = 5;
        assert!(value.encode_payload(ProtocolVersion::V1_26_60, &mut writer).is_err());
        value.encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();

        value.input_mode = 1;
        value.play_mode = 9;
        assert!(value.encode_payload(ProtocolVersion::V1_26_70, &mut writer).is_err());
        value.play_mode = 0;
        value.interaction_model = 3;
        assert!(value.encode_payload(ProtocolVersion::V1_26_70, &mut writer).is_err());
    }

    #[test]
    fn rejects_trailing_bytes_non_finite_values_and_unsupported_versions() {
        let mut writer = Writer::default();
        packet().encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();
        let mut bytes = writer.into_inner();
        bytes.push(0);
        assert!(matches!(
            PlayerAuthInputPacket::decode(ProtocolVersion::V1_26_70, &bytes),
            Err(CodecError::TrailingBytes(1))
        ));

        let mut invalid = packet();
        invalid.position.x = f32::NAN;
        let mut writer = Writer::default();
        assert!(matches!(
            invalid.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
        assert!(matches!(
            PlayerAuthInputPacket::decode(ProtocolVersion(2272), &[]),
            Err(CodecError::UnsupportedProtocolVersion(2272))
        ));
    }
}

#[cfg(test)]
mod reference_tests {
    use super::*;

    #[test]
    fn decodes_input_encoded_by_the_reference_implementation() {
        let hex = "0000803f0000004000004040000080400000a04000000000000000000000000003046c6e010002000000000000000007000000000000000000000000000000000000000000000000000000000000000000000000000000000000000000";
        let payload: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        let packet = PlayerAuthInputPacket::decode(ProtocolVersion::V1_26_70, &payload).unwrap();
        assert_eq!(packet.input_flags, vec![2, 54, 55]);
        assert_eq!(packet.position, PlayerAuthVec3::new(3.0, 4.0, 5.0));
        assert_eq!(packet.client_tick, 7);
    }

    #[test]
    fn decodes_block_actions_laid_out_like_the_reference_implementation() {
        let hex = "0000803f0000004000004040000080400000a04000000000000000000000000004046c6e4601000200000000000000000700000000000000000000000000000101347e7e9003020000";
        let mut payload: Vec<u8> = (0..hex.len())
            .step_by(2)
            .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
            .collect();
        payload.extend([0; 28]);
        let packet = PlayerAuthInputPacket::decode(ProtocolVersion::V1_26_70, &payload).unwrap();
        assert_eq!(packet.input_flags, vec![2, 54, 55, 35]);
        assert_eq!(packet.block_actions, vec![PlayerBlockAction {
            action: PLAYER_ACTION_PREDICT_DESTROY_BLOCK,
            position: [63, 63, 200],
            face: 1,
        }]);
    }
}
