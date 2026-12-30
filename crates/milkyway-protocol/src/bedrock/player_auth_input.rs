use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::BedrockPacketCodec;
use super::version::ProtocolVersion;

pub const MAX_PLAYER_AUTH_INPUT_FLAGS: usize = 66;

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
        if self.has_input_flag(34) {
            return Err(CodecError::UnsupportedPacketFeature("item use transaction in PlayerAuthInput"));
        }
        if self.has_input_flag(35) {
            return Err(CodecError::UnsupportedPacketFeature("player block actions in PlayerAuthInput"));
        }
        if self.has_input_flag(36) {
            return Err(CodecError::UnsupportedPacketFeature("item stack request in PlayerAuthInput"));
        }
        if self.has_input_flag(45) {
            return Err(CodecError::UnsupportedPacketFeature("client-predicted vehicle in PlayerAuthInput"));
        }
        Ok(())
    }

    fn validate_optional_presence(
        &self,
        item_use_transaction: bool,
        item_stack_request: bool,
        block_actions: bool,
        vehicle_rotation: bool,
        predicted_vehicle: bool,
    ) -> Result<()> {
        let expected_item_use = self.has_input_flag(34);
        let expected_block_actions = self.has_input_flag(35);
        let expected_item_stack_request = self.has_input_flag(36);
        let expected_vehicle = self.has_input_flag(45);

        if item_use_transaction != expected_item_use
            || item_stack_request != expected_item_stack_request
            || block_actions != expected_block_actions
            || vehicle_rotation != expected_vehicle
            || predicted_vehicle != expected_vehicle
        {
            return Err(CodecError::InvalidPacketFields(
                "PlayerAuthInput optional field presence does not match input flags",
            ));
        }

        if item_use_transaction {
            return Err(CodecError::UnsupportedPacketFeature("item use transaction in PlayerAuthInput"));
        }
        if item_stack_request {
            return Err(CodecError::UnsupportedPacketFeature("item stack request in PlayerAuthInput"));
        }
        if block_actions {
            return Err(CodecError::UnsupportedPacketFeature("player block actions in PlayerAuthInput"));
        }
        if vehicle_rotation || predicted_vehicle {
            return Err(CodecError::UnsupportedPacketFeature("client-predicted vehicle in PlayerAuthInput"));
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
        writer.write_bool(false)?;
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
        let item_use_transaction = reader.read_bool()?;
        let item_stack_request = reader.read_bool()?;
        let block_actions = reader.read_bool()?;
        let vehicle_rotation = reader.read_bool()?;
        let predicted_vehicle = reader.read_bool()?;

        let packet = Self {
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
            analog_move_vector: PlayerAuthVec2::new(0.0, 0.0),
            camera_orientation: PlayerAuthVec3::new(0.0, 0.0, 0.0),
            raw_move_vector: PlayerAuthVec2::new(0.0, 0.0),
        };
        packet.validate_optional_presence(
            item_use_transaction,
            item_stack_request,
            block_actions,
            vehicle_rotation,
            predicted_vehicle,
        )?;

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
    fn rejects_optional_item_block_and_vehicle_payloads_until_their_codecs_exist() {
        for flag in [34, 35, 36, 45] {
            let mut value = packet();
            value.input_flags.push(flag);
            let mut writer = Writer::default();
            assert!(matches!(
                value.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
                Err(CodecError::UnsupportedPacketFeature(_))
            ));
        }
    }

    #[test]
    fn validates_optional_presence_markers_against_input_flags() {
        let value = packet();
        assert!(value
            .validate_optional_presence(false, false, false, false, false)
            .is_ok());
        assert!(matches!(
            value.validate_optional_presence(true, false, false, false, false),
            Err(CodecError::InvalidPacketFields(_))
        ));

        let mut value = packet();
        value.input_flags.push(34);
        assert!(matches!(
            value.validate_optional_presence(true, false, false, false, false),
            Err(CodecError::UnsupportedPacketFeature(_))
        ));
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
}
