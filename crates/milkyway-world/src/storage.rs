use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Mutex;

use super::{
    BlockStateId, BlockStorage, ChunkColumn, ChunkPos, SubChunk, MAX_BLOCK_PALETTE_ENTRIES,
};

pub const DEFAULT_MAX_CHUNK_FILE_BYTES: usize = 2 * 1024 * 1024;
const CHUNK_FILE_MAGIC: &[u8; 4] = b"MWCH";
const CHUNK_FILE_VERSION: u16 = 1;
const MAX_CHUNK_SECTIONS: usize = 64;
static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(1);

#[derive(Debug, thiserror::Error)]
pub enum StorageError {
    #[error("world storage I/O failed: {0}")]
    Io(#[from] std::io::Error),
    #[error("chunk file is {size} bytes, exceeding the configured limit of {limit}")]
    FileTooLarge { size: usize, limit: usize },
    #[error("encoded chunk is {size} bytes, exceeding the configured limit of {limit}")]
    ChunkTooLarge { size: usize, limit: usize },
    #[error("invalid chunk file: {0}")]
    InvalidFormat(&'static str),
    #[error("unsupported chunk file version: {0}")]
    UnsupportedVersion(u16),
}

#[derive(Debug, Clone)]
pub struct WorldStorage {
    root: Arc<PathBuf>,
    max_chunk_bytes: usize,
    write_lock: Arc<Mutex<()>>,
}

impl WorldStorage {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: Arc::new(root.into()),
            max_chunk_bytes: DEFAULT_MAX_CHUNK_FILE_BYTES,
            write_lock: Arc::new(Mutex::new(())),
        }
    }

    pub fn with_max_chunk_bytes(
        root: impl Into<PathBuf>,
        max_chunk_bytes: usize,
    ) -> Result<Self, StorageError> {
        if max_chunk_bytes < 27 || max_chunk_bytes > DEFAULT_MAX_CHUNK_FILE_BYTES {
            return Err(StorageError::InvalidFormat(
                "chunk file limit must be between 27 bytes and 2 MiB",
            ));
        }
        Ok(Self {
            root: Arc::new(root.into()),
            max_chunk_bytes,
            write_lock: Arc::new(Mutex::new(())),
        })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub async fn save_chunk(&self, chunk: &ChunkColumn) -> Result<(), StorageError> {
        let bytes = encode_chunk(chunk)?;
        if bytes.len() > self.max_chunk_bytes {
            return Err(StorageError::ChunkTooLarge {
                size: bytes.len(),
                limit: self.max_chunk_bytes,
            });
        }

        let _guard = self.write_lock.lock().await;
        tokio::fs::create_dir_all(self.root.as_path()).await?;
        let destination = self.chunk_path(chunk.position());
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temporary =
            destination.with_extension(format!("mwch.{}.{}.tmp", std::process::id(), sequence));

        let result = async {
            let mut file = tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)
                .await?;
            file.write_all(&bytes).await?;
            file.sync_all().await?;
            drop(file);
            tokio::fs::rename(&temporary, &destination).await?;
            Ok::<(), std::io::Error>(())
        }
        .await;

        if result.is_err() {
            let _ = tokio::fs::remove_file(&temporary).await;
        }
        result?;
        Ok(())
    }

    pub async fn load_chunk(
        &self,
        position: ChunkPos,
    ) -> Result<Option<ChunkColumn>, StorageError> {
        let path = self.chunk_path(position);
        let file = match tokio::fs::File::open(path).await {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata().await?;
        if metadata.len() > self.max_chunk_bytes as u64 {
            return Err(StorageError::FileTooLarge {
                size: usize::try_from(metadata.len()).unwrap_or(usize::MAX),
                limit: self.max_chunk_bytes,
            });
        }

        let mut limited = file.take(self.max_chunk_bytes as u64 + 1);
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        limited.read_to_end(&mut bytes).await?;
        if bytes.len() > self.max_chunk_bytes {
            return Err(StorageError::FileTooLarge {
                size: bytes.len(),
                limit: self.max_chunk_bytes,
            });
        }
        decode_chunk(&bytes, position).map(Some)
    }

    pub async fn delete_chunk(&self, position: ChunkPos) -> Result<bool, StorageError> {
        let _guard = self.write_lock.lock().await;
        match tokio::fs::remove_file(self.chunk_path(position)).await {
            Ok(()) => Ok(true),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(error) => Err(error.into()),
        }
    }

    fn chunk_path(&self, position: ChunkPos) -> PathBuf {
        self.root
            .join(format!("chunk.{}.{}.mwch", position.x, position.z))
    }
}

fn encode_chunk(chunk: &ChunkColumn) -> Result<Vec<u8>, StorageError> {
    if chunk.sections.len() > MAX_CHUNK_SECTIONS {
        return Err(StorageError::InvalidFormat("too many sub-chunks"));
    }

    let mut bytes = Vec::with_capacity(1024);
    bytes.extend_from_slice(CHUNK_FILE_MAGIC);
    bytes.extend_from_slice(&CHUNK_FILE_VERSION.to_le_bytes());
    bytes.extend_from_slice(&chunk.position.x.to_le_bytes());
    bytes.extend_from_slice(&chunk.position.z.to_le_bytes());
    bytes.extend_from_slice(&chunk.revision.to_le_bytes());
    bytes.push(chunk.sections.len() as u8);

    for (section_y, section) in &chunk.sections {
        if section.section_y != *section_y {
            return Err(StorageError::InvalidFormat("sub-chunk key mismatch"));
        }
        let storage = &section.blocks;
        if storage.palette.is_empty()
            || storage.palette.len() > MAX_BLOCK_PALETTE_ENTRIES
            || storage.bits_per_block != bits_for_palette(storage.palette.len())
            || storage.words.len() != packed_word_count(storage.bits_per_block)
        {
            return Err(StorageError::InvalidFormat("invalid block storage"));
        }

        bytes.push(*section_y as u8);
        bytes.push(storage.bits_per_block);
        bytes.extend_from_slice(&(storage.palette.len() as u16).to_le_bytes());
        for state in &storage.palette {
            bytes.extend_from_slice(&state.0.to_le_bytes());
        }
        bytes.extend_from_slice(&(storage.words.len() as u32).to_le_bytes());
        for word in &storage.words {
            bytes.extend_from_slice(&word.to_le_bytes());
        }
    }

    let checksum = crc32(&bytes);
    bytes.extend_from_slice(&checksum.to_le_bytes());
    Ok(bytes)
}

fn decode_chunk(bytes: &[u8], expected_position: ChunkPos) -> Result<ChunkColumn, StorageError> {
    if bytes.len() < 27 {
        return Err(StorageError::InvalidFormat("truncated chunk header"));
    }
    let payload_len = bytes.len() - 4;
    let stored_checksum = u32::from_le_bytes(
        bytes[payload_len..]
            .try_into()
            .map_err(|_| StorageError::InvalidFormat("missing checksum"))?,
    );
    if crc32(&bytes[..payload_len]) != stored_checksum {
        return Err(StorageError::InvalidFormat("chunk checksum mismatch"));
    }

    let mut reader = SliceReader::new(&bytes[..payload_len]);
    if reader.read_slice(4)? != CHUNK_FILE_MAGIC {
        return Err(StorageError::InvalidFormat("invalid chunk magic"));
    }
    let version = reader.read_u16()?;
    if version != CHUNK_FILE_VERSION {
        return Err(StorageError::UnsupportedVersion(version));
    }

    let position = ChunkPos::new(reader.read_i32()?, reader.read_i32()?);
    if position != expected_position {
        return Err(StorageError::InvalidFormat(
            "chunk position does not match its file name",
        ));
    }
    let revision = reader.read_u64()?;
    let section_count = usize::from(reader.read_u8()?);
    if section_count > MAX_CHUNK_SECTIONS {
        return Err(StorageError::InvalidFormat("too many sub-chunks"));
    }

    let mut sections = BTreeMap::new();
    for _ in 0..section_count {
        let section_y = reader.read_i8()?;
        let bits_per_block = reader.read_u8()?;
        let palette_count = usize::from(reader.read_u16()?);
        if palette_count == 0 || palette_count > MAX_BLOCK_PALETTE_ENTRIES {
            return Err(StorageError::InvalidFormat("invalid block palette size"));
        }

        let mut palette = Vec::with_capacity(palette_count);
        for _ in 0..palette_count {
            palette.push(BlockStateId(reader.read_u32()?));
        }

        let word_count = usize::try_from(reader.read_u32()?)
            .map_err(|_| StorageError::InvalidFormat("packed word count overflow"))?;
        if word_count != packed_word_count(bits_per_block) {
            return Err(StorageError::InvalidFormat("invalid packed word count"));
        }
        let mut words = Vec::with_capacity(word_count);
        for _ in 0..word_count {
            words.push(reader.read_u64()?);
        }

        let blocks = BlockStorage::from_parts(palette, bits_per_block, words)?;
        let section = SubChunk { section_y, blocks };
        if sections.insert(section_y, section).is_some() {
            return Err(StorageError::InvalidFormat(
                "duplicate sub-chunk Y coordinate",
            ));
        }
    }

    if !reader.is_empty() {
        return Err(StorageError::InvalidFormat("trailing chunk data"));
    }

    Ok(ChunkColumn {
        position,
        sections,
        revision,
    })
}

impl BlockStorage {
    fn from_parts(
        palette: Vec<BlockStateId>,
        bits_per_block: u8,
        words: Vec<u64>,
    ) -> Result<Self, StorageError> {
        if palette.is_empty()
            || palette.len() > MAX_BLOCK_PALETTE_ENTRIES
            || palette[0] != BlockStateId::AIR
            || bits_per_block != bits_for_palette(palette.len())
            || words.len() != packed_word_count(bits_per_block)
        {
            return Err(StorageError::InvalidFormat(
                "invalid paletted block storage",
            ));
        }

        let mut palette_lookup = std::collections::HashMap::with_capacity(palette.len());
        for (index, state) in palette.iter().copied().enumerate() {
            if palette_lookup.insert(state, index as u16).is_some() {
                return Err(StorageError::InvalidFormat("duplicate block palette entry"));
            }
        }

        let used_bits = super::SUB_CHUNK_VOLUME * usize::from(bits_per_block);
        let remainder = used_bits % 64;
        if remainder != 0 {
            let unused_mask = !((1u64 << remainder) - 1);
            if words.last().is_some_and(|word| word & unused_mask != 0) {
                return Err(StorageError::InvalidFormat(
                    "non-zero block storage padding",
                ));
            }
        }

        let mut non_air_blocks = 0;
        for index in 0..super::SUB_CHUNK_VOLUME {
            let palette_index = read_packed(&words, bits_per_block, index) as usize;
            let Some(state) = palette.get(palette_index) else {
                return Err(StorageError::InvalidFormat(
                    "block palette index out of range",
                ));
            };
            if *state != BlockStateId::AIR {
                non_air_blocks += 1;
            }
        }

        Ok(Self {
            palette,
            palette_lookup,
            bits_per_block,
            words,
            non_air_blocks,
        })
    }
}

fn bits_for_palette(palette_len: usize) -> u8 {
    if palette_len <= 1 {
        return 1;
    }
    (usize::BITS - (palette_len - 1).leading_zeros()) as u8
}

fn packed_word_count(bits_per_block: u8) -> usize {
    (super::SUB_CHUNK_VOLUME * usize::from(bits_per_block)).div_ceil(64)
}

fn read_packed(words: &[u64], bits_per_block: u8, index: usize) -> u64 {
    let bits = usize::from(bits_per_block);
    let bit_index = index * bits;
    let word_index = bit_index / 64;
    let bit_offset = bit_index % 64;
    let mask = (1u64 << bits) - 1;
    let mut value = words[word_index] >> bit_offset;
    if bit_offset + bits > 64 {
        value |= words[word_index + 1] << (64 - bit_offset);
    }
    value & mask
}

struct SliceReader<'a> {
    bytes: &'a [u8],
    cursor: usize,
}

impl<'a> SliceReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, cursor: 0 }
    }

    fn read_slice(&mut self, length: usize) -> Result<&'a [u8], StorageError> {
        let end = self
            .cursor
            .checked_add(length)
            .ok_or(StorageError::InvalidFormat("chunk length overflow"))?;
        if end > self.bytes.len() {
            return Err(StorageError::InvalidFormat("truncated chunk data"));
        }
        let result = &self.bytes[self.cursor..end];
        self.cursor = end;
        Ok(result)
    }

    fn read_u8(&mut self) -> Result<u8, StorageError> {
        Ok(self.read_slice(1)?[0])
    }

    fn read_i8(&mut self) -> Result<i8, StorageError> {
        Ok(self.read_u8()? as i8)
    }

    fn read_u16(&mut self) -> Result<u16, StorageError> {
        Ok(u16::from_le_bytes(self.read_slice(2)?.try_into().unwrap()))
    }

    fn read_u32(&mut self) -> Result<u32, StorageError> {
        Ok(u32::from_le_bytes(self.read_slice(4)?.try_into().unwrap()))
    }

    fn read_i32(&mut self) -> Result<i32, StorageError> {
        Ok(i32::from_le_bytes(self.read_slice(4)?.try_into().unwrap()))
    }

    fn read_u64(&mut self) -> Result<u64, StorageError> {
        Ok(u64::from_le_bytes(self.read_slice(8)?.try_into().unwrap()))
    }

    fn is_empty(&self) -> bool {
        self.cursor == self.bytes.len()
    }
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for byte in bytes {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            let mask = 0u32.wrapping_sub(crc & 1);
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::BlockPos;
    use std::sync::atomic::AtomicU64;

    static TEST_SEQUENCE: AtomicU64 = AtomicU64::new(1);

    fn test_directory() -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "milkyway-world-storage-{}-{}",
            std::process::id(),
            TEST_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[tokio::test]
    async fn round_trips_chunk_columns_with_negative_coordinates() {
        let root = test_directory();
        let storage = WorldStorage::new(&root);
        let mut chunk = ChunkColumn::new(ChunkPos::new(-3, 7));
        chunk.set_block(15, -64, 0, BlockStateId(42)).unwrap();
        chunk.set_block(4, 12, 9, BlockStateId(99)).unwrap();

        storage.save_chunk(&chunk).await.unwrap();
        let loaded = storage.load_chunk(chunk.position()).await.unwrap().unwrap();
        assert_eq!(loaded, chunk);
        assert_eq!(loaded.get_block(15, -64, 0).unwrap(), BlockStateId(42));

        assert!(storage.delete_chunk(chunk.position()).await.unwrap());
        assert!(!storage.delete_chunk(chunk.position()).await.unwrap());
        assert!(storage
            .load_chunk(chunk.position())
            .await
            .unwrap()
            .is_none());
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn world_loads_and_saves_chunks_through_bounded_storage() {
        let root = test_directory();
        let storage = WorldStorage::new(&root);
        let source = super::super::World::new(super::super::WorldSettings::default()).unwrap();
        let position = ChunkPos::new(-2, 3);
        source
            .set_block(BlockPos::new(-17, -1, 49), BlockStateId(77))
            .await
            .unwrap();
        assert!(source.save_chunk(&storage, position).await.unwrap());

        let loaded_world =
            super::super::World::new(super::super::WorldSettings::default()).unwrap();
        let loaded = loaded_world.load_chunk(&storage, position).await.unwrap();
        assert_eq!(
            loaded.read().await.get_block(15, -1, 1).unwrap(),
            BlockStateId(77)
        );
        assert_eq!(loaded_world.chunk_count().await, 1);

        let missing = loaded_world
            .load_chunk(&storage, ChunkPos::new(9, 9))
            .await
            .unwrap();
        assert_eq!(missing.read().await.position(), ChunkPos::new(9, 9));
        assert_eq!(loaded_world.chunk_count().await, 2);
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn rejects_corrupted_chunk_checksums_and_wrong_file_positions() {
        let root = test_directory();
        let storage = WorldStorage::new(&root);
        let chunk = ChunkColumn::new(ChunkPos::new(1, 2));
        storage.save_chunk(&chunk).await.unwrap();

        let path = storage.chunk_path(chunk.position());
        let mut bytes = tokio::fs::read(&path).await.unwrap();
        bytes[8] ^= 0x01;
        tokio::fs::write(&path, &bytes).await.unwrap();
        assert!(matches!(
            storage.load_chunk(chunk.position()).await,
            Err(StorageError::InvalidFormat("chunk checksum mismatch"))
        ));

        tokio::fs::write(
            &storage.chunk_path(ChunkPos::new(2, 2)),
            encode_chunk(&chunk).unwrap(),
        )
        .await
        .unwrap();
        assert!(matches!(
            storage.load_chunk(ChunkPos::new(2, 2)).await,
            Err(StorageError::InvalidFormat(
                "chunk position does not match its file name"
            ))
        ));
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[tokio::test]
    async fn enforces_chunk_file_size_limits_before_reading_or_writing() {
        let root = test_directory();
        let storage = WorldStorage::with_max_chunk_bytes(&root, 64).unwrap();
        let mut chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        chunk.set_block(0, 0, 0, BlockStateId(1)).unwrap();
        assert!(matches!(
            storage.save_chunk(&chunk).await,
            Err(StorageError::ChunkTooLarge { limit: 64, .. })
        ));

        tokio::fs::write(storage.chunk_path(chunk.position()), vec![0; 65])
            .await
            .unwrap();
        assert!(matches!(
            storage.load_chunk(chunk.position()).await,
            Err(StorageError::FileTooLarge { limit: 64, .. })
        ));
        tokio::fs::remove_dir_all(root).await.unwrap();
    }

    #[test]
    fn rejects_invalid_chunk_file_limits() {
        let root = test_directory();
        assert!(WorldStorage::with_max_chunk_bytes(&root, 26).is_err());
        assert!(
            WorldStorage::with_max_chunk_bytes(&root, DEFAULT_MAX_CHUNK_FILE_BYTES + 1).is_err()
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
