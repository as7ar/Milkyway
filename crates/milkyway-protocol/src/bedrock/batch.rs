use std::fmt;

pub const MAX_BATCH_SIZE: usize = 8 * 1024 * 1024;
pub const MAX_BATCH_PACKETS: usize = 16_384;
const MAX_PACKET_ID: u16 = 0x03ff;
const MAX_SUB_CLIENT_ID: u8 = 0x03;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BedrockPacket {
    pub id: u16,
    pub sender_sub_client: u8,
    pub target_sub_client: u8,
    pub payload: Vec<u8>,
}

impl BedrockPacket {
    pub fn new(id: u16, payload: impl Into<Vec<u8>>) -> Result<Self, BatchError> {
        Self::with_sub_clients(id, 0, 0, payload)
    }

    pub fn with_sub_clients(
        id: u16,
        sender_sub_client: u8,
        target_sub_client: u8,
        payload: impl Into<Vec<u8>>,
    ) -> Result<Self, BatchError> {
        if id > MAX_PACKET_ID {
            return Err(BatchError::InvalidPacketId(id));
        }

        if sender_sub_client > MAX_SUB_CLIENT_ID {
            return Err(BatchError::InvalidSubClientId(sender_sub_client));
        }

        if target_sub_client > MAX_SUB_CLIENT_ID {
            return Err(BatchError::InvalidSubClientId(target_sub_client));
        }

        Ok(Self {
            id,
            sender_sub_client,
            target_sub_client,
            payload: payload.into(),
        })
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BedrockBatch {
    packets: Vec<BedrockPacket>,
}

impl BedrockBatch {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_packets(packets: Vec<BedrockPacket>) -> Self {
        Self { packets }
    }

    pub fn packets(&self) -> &[BedrockPacket] {
        &self.packets
    }

    pub fn push(&mut self, packet: BedrockPacket) {
        self.packets.push(packet);
    }

    pub fn encode(&self) -> Result<Vec<u8>, BatchError> {
        if self.packets.len() > MAX_BATCH_PACKETS {
            return Err(BatchError::TooManyPackets(self.packets.len()));
        }

        let mut output = Vec::new();

        for packet in &self.packets {
            if packet.id > MAX_PACKET_ID {
                return Err(BatchError::InvalidPacketId(packet.id));
            }

            if packet.sender_sub_client > MAX_SUB_CLIENT_ID {
                return Err(BatchError::InvalidSubClientId(packet.sender_sub_client));
            }

            if packet.target_sub_client > MAX_SUB_CLIENT_ID {
                return Err(BatchError::InvalidSubClientId(packet.target_sub_client));
            }

            let header = u32::from(packet.id)
                | (u32::from(packet.sender_sub_client) << 10)
                | (u32::from(packet.target_sub_client) << 12);
            let header_size = var_u32_size(header);
            let packet_size = header_size + packet.payload.len();

            if packet_size > MAX_BATCH_SIZE {
                return Err(BatchError::PacketTooLarge(packet_size));
            }

            write_var_u32(packet_size as u32, &mut output);
            write_var_u32(header, &mut output);
            output.extend_from_slice(&packet.payload);

            if output.len() > MAX_BATCH_SIZE {
                return Err(BatchError::BatchTooLarge(output.len()));
            }
        }

        Ok(output)
    }

    pub fn decode(input: &[u8]) -> Result<Self, BatchError> {
        if input.len() > MAX_BATCH_SIZE {
            return Err(BatchError::BatchTooLarge(input.len()));
        }

        let mut cursor = 0;
        let mut packets = Vec::new();

        while cursor < input.len() {
            let packet_size = read_var_u32(input, &mut cursor)? as usize;

            if packet_size == 0 {
                return Err(BatchError::EmptyPacket);
            }

            if packet_size > MAX_BATCH_SIZE {
                return Err(BatchError::PacketTooLarge(packet_size));
            }

            let packet_end = cursor
                .checked_add(packet_size)
                .filter(|end| *end <= input.len())
                .ok_or(BatchError::TruncatedPacket)?;

            let header = read_var_u32(&input[..packet_end], &mut cursor)?;

            if header > 0x3fff {
                return Err(BatchError::InvalidPacketHeader(header));
            }

            if packets.len() >= MAX_BATCH_PACKETS {
                return Err(BatchError::TooManyPackets(packets.len() + 1));
            }

            let packet = BedrockPacket {
                id: (header & 0x03ff) as u16,
                sender_sub_client: ((header >> 10) & 0x03) as u8,
                target_sub_client: ((header >> 12) & 0x03) as u8,
                payload: input[cursor..packet_end].to_vec(),
            };

            packets.push(packet);
            cursor = packet_end;
        }

        Ok(Self { packets })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchError {
    TruncatedVarUInt,
    VarUIntOverflow,
    EmptyPacket,
    TruncatedPacket,
    InvalidPacketHeader(u32),
    InvalidPacketId(u16),
    InvalidSubClientId(u8),
    PacketTooLarge(usize),
    BatchTooLarge(usize),
    TooManyPackets(usize),
}

impl fmt::Display for BatchError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TruncatedVarUInt => formatter.write_str("truncated VarUInt"),
            Self::VarUIntOverflow => formatter.write_str("VarUInt exceeds 32 bits"),
            Self::EmptyPacket => formatter.write_str("Bedrock packet length is zero"),
            Self::TruncatedPacket => {
                formatter.write_str("Bedrock packet exceeds remaining batch data")
            }
            Self::InvalidPacketHeader(header) => {
                write!(formatter, "invalid Bedrock packet header: {header:#x}")
            }
            Self::InvalidPacketId(id) => {
                write!(formatter, "Bedrock packet ID exceeds 10 bits: {id}")
            }
            Self::InvalidSubClientId(id) => {
                write!(formatter, "invalid Bedrock sub-client ID: {id}")
            }
            Self::PacketTooLarge(size) => {
                write!(formatter, "Bedrock packet exceeds size limit: {size}")
            }
            Self::BatchTooLarge(size) => {
                write!(formatter, "Bedrock batch exceeds size limit: {size}")
            }
            Self::TooManyPackets(count) => write!(
                formatter,
                "Bedrock batch contains too many packets: {count}"
            ),
        }
    }
}

impl std::error::Error for BatchError {}

fn write_var_u32(mut value: u32, output: &mut Vec<u8>) {
    while value >= 0x80 {
        output.push((value as u8) | 0x80);
        value >>= 7;
    }

    output.push(value as u8);
}

fn read_var_u32(input: &[u8], cursor: &mut usize) -> Result<u32, BatchError> {
    let mut value = 0u32;

    for index in 0..5 {
        let byte = *input.get(*cursor).ok_or(BatchError::TruncatedVarUInt)?;
        *cursor += 1;

        if index == 4 && byte > 0x0f {
            return Err(BatchError::VarUIntOverflow);
        }

        value |= u32::from(byte & 0x7f) << (index * 7);

        if byte & 0x80 == 0 {
            return Ok(value);
        }
    }

    Err(BatchError::VarUIntOverflow)
}

fn var_u32_size(mut value: u32) -> usize {
    let mut size = 1;

    while value >= 0x80 {
        value >>= 7;
        size += 1;
    }

    size
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_multiple_packets_and_sub_clients() {
        let batch = BedrockBatch::from_packets(vec![
            BedrockPacket::with_sub_clients(0x01, 0, 0, b"login".to_vec()).unwrap(),
            BedrockPacket::with_sub_clients(0x123, 2, 3, b"payload".to_vec()).unwrap(),
        ]);

        let encoded = batch.encode().unwrap();
        let decoded = BedrockBatch::decode(&encoded).unwrap();

        assert_eq!(decoded, batch);
    }

    #[test]
    fn round_trips_empty_payload() {
        let batch = BedrockBatch::from_packets(vec![BedrockPacket::new(0x02, Vec::new()).unwrap()]);

        assert_eq!(
            BedrockBatch::decode(&batch.encode().unwrap()).unwrap(),
            batch
        );
    }

    #[test]
    fn decodes_batch_without_raknet_marker() {
        let batch =
            BedrockBatch::from_packets(
                vec![BedrockPacket::new(0x01, b"payload".to_vec()).unwrap()],
            );
        let encoded = batch.encode().unwrap();
        assert_eq!(BedrockBatch::decode(&encoded).unwrap(), batch);
        assert_ne!(encoded.first(), Some(&0xfe));
    }

    #[test]
    fn rejects_truncated_packet() {
        assert_eq!(
            BedrockBatch::decode(&[0x03, 0x01]),
            Err(BatchError::TruncatedPacket)
        );
    }

    #[test]
    fn rejects_too_many_packets_before_encoding() {
        let batch = BedrockBatch::from_packets(vec![
            BedrockPacket::new(0x01, Vec::new()).unwrap();
            MAX_BATCH_PACKETS + 1
        ]);
        assert_eq!(
            batch.encode(),
            Err(BatchError::TooManyPackets(MAX_BATCH_PACKETS + 1))
        );
    }

    #[test]
    fn rejects_invalid_sub_client() {
        assert_eq!(
            BedrockPacket::with_sub_clients(0x01, 4, 0, Vec::new()),
            Err(BatchError::InvalidSubClientId(4))
        );
    }
}
