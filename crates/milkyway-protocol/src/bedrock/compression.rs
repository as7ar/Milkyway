use std::fmt;
use std::io::{Read, Write};

use super::packets::PacketCompressionAlgorithm;
use flate2::{bufread::DeflateDecoder, write::DeflateEncoder, Compression};

use super::batch::MAX_BATCH_SIZE;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompressionMode {
    Disabled,
    Negotiated {
        algorithm: PacketCompressionAlgorithm,
        threshold: u16,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressionError {
    InvalidLimit,
    BatchTooLarge {
        size: usize,
        limit: usize,
    },
    EmptyFrame,
    UnsupportedAlgorithm(u8),
    AlgorithmMismatch {
        negotiated: PacketCompressionAlgorithm,
        received: u8,
    },
    InvalidCompressedData,
    DecompressedBatchTooLarge {
        size: usize,
        limit: usize,
    },
    TrailingCompressedData,
    CompressionFailed,
}

impl fmt::Display for CompressionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLimit => f.write_str("compression size limit must be within 1..=MAX_BATCH_SIZE"),
            Self::BatchTooLarge { size, limit } => write!(f, "batch size {size} exceeds limit {limit}"),
            Self::EmptyFrame => f.write_str("compressed batch is missing its algorithm byte"),
            Self::UnsupportedAlgorithm(id) => write!(f, "unsupported batch compression algorithm: {id:#04x}"),
            Self::AlgorithmMismatch { negotiated, received } => write!(f, "batch compression algorithm {received:#04x} does not match negotiated algorithm {negotiated:?}"),
            Self::InvalidCompressedData => f.write_str("invalid compressed batch payload"),
            Self::DecompressedBatchTooLarge { size, limit } => write!(f, "decompressed batch size {size} exceeds limit {limit}"),
            Self::TrailingCompressedData => f.write_str("compressed batch contains trailing bytes"),
            Self::CompressionFailed => f.write_str("batch compression failed"),
        }
    }
}

impl std::error::Error for CompressionError {}

pub type Result<T> = std::result::Result<T, CompressionError>;

#[derive(Debug, Clone, Copy)]
pub struct BatchCompression {
    mode: CompressionMode,
    max_batch_size: usize,
}

impl BatchCompression {
    pub fn new(mode: CompressionMode, max_batch_size: usize) -> Result<Self> {
        if !(1..=MAX_BATCH_SIZE).contains(&max_batch_size) {
            return Err(CompressionError::InvalidLimit);
        }
        Ok(Self {
            mode,
            max_batch_size,
        })
    }

    pub fn disabled() -> Self {
        Self {
            mode: CompressionMode::Disabled,
            max_batch_size: MAX_BATCH_SIZE,
        }
    }

    pub fn negotiated(algorithm: PacketCompressionAlgorithm, threshold: u16) -> Self {
        Self {
            mode: CompressionMode::Negotiated {
                algorithm,
                threshold,
            },
            max_batch_size: MAX_BATCH_SIZE,
        }
    }

    pub fn with_limit(mode: CompressionMode, max_batch_size: usize) -> Result<Self> {
        Self::new(mode, max_batch_size)
    }

    pub fn mode(&self) -> CompressionMode {
        self.mode
    }

    pub fn encode(&self, batch: &[u8]) -> Result<Vec<u8>> {
        self.check_size(batch.len())?;
        let CompressionMode::Negotiated {
            algorithm,
            threshold,
        } = self.mode
        else {
            return Ok(batch.to_vec());
        };

        if algorithm == PacketCompressionAlgorithm::None
            || threshold == 0
            || batch.len() < usize::from(threshold)
        {
            return self.frame(0xff, batch);
        }

        let (id, compressed) = match algorithm {
            PacketCompressionAlgorithm::Zlib => (0, compress_deflate(batch)?),
            PacketCompressionAlgorithm::Snappy => (
                1,
                snap::raw::Encoder::new()
                    .compress_vec(batch)
                    .map_err(|_| CompressionError::CompressionFailed)?,
            ),
            PacketCompressionAlgorithm::None => unreachable!(),
        };

        if compressed.len() > self.max_batch_size {
            return self.frame(0xff, batch);
        }
        self.frame(id, &compressed)
    }

    pub fn decode(&self, frame: &[u8]) -> Result<Vec<u8>> {
        if matches!(self.mode, CompressionMode::Disabled) {
            self.check_size(frame.len())?;
            return Ok(frame.to_vec());
        }
        if frame.is_empty() {
            return Err(CompressionError::EmptyFrame);
        }
        self.check_size(frame.len() - 1)?;

        let CompressionMode::Negotiated { algorithm, .. } = self.mode else {
            unreachable!()
        };
        let payload = &frame[1..];

        match frame[0] {
            0xff => Ok(payload.to_vec()),
            0 => {
                if algorithm != PacketCompressionAlgorithm::Zlib {
                    return Err(CompressionError::AlgorithmMismatch {
                        negotiated: algorithm,
                        received: 0,
                    });
                }
                decompress_deflate(payload, self.max_batch_size)
            }
            1 => {
                if algorithm != PacketCompressionAlgorithm::Snappy {
                    return Err(CompressionError::AlgorithmMismatch {
                        negotiated: algorithm,
                        received: 1,
                    });
                }
                decompress_snappy(payload, self.max_batch_size)
            }
            id => Err(CompressionError::UnsupportedAlgorithm(id)),
        }
    }

    fn frame(&self, id: u8, payload: &[u8]) -> Result<Vec<u8>> {
        let capacity = payload
            .len()
            .checked_add(1)
            .ok_or(CompressionError::BatchTooLarge {
                size: usize::MAX,
                limit: self.max_batch_size,
            })?;
        let mut frame = Vec::with_capacity(capacity);
        frame.push(id);
        frame.extend_from_slice(payload);
        Ok(frame)
    }

    fn check_size(&self, size: usize) -> Result<()> {
        if size > self.max_batch_size {
            return Err(CompressionError::BatchTooLarge {
                size,
                limit: self.max_batch_size,
            });
        }
        Ok(())
    }
}

impl Default for BatchCompression {
    fn default() -> Self {
        Self::disabled()
    }
}

fn compress_deflate(input: &[u8]) -> Result<Vec<u8>> {
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
    encoder
        .write_all(input)
        .map_err(|_| CompressionError::CompressionFailed)?;
    encoder
        .finish()
        .map_err(|_| CompressionError::CompressionFailed)
}

fn decompress_deflate(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let mut decoder = DeflateDecoder::new(input);
    let mut output = Vec::new();
    let mut chunk = [0u8; 8192];

    loop {
        let read = decoder
            .read(&mut chunk)
            .map_err(|_| CompressionError::InvalidCompressedData)?;
        if read == 0 {
            break;
        }
        let attempted =
            output
                .len()
                .checked_add(read)
                .ok_or(CompressionError::DecompressedBatchTooLarge {
                    size: usize::MAX,
                    limit,
                })?;
        if attempted > limit {
            return Err(CompressionError::DecompressedBatchTooLarge {
                size: attempted,
                limit,
            });
        }
        output.extend_from_slice(&chunk[..read]);
    }

    if !decoder.into_inner().is_empty() {
        return Err(CompressionError::TrailingCompressedData);
    }
    Ok(output)
}

fn decompress_snappy(input: &[u8], limit: usize) -> Result<Vec<u8>> {
    let size =
        snap::raw::decompress_len(input).map_err(|_| CompressionError::InvalidCompressedData)?;
    if size > limit {
        return Err(CompressionError::DecompressedBatchTooLarge { size, limit });
    }
    let mut output = vec![0; size];
    let written = snap::raw::Decoder::new()
        .decompress(input, &mut output)
        .map_err(|_| CompressionError::InvalidCompressedData)?;
    output.truncate(written);
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_mode_does_not_add_a_compression_header() {
        let codec = BatchCompression::disabled();
        let frame = codec.encode(b"raw batch").unwrap();
        assert_eq!(frame, b"raw batch");
        assert_eq!(codec.decode(&frame).unwrap(), b"raw batch");
    }

    #[test]
    fn negotiated_zlib_uses_raw_deflate_and_threshold() {
        let codec = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 12);
        let small = codec.encode(b"hello").unwrap();
        assert_eq!(small, [vec![0xff], b"hello".to_vec()].concat());

        let batch = b"hello world!";
        let frame = codec.encode(batch).unwrap();
        assert_eq!(frame[0], 0);
        assert_eq!(codec.decode(&frame).unwrap(), batch);
    }

    #[test]
    fn decodes_independent_raw_deflate_fixture() {
        let mut frame = vec![0];
        frame.extend_from_slice(&[
            0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0x28, 0xcf, 0x2f, 0xca, 0x49, 0x01, 0x00,
        ]);
        let codec = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        assert_eq!(codec.decode(&frame).unwrap(), b"hello world");
    }

    #[test]
    fn negotiated_snappy_uses_raw_block_format() {
        let codec = BatchCompression::negotiated(PacketCompressionAlgorithm::Snappy, 1);
        let mut fixture = vec![1, 0x0b, 0x28];
        fixture.extend_from_slice(b"hello world");
        assert_eq!(codec.decode(&fixture).unwrap(), b"hello world");

        let encoded = codec.encode(b"hello world").unwrap();
        assert_eq!(encoded[0], 1);
        assert_eq!(codec.decode(&encoded).unwrap(), b"hello world");
    }

    #[test]
    fn threshold_zero_and_none_algorithm_keep_batches_uncompressed() {
        let zlib = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 0);
        assert_eq!(zlib.encode(b"batch").unwrap(), b"\xffbatch");

        let none = BatchCompression::negotiated(PacketCompressionAlgorithm::None, 1);
        assert_eq!(none.encode(b"batch").unwrap(), b"\xffbatch");
    }

    #[test]
    fn rejects_missing_header_unknown_and_mismatched_algorithms() {
        let zlib = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        assert_eq!(zlib.decode(&[]), Err(CompressionError::EmptyFrame));
        assert_eq!(
            zlib.decode(&[2, 0]),
            Err(CompressionError::UnsupportedAlgorithm(2))
        );
        assert_eq!(
            zlib.decode(&[1, 0]),
            Err(CompressionError::AlgorithmMismatch {
                negotiated: PacketCompressionAlgorithm::Zlib,
                received: 1,
            })
        );
    }

    #[test]
    fn rejects_malformed_and_trailing_deflate_data() {
        let codec = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1);
        assert_eq!(
            codec.decode(&[0, 0xff]),
            Err(CompressionError::InvalidCompressedData)
        );

        let mut trailing = vec![
            0, 0xcb, 0x48, 0xcd, 0xc9, 0xc9, 0x57, 0x28, 0xcf, 0x2f, 0xca, 0x49, 0x01, 0x00, 0xaa,
        ];
        assert_eq!(
            codec.decode(&trailing),
            Err(CompressionError::TrailingCompressedData)
        );
        trailing.pop();
    }

    #[test]
    fn rejects_snappy_decompression_bomb_before_allocating_output() {
        let codec = BatchCompression::with_limit(
            CompressionMode::Negotiated {
                algorithm: PacketCompressionAlgorithm::Snappy,
                threshold: 1,
            },
            1024,
        )
        .unwrap();
        assert_eq!(
            codec.decode(&[1, 0x80, 0x80, 0x04]),
            Err(CompressionError::DecompressedBatchTooLarge {
                size: 65_536,
                limit: 1024
            })
        );
    }

    #[test]
    fn rejects_oversized_raw_and_decompressed_batches() {
        let codec = BatchCompression::with_limit(
            CompressionMode::Negotiated {
                algorithm: PacketCompressionAlgorithm::Zlib,
                threshold: 1,
            },
            8,
        )
        .unwrap();
        assert!(matches!(
            codec.encode(b"more than eight"),
            Err(CompressionError::BatchTooLarge { .. })
        ));

        let large = BatchCompression::negotiated(PacketCompressionAlgorithm::Zlib, 1)
            .encode(b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
            .unwrap();
        assert!(matches!(
            codec.decode(&large),
            Err(CompressionError::DecompressedBatchTooLarge { .. })
        ));
    }
}
