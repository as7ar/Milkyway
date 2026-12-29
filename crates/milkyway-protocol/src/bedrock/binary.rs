use std::fmt;

pub const DEFAULT_MAX_BUFFER_SIZE: usize = 8 * 1024 * 1024;
pub const DEFAULT_MAX_STRING_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    UnexpectedEof { needed: usize, remaining: usize },
    LengthLimitExceeded { length: usize, limit: usize },
    LengthOverflow,
    VarIntOverflow,
    NonCanonicalVarInt,
    InvalidUtf8,
    InvalidBoolean(u8),
    BufferLimitExceeded { attempted: usize, limit: usize },
    UnsupportedEnumValue { type_name: &'static str, value: u64 },
    VersionFieldMismatch { field: &'static str, protocol: u32 },
    UnsupportedProtocolVersion(u32),
    TrailingBytes(usize),
    InvalidPacketFields(&'static str),
    InvalidJson,
    InvalidLoginEnvelope(&'static str),
}

impl fmt::Display for CodecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnexpectedEof { needed, remaining } => write!(
                f,
                "unexpected end of input: need {needed} bytes, have {remaining}"
            ),
            Self::LengthLimitExceeded { length, limit } => {
                write!(f, "length {length} exceeds limit {limit}")
            }
            Self::LengthOverflow => f.write_str("length does not fit the target integer type"),
            Self::VarIntOverflow => f.write_str("VarInt exceeds its integer width"),
            Self::NonCanonicalVarInt => f.write_str("VarInt uses a non-canonical encoding"),
            Self::InvalidUtf8 => f.write_str("string contains invalid UTF-8"),
            Self::InvalidBoolean(value) => write!(f, "invalid boolean byte: {value}"),
<<<<<<< HEAD
            Self::BufferLimitExceeded { attempted, limit } => {
                write!(f, "encoded buffer size {attempted} exceeds limit {limit}")
            }
            Self::UnsupportedEnumValue { type_name, value } => {
                write!(f, "unsupported {type_name} value: {value}")
            }
            Self::VersionFieldMismatch { field, protocol } => {
                write!(f, "field {field} is incompatible with protocol {protocol}")
            }
            Self::UnsupportedProtocolVersion(protocol) => {
                write!(f, "unsupported protocol version: {protocol}")
            }
            Self::TrailingBytes(length) => {
                write!(f, "packet payload contains {length} trailing bytes")
            }
=======
            Self::BufferLimitExceeded { attempted, limit } => write!(f, "encoded buffer size {attempted} exceeds limit {limit}"),
            Self::UnsupportedEnumValue { type_name, value } => write!(f, "unsupported {type_name} value: {value}"),
            Self::VersionFieldMismatch { field, protocol } => write!(f, "field {field} is incompatible with protocol {protocol}"),
            Self::UnsupportedProtocolVersion(protocol) => write!(f, "unsupported protocol version: {protocol}"),
            Self::TrailingBytes(length) => write!(f, "packet payload contains {length} trailing bytes"),
            Self::InvalidPacketFields(reason) => write!(f, "invalid packet fields: {reason}"),
            Self::InvalidJson => f.write_str("login identity contains invalid JSON"),
            Self::InvalidLoginEnvelope(reason) => write!(f, "invalid login identity envelope: {reason}"),
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be
        }
    }
}

impl std::error::Error for CodecError {}

pub type Result<T> = std::result::Result<T, CodecError>;

#[derive(Debug, Clone)]
pub struct Reader<'a> {
    input: &'a [u8],
    cursor: usize,
    max_string_size: usize,
}

impl<'a> Reader<'a> {
    pub fn new(input: &'a [u8]) -> Self {
        Self::with_string_limit(input, DEFAULT_MAX_STRING_SIZE)
    }

    pub fn with_string_limit(input: &'a [u8], max_string_size: usize) -> Self {
        Self {
            input,
            cursor: 0,
            max_string_size,
        }
    }

    pub fn position(&self) -> usize {
        self.cursor
    }
    pub fn remaining(&self) -> usize {
        self.input.len() - self.cursor
    }
    pub fn is_empty(&self) -> bool {
        self.remaining() == 0
    }

    pub fn read_slice(&mut self, length: usize) -> Result<&'a [u8]> {
        let end = self
            .cursor
            .checked_add(length)
            .ok_or(CodecError::LengthOverflow)?;
        if end > self.input.len() {
            return Err(CodecError::UnexpectedEof {
                needed: length,
                remaining: self.remaining(),
            });
        }
        let bytes = &self.input[self.cursor..end];
        self.cursor = end;
        Ok(bytes)
    }

    pub fn read_u8(&mut self) -> Result<u8> {
        Ok(self.read_slice(1)?[0])
    }
    pub fn read_i8(&mut self) -> Result<i8> {
        Ok(self.read_u8()? as i8)
    }
    pub fn read_bool(&mut self) -> Result<bool> {
        match self.read_u8()? {
            0 => Ok(false),
            1 => Ok(true),
            value => Err(CodecError::InvalidBoolean(value)),
        }
    }
<<<<<<< HEAD
    pub fn read_u16_be(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.read_slice(2)?.try_into().unwrap()))
    }
    pub fn read_i16_be(&mut self) -> Result<i16> {
        Ok(i16::from_be_bytes(self.read_slice(2)?.try_into().unwrap()))
    }
    pub fn read_u32_be(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.read_slice(4)?.try_into().unwrap()))
    }
    pub fn read_i32_be(&mut self) -> Result<i32> {
        Ok(i32::from_be_bytes(self.read_slice(4)?.try_into().unwrap()))
    }
    pub fn read_u64_be(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.read_slice(8)?.try_into().unwrap()))
    }
    pub fn read_i64_be(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.read_slice(8)?.try_into().unwrap()))
    }
    pub fn read_u16_le(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.read_slice(2)?.try_into().unwrap()))
    }
    pub fn read_i16_le(&mut self) -> Result<i16> {
        Ok(i16::from_le_bytes(self.read_slice(2)?.try_into().unwrap()))
    }
    pub fn read_u32_le(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.read_slice(4)?.try_into().unwrap()))
    }
    pub fn read_i32_le(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.read_slice(4)?.try_into().unwrap()))
    }
    pub fn read_u64_le(&mut self) -> Result<u64> {
        Ok(u64::from_le_bytes(self.read_slice(8)?.try_into().unwrap()))
    }
    pub fn read_i64_le(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.read_slice(8)?.try_into().unwrap()))
    }
    pub fn read_f32_le(&mut self) -> Result<f32> {
        Ok(f32::from_bits(self.read_u32_le()?))
    }
    pub fn read_f64_le(&mut self) -> Result<f64> {
        Ok(f64::from_bits(self.read_u64_le()?))
    }
    pub fn read_uuid(&mut self) -> Result<[u8; 16]> {
        Ok(self.read_slice(16)?.try_into().unwrap())
    }
=======
    pub fn read_u16_be(&mut self) -> Result<u16> { Ok(u16::from_be_bytes(self.read_slice(2)?.try_into().unwrap())) }
    pub fn read_i16_be(&mut self) -> Result<i16> { Ok(i16::from_be_bytes(self.read_slice(2)?.try_into().unwrap())) }
    pub fn read_u32_be(&mut self) -> Result<u32> { Ok(u32::from_be_bytes(self.read_slice(4)?.try_into().unwrap())) }
    pub fn read_i32_be(&mut self) -> Result<i32> { Ok(i32::from_be_bytes(self.read_slice(4)?.try_into().unwrap())) }
    pub fn read_u64_be(&mut self) -> Result<u64> { Ok(u64::from_be_bytes(self.read_slice(8)?.try_into().unwrap())) }
    pub fn read_i64_be(&mut self) -> Result<i64> { Ok(i64::from_be_bytes(self.read_slice(8)?.try_into().unwrap())) }
    pub fn read_u16_le(&mut self) -> Result<u16> { Ok(u16::from_le_bytes(self.read_slice(2)?.try_into().unwrap())) }
    pub fn read_i16_le(&mut self) -> Result<i16> { Ok(i16::from_le_bytes(self.read_slice(2)?.try_into().unwrap())) }
    pub fn read_u32_le(&mut self) -> Result<u32> { Ok(u32::from_le_bytes(self.read_slice(4)?.try_into().unwrap())) }
    pub fn read_i32_le(&mut self) -> Result<i32> { Ok(i32::from_le_bytes(self.read_slice(4)?.try_into().unwrap())) }
    pub fn read_u64_le(&mut self) -> Result<u64> { Ok(u64::from_le_bytes(self.read_slice(8)?.try_into().unwrap())) }
    pub fn read_i64_le(&mut self) -> Result<i64> { Ok(i64::from_le_bytes(self.read_slice(8)?.try_into().unwrap())) }
    pub fn read_f32_le(&mut self) -> Result<f32> { Ok(f32::from_bits(self.read_u32_le()?)) }
    pub fn read_f64_le(&mut self) -> Result<f64> { Ok(f64::from_bits(self.read_u64_le()?)) }
    pub fn read_mce_uuid(&mut self) -> Result<[u8; 16]> {
        let wire = self.read_slice(16)?;
        let mut uuid = [0u8; 16];
        for index in 0..8 {
            uuid[index] = wire[7 - index];
            uuid[index + 8] = wire[15 - index];
        }
        Ok(uuid)
    }

    pub fn read_uuid(&mut self) -> Result<[u8; 16]> { Ok(self.read_slice(16)?.try_into().unwrap()) }
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be

    pub fn read_var_u32(&mut self) -> Result<u32> {
        let mut value = 0u32;
        for index in 0..5 {
            let byte = self.read_u8()?;
            if index == 4 && byte > 0x0f {
                return Err(CodecError::VarIntOverflow);
            }
            value |= u32::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                if index > 0 && value < (1u32 << (index * 7)) {
                    return Err(CodecError::NonCanonicalVarInt);
                }
                return Ok(value);
            }
        }
        Err(CodecError::VarIntOverflow)
    }

    pub fn read_var_u64(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for index in 0..10 {
            let byte = self.read_u8()?;
            if index == 9 && byte > 0x01 {
                return Err(CodecError::VarIntOverflow);
            }
            value |= u64::from(byte & 0x7f) << (index * 7);
            if byte & 0x80 == 0 {
                if index > 0 && value < (1u64 << (index * 7)) {
                    return Err(CodecError::NonCanonicalVarInt);
                }
                return Ok(value);
            }
        }
        Err(CodecError::VarIntOverflow)
    }

    pub fn read_var_i32(&mut self) -> Result<i32> {
        let value = self.read_var_u32()?;
        Ok(((value >> 1) as i32) ^ (-((value & 1) as i32)))
    }

    pub fn read_var_i64(&mut self) -> Result<i64> {
        let value = self.read_var_u64()?;
        Ok(((value >> 1) as i64) ^ (-((value & 1) as i64)))
    }

    pub fn read_bytes(&mut self, max_length: usize) -> Result<Vec<u8>> {
        let length =
            usize::try_from(self.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
        if length > max_length {
            return Err(CodecError::LengthLimitExceeded {
                length,
                limit: max_length,
            });
        }
        Ok(self.read_slice(length)?.to_vec())
    }

    pub fn read_string(&mut self) -> Result<String> {
        let length =
            usize::try_from(self.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
        if length > self.max_string_size {
            return Err(CodecError::LengthLimitExceeded {
                length,
                limit: self.max_string_size,
            });
        }
        let bytes = self.read_slice(length)?;
        String::from_utf8(bytes.to_vec()).map_err(|_| CodecError::InvalidUtf8)
    }
}

#[derive(Debug, Clone)]
pub struct Writer {
    output: Vec<u8>,
    limit: usize,
    max_string_size: usize,
}

impl Default for Writer {
    fn default() -> Self {
        Self::new(DEFAULT_MAX_BUFFER_SIZE)
    }
}

impl Writer {
    pub fn new(limit: usize) -> Self {
        Self {
            output: Vec::new(),
            limit,
            max_string_size: DEFAULT_MAX_STRING_SIZE,
        }
    }

    pub fn with_string_limit(limit: usize, max_string_size: usize) -> Self {
        Self {
            output: Vec::new(),
            limit,
            max_string_size,
        }
    }

    pub fn len(&self) -> usize {
        self.output.len()
    }
    pub fn is_empty(&self) -> bool {
        self.output.is_empty()
    }
    pub fn as_slice(&self) -> &[u8] {
        &self.output
    }
    pub fn into_inner(self) -> Vec<u8> {
        self.output
    }

    fn reserve_write(&mut self, length: usize) -> Result<()> {
        let attempted = self
            .output
            .len()
            .checked_add(length)
            .ok_or(CodecError::LengthOverflow)?;
        if attempted > self.limit {
            return Err(CodecError::BufferLimitExceeded {
                attempted,
                limit: self.limit,
            });
        }
        self.output.reserve(length);
        Ok(())
    }

    pub fn write_slice(&mut self, bytes: &[u8]) -> Result<()> {
        self.reserve_write(bytes.len())?;
        self.output.extend_from_slice(bytes);
        Ok(())
    }
<<<<<<< HEAD
    pub fn write_u8(&mut self, value: u8) -> Result<()> {
        self.write_slice(&[value])
    }
    pub fn write_i8(&mut self, value: i8) -> Result<()> {
        self.write_u8(value as u8)
    }
    pub fn write_bool(&mut self, value: bool) -> Result<()> {
        self.write_u8(u8::from(value))
    }
    pub fn write_u16_be(&mut self, value: u16) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_i16_be(&mut self, value: i16) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_u32_be(&mut self, value: u32) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_i32_be(&mut self, value: i32) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_u64_be(&mut self, value: u64) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_i64_be(&mut self, value: i64) -> Result<()> {
        self.write_slice(&value.to_be_bytes())
    }
    pub fn write_u16_le(&mut self, value: u16) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_i16_le(&mut self, value: i16) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_u32_le(&mut self, value: u32) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_i32_le(&mut self, value: i32) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_u64_le(&mut self, value: u64) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_i64_le(&mut self, value: i64) -> Result<()> {
        self.write_slice(&value.to_le_bytes())
    }
    pub fn write_f32_le(&mut self, value: f32) -> Result<()> {
        self.write_u32_le(value.to_bits())
    }
    pub fn write_f64_le(&mut self, value: f64) -> Result<()> {
        self.write_u64_le(value.to_bits())
    }
    pub fn write_uuid(&mut self, value: &[u8; 16]) -> Result<()> {
        self.write_slice(value)
    }
=======
    pub fn write_u8(&mut self, value: u8) -> Result<()> { self.write_slice(&[value]) }
    pub fn write_i8(&mut self, value: i8) -> Result<()> { self.write_u8(value as u8) }
    pub fn write_bool(&mut self, value: bool) -> Result<()> { self.write_u8(u8::from(value)) }
    pub fn write_u16_be(&mut self, value: u16) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_i16_be(&mut self, value: i16) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_u32_be(&mut self, value: u32) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_i32_be(&mut self, value: i32) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_u64_be(&mut self, value: u64) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_i64_be(&mut self, value: i64) -> Result<()> { self.write_slice(&value.to_be_bytes()) }
    pub fn write_u16_le(&mut self, value: u16) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_i16_le(&mut self, value: i16) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_u32_le(&mut self, value: u32) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_i32_le(&mut self, value: i32) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_u64_le(&mut self, value: u64) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_i64_le(&mut self, value: i64) -> Result<()> { self.write_slice(&value.to_le_bytes()) }
    pub fn write_f32_le(&mut self, value: f32) -> Result<()> { self.write_u32_le(value.to_bits()) }
    pub fn write_f64_le(&mut self, value: f64) -> Result<()> { self.write_u64_le(value.to_bits()) }
    pub fn write_mce_uuid(&mut self, value: &[u8; 16]) -> Result<()> {
        let mut wire = [0u8; 16];
        for index in 0..8 {
            wire[index] = value[7 - index];
            wire[index + 8] = value[15 - index];
        }
        self.write_slice(&wire)
    }

    pub fn write_uuid(&mut self, value: &[u8; 16]) -> Result<()> { self.write_slice(value) }
>>>>>>> f366c05adb4bac7e52180fc365a910dfb86e86be

    pub fn write_var_u32(&mut self, mut value: u32) -> Result<()> {
        let mut bytes = [0u8; 5];
        let mut length = 0;
        while value >= 0x80 {
            bytes[length] = (value as u8) | 0x80;
            value >>= 7;
            length += 1;
        }
        bytes[length] = value as u8;
        self.write_slice(&bytes[..=length])
    }

    pub fn write_var_u64(&mut self, mut value: u64) -> Result<()> {
        let mut bytes = [0u8; 10];
        let mut length = 0;
        while value >= 0x80 {
            bytes[length] = (value as u8) | 0x80;
            value >>= 7;
            length += 1;
        }
        bytes[length] = value as u8;
        self.write_slice(&bytes[..=length])
    }

    pub fn write_var_i32(&mut self, value: i32) -> Result<()> {
        self.write_var_u32(((value as u32) << 1) ^ ((value >> 31) as u32))
    }

    pub fn write_var_i64(&mut self, value: i64) -> Result<()> {
        self.write_var_u64(((value as u64) << 1) ^ ((value >> 63) as u64))
    }

    pub fn write_bytes(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.len() > u32::MAX as usize {
            return Err(CodecError::LengthOverflow);
        }

        let mut prefix = [0u8; 5];
        let mut value = bytes.len() as u32;
        let mut prefix_len = 0;
        while value >= 0x80 {
            prefix[prefix_len] = (value as u8) | 0x80;
            value >>= 7;
            prefix_len += 1;
        }
        prefix[prefix_len] = value as u8;
        prefix_len += 1;

        let total = prefix_len
            .checked_add(bytes.len())
            .ok_or(CodecError::LengthOverflow)?;
        self.reserve_write(total)?;
        self.output.extend_from_slice(&prefix[..prefix_len]);
        self.output.extend_from_slice(bytes);
        Ok(())
    }

    pub fn write_string(&mut self, value: &str) -> Result<()> {
        if value.len() > self.max_string_size {
            return Err(CodecError::LengthLimitExceeded {
                length: value.len(),
                limit: self.max_string_size,
            });
        }
        self.write_bytes(value.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_big_endian_integer_types() {
        let mut writer = Writer::default();
        writer.write_i16_be(-1234).unwrap();
        writer.write_i32_be(0x12345678).unwrap();
        writer.write_i64_be(-123456789).unwrap();

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(reader.read_i16_be().unwrap(), -1234);
        assert_eq!(reader.read_i32_be().unwrap(), 0x12345678);
        assert_eq!(reader.read_i64_be().unwrap(), -123456789);
        assert!(reader.is_empty());
    }

    #[test]
    fn round_trips_numeric_types_and_uuid() {
        let uuid = [0xAB; 16];
        let mut writer = Writer::default();
        writer.write_u8(0xFE).unwrap();
        writer.write_i16_le(-1234).unwrap();
        writer.write_u32_le(0xDEADBEEF).unwrap();
        writer.write_i64_le(-123456789).unwrap();
        writer.write_f32_le(1.25).unwrap();
        writer.write_f64_le(-9.5).unwrap();
        writer.write_uuid(&uuid).unwrap();

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(reader.read_u8().unwrap(), 0xFE);
        assert_eq!(reader.read_i16_le().unwrap(), -1234);
        assert_eq!(reader.read_u32_le().unwrap(), 0xDEADBEEF);
        assert_eq!(reader.read_i64_le().unwrap(), -123456789);
        assert_eq!(reader.read_f32_le().unwrap(), 1.25);
        assert_eq!(reader.read_f64_le().unwrap(), -9.5);
        assert_eq!(reader.read_uuid().unwrap(), uuid);
        assert!(reader.is_empty());
    }

    #[test]
    fn round_trips_varints_at_boundaries() {
        let u32_values = [0, 1, 127, 128, 16383, 16384, u32::MAX];
        let u64_values = [0, 1, 127, 128, u32::MAX as u64, u64::MAX];
        let i32_values = [i32::MIN, -12345, -1, 0, 1, 12345, i32::MAX];
        let i64_values = [i64::MIN, -123456789, -1, 0, 1, 123456789, i64::MAX];

        let mut writer = Writer::default();
        for value in u32_values {
            writer.write_var_u32(value).unwrap();
        }
        for value in u64_values {
            writer.write_var_u64(value).unwrap();
        }
        for value in i32_values {
            writer.write_var_i32(value).unwrap();
        }
        for value in i64_values {
            writer.write_var_i64(value).unwrap();
        }

        let mut reader = Reader::new(writer.as_slice());
        for value in u32_values {
            assert_eq!(reader.read_var_u32().unwrap(), value);
        }
        for value in u64_values {
            assert_eq!(reader.read_var_u64().unwrap(), value);
        }
        for value in i32_values {
            assert_eq!(reader.read_var_i32().unwrap(), value);
        }
        for value in i64_values {
            assert_eq!(reader.read_var_i64().unwrap(), value);
        }
        assert!(reader.is_empty());
    }

    #[test]
    fn round_trips_strings_and_byte_arrays() {
        let mut writer = Writer::default();
        writer.write_string("MilkyWay 🌌").unwrap();
        writer.write_bytes(&[1, 2, 3, 4]).unwrap();

        let mut reader = Reader::new(writer.as_slice());
        assert_eq!(reader.read_string().unwrap(), "MilkyWay 🌌");
        assert_eq!(reader.read_bytes(4).unwrap(), [1, 2, 3, 4]);
        assert!(reader.is_empty());
    }

    #[test]
    fn rejects_truncated_and_non_canonical_varints() {
        assert_eq!(
            Reader::new(&[0x80]).read_var_u32(),
            Err(CodecError::UnexpectedEof {
                needed: 1,
                remaining: 0
            })
        );
        assert_eq!(
            Reader::new(&[0x80, 0x00]).read_var_u32(),
            Err(CodecError::NonCanonicalVarInt)
        );
        assert_eq!(
            Reader::new(&[0xFF, 0xFF, 0xFF, 0xFF, 0x10]).read_var_u32(),
            Err(CodecError::VarIntOverflow)
        );
    }

    #[test]
    fn rejects_invalid_bool_utf8_and_oversized_lengths() {
        assert_eq!(
            Reader::new(&[2]).read_bool(),
            Err(CodecError::InvalidBoolean(2))
        );
        assert_eq!(
            Reader::new(&[2, 0xC3, 0x28]).read_string(),
            Err(CodecError::InvalidUtf8)
        );
        assert_eq!(
            Reader::new(&[5, 1, 2, 3, 4, 5]).read_bytes(4),
            Err(CodecError::LengthLimitExceeded {
                length: 5,
                limit: 4
            })
        );
    }

    #[test]
    fn writer_rejects_oversized_byte_array_without_partial_prefix() {
        let mut writer = Writer::new(3);
        writer.write_u8(0xAA).unwrap();
        assert_eq!(
            writer.write_bytes(&[1, 2, 3]),
            Err(CodecError::BufferLimitExceeded {
                attempted: 5,
                limit: 3
            })
        );
        assert_eq!(writer.as_slice(), &[0xAA]);
    }

    #[test]
    fn writer_enforces_buffer_limit_without_partial_write() {
        let mut writer = Writer::new(2);
        writer.write_u16_le(0x1234).unwrap();
        assert_eq!(
            writer.write_u8(1),
            Err(CodecError::BufferLimitExceeded {
                attempted: 3,
                limit: 2
            })
        );
        assert_eq!(writer.as_slice(), &[0x34, 0x12]);
    }
}
