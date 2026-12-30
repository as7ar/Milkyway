use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::BedrockPacketCodec;
use super::version::ProtocolVersion;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CorrectPlayerMovePredictionPacket {
    pub position: [f32; 3],
    pub position_delta: [f32; 3],
    pub rotation: [f32; 2],
    pub on_ground: bool,
    pub tick: u64,
}

impl CorrectPlayerMovePredictionPacket {
    pub fn decode(version: ProtocolVersion, payload: &[u8]) -> Result<Self> {
        let mut reader = Reader::new(payload);
        let packet = Self::decode_payload(version, &mut reader)?;
        if !reader.is_empty() {
            return Err(CodecError::TrailingBytes(reader.remaining()));
        }
        Ok(packet)
    }

    fn validate(&self) -> Result<()> {
        if self.position.iter().any(|value| !value.is_finite())
            || self.position_delta.iter().any(|value| !value.is_finite())
            || self.rotation.iter().any(|value| !value.is_finite())
            || self.rotation[0].abs() > 90.0
        {
            return Err(CodecError::InvalidPacketFields(
                "CorrectPlayerMovePrediction contains invalid player transform values",
            ));
        }
        Ok(())
    }
}

impl BedrockPacketCodec for CorrectPlayerMovePredictionPacket {
    const ID: u32 = super::packet::CORRECT_PLAYER_MOVE_PREDICTION_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        self.validate()?;
        writer.write_u8(0)?;
        for value in self.position {
            writer.write_f32_le(value)?;
        }
        for value in self.position_delta {
            writer.write_f32_le(value)?;
        }
        for value in self.rotation {
            writer.write_f32_le(value)?;
        }
        writer.write_bool(false)?;
        writer.write_bool(self.on_ground)?;
        writer.write_var_u64(self.tick)?;
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        if ProtocolVersion::from_number(version.number()).is_none() {
            return Err(CodecError::UnsupportedProtocolVersion(version.number()));
        }
        let prediction_type = reader.read_u8()?;
        if prediction_type != 0 {
            return Err(CodecError::UnsupportedPacketFeature(
                "vehicle movement correction",
            ));
        }
        let position = [
            reader.read_f32_le()?,
            reader.read_f32_le()?,
            reader.read_f32_le()?,
        ];
        let position_delta = [
            reader.read_f32_le()?,
            reader.read_f32_le()?,
            reader.read_f32_le()?,
        ];
        let rotation = [reader.read_f32_le()?, reader.read_f32_le()?];
        if reader.read_bool()? {
            return Err(CodecError::UnsupportedPacketFeature(
                "vehicle angular velocity",
            ));
        }
        let packet = Self {
            position,
            position_delta,
            rotation,
            on_ground: reader.read_bool()?,
            tick: reader.read_var_u64()?,
        };
        packet.validate()?;
        Ok(packet)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet() -> CorrectPlayerMovePredictionPacket {
        CorrectPlayerMovePredictionPacket {
            position: [12.5, 64.0, -4.25],
            position_delta: [0.0, 0.0, 0.1],
            rotation: [10.0, 90.0],
            on_ground: true,
            tick: 987654,
        }
    }

    #[test]
    fn round_trips_player_corrections_for_supported_protocols() {
        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let original = packet();
            let mut writer = Writer::default();
            original.encode_payload(version, &mut writer).unwrap();
            let decoded = CorrectPlayerMovePredictionPacket::decode(version, writer.as_slice()).unwrap();
            assert_eq!(decoded, original);
        }
    }

    #[test]
    fn rejects_vehicle_corrections_and_invalid_values() {
        let mut writer = Writer::default();
        writer.write_u8(1).unwrap();
        assert!(matches!(
            CorrectPlayerMovePredictionPacket::decode(ProtocolVersion::V1_26_70, writer.as_slice()),
            Err(CodecError::UnsupportedPacketFeature(_))
        ));

        let mut invalid = packet();
        invalid.position[1] = f32::NAN;
        let mut writer = Writer::default();
        assert!(matches!(
            invalid.encode_payload(ProtocolVersion::V1_26_70, &mut writer),
            Err(CodecError::InvalidPacketFields(_))
        ));
    }

    #[test]
    fn rejects_trailing_bytes() {
        let mut writer = Writer::default();
        packet().encode_payload(ProtocolVersion::V1_26_70, &mut writer).unwrap();
        let mut payload = writer.into_inner();
        payload.push(0);
        assert!(matches!(
            CorrectPlayerMovePredictionPacket::decode(ProtocolVersion::V1_26_70, &payload),
            Err(CodecError::TrailingBytes(1))
        ));
    }
}
