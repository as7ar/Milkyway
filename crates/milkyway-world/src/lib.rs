use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use tokio::sync::RwLock;

mod storage;
mod terrain;
pub use storage::{StorageError, WorldStorage};
pub use terrain::{FlatGenerator, FlatLayer, TerrainError, MAX_TERRAIN_LAYERS};

pub const CHUNK_SIZE: i32 = 16;
pub const SUB_CHUNK_VOLUME: usize = 16 * 16 * 16;
pub const MAX_WORLD_NAME_BYTES: usize = 64;
pub const DEFAULT_MAX_LOADED_CHUNKS: usize = 4096;
pub const MAX_BLOCK_PALETTE_ENTRIES: usize = SUB_CHUNK_VOLUME;
pub const MAX_NETWORK_SUB_CHUNK_BYTES: usize = 64 * 1024;
pub const MAX_NETWORK_CHUNK_DATA_SIZE: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockStateId(pub u32);

impl BlockStateId {
    pub const AIR: Self = Self(0);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    pub fn chunk_pos(self) -> ChunkPos {
        ChunkPos {
            x: self.x.div_euclid(CHUNK_SIZE),
            z: self.z.div_euclid(CHUNK_SIZE),
        }
    }

    pub fn local_x(self) -> u8 {
        self.x.rem_euclid(CHUNK_SIZE) as u8
    }

    pub fn local_z(self) -> u8 {
        self.z.rem_euclid(CHUNK_SIZE) as u8
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct ChunkPos {
    pub x: i32,
    pub z: i32,
}

impl ChunkPos {
    pub const fn new(x: i32, z: i32) -> Self {
        Self { x, z }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Dimension {
    Overworld,
    Nether,
    End,
}

impl Dimension {
    pub const fn min_y(self) -> i32 {
        match self {
            Self::Overworld => -64,
            Self::Nether | Self::End => 0,
        }
    }

    pub const fn max_y_exclusive(self) -> i32 {
        match self {
            Self::Overworld => 320,
            Self::Nether => 128,
            Self::End => 256,
        }
    }

    pub const fn contains_y(self, y: i32) -> bool {
        y >= self.min_y() && y < self.max_y_exclusive()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldSettings {
    pub name: String,
    pub seed: i64,
    pub dimension: Dimension,
    pub spawn: BlockPos,
    pub max_loaded_chunks: usize,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            name: "MilkyWay".to_owned(),
            seed: 0,
            dimension: Dimension::Overworld,
            spawn: BlockPos::new(0, 64, 0),
            max_loaded_chunks: DEFAULT_MAX_LOADED_CHUNKS,
        }
    }
}

impl WorldSettings {
    pub fn validate(&self) -> Result<(), WorldError> {
        if self.name.trim().is_empty() || self.name.len() > MAX_WORLD_NAME_BYTES {
            return Err(WorldError::InvalidWorldName);
        }
        if self.max_loaded_chunks == 0 {
            return Err(WorldError::InvalidChunkLimit);
        }
        if !self.dimension.contains_y(self.spawn.y) {
            return Err(WorldError::PositionOutsideDimension {
                y: self.spawn.y,
                min_y: self.dimension.min_y(),
                max_y: self.dimension.max_y_exclusive(),
            });
        }
        Ok(())
    }
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum WorldError {
    #[error("world name must contain 1 to 64 UTF-8 bytes")]
    InvalidWorldName,
    #[error("max_loaded_chunks must be greater than zero")]
    InvalidChunkLimit,
    #[error("loaded chunk limit of {limit} has been reached")]
    ChunkLimitExceeded { limit: usize },
    #[error("chunk {0:?} is already loaded")]
    ChunkAlreadyLoaded(ChunkPos),
    #[error("Y coordinate {y} is outside dimension range [{min_y}, {max_y})")]
    PositionOutsideDimension {
        y: i32,
        min_y: i32,
        max_y: i32,
    },
    #[error("local chunk coordinates must be between 0 and 15")]
    InvalidLocalCoordinates,
    #[error("sub-chunk Y coordinate {0} cannot be represented")]
    SubChunkCoordinateOutOfRange(i32),
    #[error("block index {0} is outside the sub-chunk")]
    BlockIndexOutOfRange(usize),
    #[error("block palette reached its maximum of {MAX_BLOCK_PALETTE_ENTRIES} entries")]
    PaletteLimitExceeded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockStorage {
    palette: Vec<BlockStateId>,
    palette_lookup: HashMap<BlockStateId, u16>,
    bits_per_block: u8,
    words: Vec<u64>,
    non_air_blocks: usize,
}

impl Default for BlockStorage {
    fn default() -> Self {
        Self::new()
    }
}

impl BlockStorage {
    pub fn new() -> Self {
        let mut palette_lookup = HashMap::new();
        palette_lookup.insert(BlockStateId::AIR, 0);
        Self {
            palette: vec![BlockStateId::AIR],
            palette_lookup,
            bits_per_block: 1,
            words: vec![0; packed_word_count(1)],
            non_air_blocks: 0,
        }
    }

    pub fn palette(&self) -> &[BlockStateId] {
        &self.palette
    }

    pub const fn bits_per_block(&self) -> u8 {
        self.bits_per_block
    }

    pub fn packed_words(&self) -> &[u64] {
        &self.words
    }

    pub const fn non_air_blocks(&self) -> usize {
        self.non_air_blocks
    }

    pub fn get_block(&self, index: usize) -> Result<BlockStateId, WorldError> {
        if index >= SUB_CHUNK_VOLUME {
            return Err(WorldError::BlockIndexOutOfRange(index));
        }
        let palette_index = read_packed(&self.words, self.bits_per_block, index) as usize;
        Ok(self.palette[palette_index])
    }

    pub fn set_block(
        &mut self,
        index: usize,
        state: BlockStateId,
    ) -> Result<bool, WorldError> {
        if index >= SUB_CHUNK_VOLUME {
            return Err(WorldError::BlockIndexOutOfRange(index));
        }

        let previous_palette_index =
            read_packed(&self.words, self.bits_per_block, index) as usize;
        let previous = self.palette[previous_palette_index];
        if previous == state {
            return Ok(false);
        }

        let palette_index = match self.palette_lookup.get(&state) {
            Some(index) => *index,
            None => {
                if self.palette.len() >= MAX_BLOCK_PALETTE_ENTRIES {
                    return Err(WorldError::PaletteLimitExceeded);
                }
                let index = self.palette.len() as u16;
                self.palette.push(state);
                self.palette_lookup.insert(state, index);
                let required_bits = bits_for_palette(self.palette.len());
                if required_bits > self.bits_per_block {
                    self.repack(required_bits);
                }
                index
            }
        };

        if previous == BlockStateId::AIR && state != BlockStateId::AIR {
            self.non_air_blocks += 1;
        } else if previous != BlockStateId::AIR && state == BlockStateId::AIR {
            self.non_air_blocks -= 1;
        }
        write_packed(
            &mut self.words,
            self.bits_per_block,
            index,
            u64::from(palette_index),
        );
        Ok(true)
    }

    fn repack(&mut self, new_bits: u8) {
        let old_words = std::mem::take(&mut self.words);
        let old_bits = self.bits_per_block;
        let mut words = vec![0; packed_word_count(new_bits)];
        for index in 0..SUB_CHUNK_VOLUME {
            let palette_index = read_packed(&old_words, old_bits, index);
            write_packed(&mut words, new_bits, index, palette_index);
        }
        self.words = words;
        self.bits_per_block = new_bits;
    }
}

fn bits_for_palette(palette_len: usize) -> u8 {
    if palette_len <= 1 {
        return 1;
    }
    (usize::BITS - (palette_len - 1).leading_zeros()) as u8
}

fn packed_word_count(bits_per_block: u8) -> usize {
    (SUB_CHUNK_VOLUME * usize::from(bits_per_block)).div_ceil(64)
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

fn write_packed(words: &mut [u64], bits_per_block: u8, index: usize, value: u64) {
    let bits = usize::from(bits_per_block);
    let bit_index = index * bits;
    let word_index = bit_index / 64;
    let bit_offset = bit_index % 64;
    let first_bits = bits.min(64 - bit_offset);
    let first_mask = (1u64 << first_bits) - 1;
    words[word_index] = (words[word_index] & !(first_mask << bit_offset))
        | ((value & first_mask) << bit_offset);

    if first_bits < bits {
        let remaining_bits = bits - first_bits;
        let remaining_mask = (1u64 << remaining_bits) - 1;
        words[word_index + 1] =
            (words[word_index + 1] & !remaining_mask) | ((value >> first_bits) & remaining_mask);
    }
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum ChunkSerializationError {
    #[error("block state {0:?} has no runtime ID for this protocol")]
    MissingRuntimeId(BlockStateId),
    #[error("sub-chunk serialization exceeded its size limit")]
    SizeLimitExceeded,
    #[error("block runtime ID {0} cannot be encoded as a signed Bedrock varint")]
    RuntimeIdOutOfRange(u32),
    #[error("chunk sub-chunk range is invalid or exceeds the supported limit")]
    InvalidSubChunkRange,
    #[error("sub-chunk Y coordinate {0} is outside the requested chunk range")]
    SubChunkOutsideRange(i8),
    #[error(transparent)]
    World(#[from] WorldError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChunk {
    section_y: i8,
    blocks: BlockStorage,
}

impl SubChunk {
    pub fn new(section_y: i8) -> Self {
        Self {
            section_y,
            blocks: BlockStorage::new(),
        }
    }

    pub const fn section_y(&self) -> i8 {
        self.section_y
    }

    pub const fn non_air_blocks(&self) -> usize {
        self.blocks.non_air_blocks()
    }

    pub fn encode_network<F>(
        &self,
        mut resolve_runtime_id: F,
    ) -> Result<Vec<u8>, ChunkSerializationError>
    where
        F: FnMut(BlockStateId) -> Option<u32>,
    {
        if self.non_air_blocks() == 0 {
            return Ok(vec![9, 0, self.section_y as u8]);
        }

        let mut palette = vec![BlockStateId::AIR];
        let mut palette_lookup = HashMap::new();
        palette_lookup.insert(BlockStateId::AIR, 0u16);
        let mut indices = vec![0u16; SUB_CHUNK_VOLUME];

        for network_index in 0..SUB_CHUNK_VOLUME {
            let local_x = (network_index / 256) as u8;
            let local_z = ((network_index / 16) % 16) as u8;
            let local_y = (network_index % 16) as u8;
            let internal_index = Self::index(local_x, local_y, local_z)?;
            let state = self.blocks.get_block(internal_index)?;
            let palette_index = match palette_lookup.get(&state) {
                Some(index) => *index,
                None => {
                    if palette.len() >= MAX_BLOCK_PALETTE_ENTRIES {
                        return Err(ChunkSerializationError::SizeLimitExceeded);
                    }
                    let index = palette.len() as u16;
                    palette.push(state);
                    palette_lookup.insert(state, index);
                    index
                }
            };
            indices[network_index] = palette_index;
        }

        let mut runtime_palette = Vec::with_capacity(palette.len());
        for state in palette {
            let runtime_id = resolve_runtime_id(state)
                .ok_or(ChunkSerializationError::MissingRuntimeId(state))?;
            let runtime_id = i32::try_from(runtime_id)
                .map_err(|_| ChunkSerializationError::RuntimeIdOutOfRange(runtime_id))?;
            runtime_palette.push(runtime_id);
        }

        let bits_per_index = network_bits_for_palette(runtime_palette.len());
        let mut output = Vec::with_capacity(1024);
        output.push(9);
        output.push(1);
        output.push(self.section_y as u8);
        output.push((bits_per_index << 1) | 1);

        if bits_per_index != 0 {
            let entries_per_word = 32 / usize::from(bits_per_index);
            let word_count = SUB_CHUNK_VOLUME.div_ceil(entries_per_word);
            for word_index in 0..word_count {
                let mut word = 0u32;
                for entry in 0..entries_per_word {
                    let index = word_index * entries_per_word + entry;
                    if index >= SUB_CHUNK_VOLUME {
                        break;
                    }
                    let shift = entry * usize::from(bits_per_index);
                    word |= u32::from(indices[index]) << shift;
                }
                output.extend_from_slice(&word.to_le_bytes());
            }
            write_var_i32(&mut output, runtime_palette.len() as i32);
        }

        for runtime_id in runtime_palette {
            write_var_i32(&mut output, runtime_id);
        }

        if output.len() > MAX_NETWORK_SUB_CHUNK_BYTES {
            return Err(ChunkSerializationError::SizeLimitExceeded);
        }
        Ok(output)
    }

    pub fn block_storage(&self) -> &BlockStorage {
        &self.blocks
    }

    fn index(local_x: u8, local_y: u8, local_z: u8) -> Result<usize, WorldError> {
        if local_x >= 16 || local_y >= 16 || local_z >= 16 {
            return Err(WorldError::InvalidLocalCoordinates);
        }
        Ok(usize::from(local_y) * 256 + usize::from(local_z) * 16 + usize::from(local_x))
    }

    pub fn get_block(
        &self,
        local_x: u8,
        local_y: u8,
        local_z: u8,
    ) -> Result<BlockStateId, WorldError> {
        self.blocks.get_block(Self::index(local_x, local_y, local_z)?)
    }

    pub fn set_block(
        &mut self,
        local_x: u8,
        local_y: u8,
        local_z: u8,
        state: BlockStateId,
    ) -> Result<bool, WorldError> {
        self.blocks
            .set_block(Self::index(local_x, local_y, local_z)?, state)
    }
}

fn network_bits_for_palette(palette_len: usize) -> u8 {
    match palette_len {
        0..=1 => 0,
        2..=2 => 1,
        3..=4 => 2,
        5..=8 => 3,
        9..=16 => 4,
        17..=32 => 5,
        33..=64 => 6,
        65..=256 => 8,
        _ => 16,
    }
}

fn write_var_i32(output: &mut Vec<u8>, value: i32) {
    let mut encoded = (value as u32) << 1;
    if value < 0 {
        encoded = !encoded;
    }
    while encoded >= 0x80 {
        output.push((encoded as u8) | 0x80);
        encoded >>= 7;
    }
    output.push(encoded as u8);
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EncodedChunk {
    pub sub_chunk_count: u32,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkColumn {
    position: ChunkPos,
    sections: BTreeMap<i8, SubChunk>,
    revision: u64,
}

impl ChunkColumn {
    pub fn new(position: ChunkPos) -> Self {
        Self {
            position,
            sections: BTreeMap::new(),
            revision: 0,
        }
    }

    pub const fn position(&self) -> ChunkPos {
        self.position
    }

    pub const fn revision(&self) -> u64 {
        self.revision
    }

    pub fn encode_network_payload<F>(
        &self,
        min_section_y: i8,
        max_section_y_exclusive: i8,
        biome_runtime_id: u32,
        mut resolve_runtime_id: F,
    ) -> Result<EncodedChunk, ChunkSerializationError>
    where
        F: FnMut(BlockStateId) -> Option<u32>,
    {
        let section_count = i16::from(max_section_y_exclusive) - i16::from(min_section_y);
        if section_count <= 0 || section_count > 64 {
            return Err(ChunkSerializationError::InvalidSubChunkRange);
        }
        if i32::try_from(biome_runtime_id).is_err() {
            return Err(ChunkSerializationError::RuntimeIdOutOfRange(biome_runtime_id));
        }
        for section_y in self.sections.keys() {
            if *section_y < min_section_y || *section_y >= max_section_y_exclusive {
                return Err(ChunkSerializationError::SubChunkOutsideRange(*section_y));
            }
        }

        let highest_filled = self
            .sections
            .iter()
            .filter(|(_, section)| section.non_air_blocks() > 0)
            .map(|(section_y, _)| *section_y)
            .max();
        let sub_chunk_count = highest_filled
            .map(|highest| (i16::from(highest) - i16::from(min_section_y) + 1) as u32)
            .unwrap_or(0);

        let mut data = Vec::with_capacity(1024);
        if let Some(highest) = highest_filled {
            for section_y in min_section_y..=highest {
                match self.sections.get(&section_y) {
                    Some(section) => data.extend_from_slice(
                        &section.encode_network(|state| resolve_runtime_id(state))?,
                    ),
                    None => data.extend_from_slice(&[9, 0, section_y as u8]),
                }
            }
        }

        for index in 0..section_count {
            if index == 0 {
                data.push(1);
                write_var_i32(&mut data, biome_runtime_id as i32);
            } else {
                data.push(0xFF);
            }
        }
        write_var_i32(&mut data, 0);
        write_var_i32(&mut data, 0);

        if data.len() > MAX_NETWORK_CHUNK_DATA_SIZE {
            return Err(ChunkSerializationError::SizeLimitExceeded);
        }
        Ok(EncodedChunk {
            sub_chunk_count,
            data,
        })
    }

    pub fn encode_network_subchunks<F>(
        &self,
        mut resolve_runtime_id: F,
    ) -> Result<Vec<Vec<u8>>, ChunkSerializationError>
    where
        F: FnMut(BlockStateId) -> Option<u32>,
    {
        self.sections
            .values()
            .map(|section| section.encode_network(|state| resolve_runtime_id(state)))
            .collect()
    }

    pub fn sections(&self) -> impl Iterator<Item = &SubChunk> {
        self.sections.values()
    }

    pub fn get_block(&self, local_x: u8, y: i32, local_z: u8) -> Result<BlockStateId, WorldError> {
        if local_x >= 16 || local_z >= 16 {
            return Err(WorldError::InvalidLocalCoordinates);
        }
        let section_y = y.div_euclid(16);
        let section_y = i8::try_from(section_y)
            .map_err(|_| WorldError::SubChunkCoordinateOutOfRange(section_y))?;
        let local_y = y.rem_euclid(16) as u8;
        match self.sections.get(&section_y) {
            Some(section) => section.get_block(local_x, local_y, local_z),
            None => Ok(BlockStateId::AIR),
        }
    }

    pub fn set_block(
        &mut self,
        local_x: u8,
        y: i32,
        local_z: u8,
        state: BlockStateId,
    ) -> Result<bool, WorldError> {
        if local_x >= 16 || local_z >= 16 {
            return Err(WorldError::InvalidLocalCoordinates);
        }
        let section_y = y.div_euclid(16);
        let section_y = i8::try_from(section_y)
            .map_err(|_| WorldError::SubChunkCoordinateOutOfRange(section_y))?;
        let local_y = y.rem_euclid(16) as u8;

        if state == BlockStateId::AIR && !self.sections.contains_key(&section_y) {
            return Ok(false);
        }

        let section = self
            .sections
            .entry(section_y)
            .or_insert_with(|| SubChunk::new(section_y));
        let changed = section.set_block(local_x, local_y, local_z, state)?;
        if !changed {
            return Ok(false);
        }

        if self
            .sections
            .get(&section_y)
            .is_some_and(|section| section.non_air_blocks() == 0)
        {
            self.sections.remove(&section_y);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(true)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum WorldGenerationError {
    #[error(transparent)]
    World(#[from] WorldError),
    #[error(transparent)]
    Terrain(#[from] TerrainError),
}

#[derive(Debug, thiserror::Error)]
pub enum WorldLoadError {
    #[error(transparent)]
    World(#[from] WorldError),
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[derive(Debug, Clone)]
pub struct World {
    settings: Arc<WorldSettings>,
    chunks: Arc<RwLock<HashMap<ChunkPos, Arc<RwLock<ChunkColumn>>>>>,
}

impl World {
    pub fn new(settings: WorldSettings) -> Result<Self, WorldError> {
        settings.validate()?;
        Ok(Self {
            settings: Arc::new(settings),
            chunks: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }

    pub async fn insert_chunk(
        &self,
        chunk: ChunkColumn,
    ) -> Result<Arc<RwLock<ChunkColumn>>, WorldError> {
        let position = chunk.position();
        let mut chunks = self.chunks.write().await;
        if chunks.contains_key(&position) {
            return Err(WorldError::ChunkAlreadyLoaded(position));
        }
        if chunks.len() >= self.settings.max_loaded_chunks {
            return Err(WorldError::ChunkLimitExceeded {
                limit: self.settings.max_loaded_chunks,
            });
        }
        let chunk = Arc::new(RwLock::new(chunk));
        chunks.insert(position, chunk.clone());
        Ok(chunk)
    }

    pub async fn chunk_count(&self) -> usize {
        self.chunks.read().await.len()
    }

    pub async fn get_chunk(&self, position: ChunkPos) -> Option<Arc<RwLock<ChunkColumn>>> {
        self.chunks.read().await.get(&position).cloned()
    }

    pub async fn load_or_create_chunk(
        &self,
        position: ChunkPos,
    ) -> Result<Arc<RwLock<ChunkColumn>>, WorldError> {
        if let Some(chunk) = self.get_chunk(position).await {
            return Ok(chunk);
        }

        let mut chunks = self.chunks.write().await;
        if let Some(chunk) = chunks.get(&position) {
            return Ok(chunk.clone());
        }
        if chunks.len() >= self.settings.max_loaded_chunks {
            return Err(WorldError::ChunkLimitExceeded {
                limit: self.settings.max_loaded_chunks,
            });
        }

        let chunk = Arc::new(RwLock::new(ChunkColumn::new(position)));
        chunks.insert(position, chunk.clone());
        Ok(chunk)
    }

    pub async fn generate_chunk(
        &self,
        generator: &FlatGenerator,
        position: ChunkPos,
    ) -> Result<Arc<RwLock<ChunkColumn>>, WorldGenerationError> {
        if let Some(chunk) = self.get_chunk(position).await {
            return Ok(chunk);
        }
        if generator.dimension() != self.settings.dimension {
            return Err(TerrainError::DimensionMismatch {
                expected: self.settings.dimension,
                actual: generator.dimension(),
            }
            .into());
        }

        let generated = generator.generate_chunk(position)?;
        match self.insert_chunk(generated).await {
            Ok(chunk) => Ok(chunk),
            Err(WorldError::ChunkAlreadyLoaded(_)) => self
                .get_chunk(position)
                .await
                .ok_or(WorldError::ChunkAlreadyLoaded(position).into()),
            Err(error) => Err(error.into()),
        }
    }

    pub async fn load_chunk(
        &self,
        storage: &WorldStorage,
        position: ChunkPos,
    ) -> Result<Arc<RwLock<ChunkColumn>>, WorldLoadError> {
        if let Some(chunk) = self.get_chunk(position).await {
            return Ok(chunk);
        }

        let loaded = storage.load_chunk(position).await?;
        let chunk = Arc::new(RwLock::new(
            loaded.unwrap_or_else(|| ChunkColumn::new(position)),
        ));
        let mut chunks = self.chunks.write().await;
        if let Some(existing) = chunks.get(&position) {
            return Ok(existing.clone());
        }
        if chunks.len() >= self.settings.max_loaded_chunks {
            return Err(WorldError::ChunkLimitExceeded {
                limit: self.settings.max_loaded_chunks,
            }
            .into());
        }
        chunks.insert(position, chunk.clone());
        Ok(chunk)
    }

    pub async fn save_chunk(
        &self,
        storage: &WorldStorage,
        position: ChunkPos,
    ) -> Result<bool, StorageError> {
        let Some(chunk) = self.get_chunk(position).await else {
            return Ok(false);
        };
        let snapshot = chunk.read().await.clone();
        storage.save_chunk(&snapshot).await?;
        Ok(true)
    }

    pub async fn get_block(&self, position: BlockPos) -> Result<BlockStateId, WorldError> {
        self.validate_position(position)?;
        let chunk_position = position.chunk_pos();
        let Some(chunk) = self.get_chunk(chunk_position).await else {
            return Ok(BlockStateId::AIR);
        };
        let chunk = chunk.read().await;
        chunk.get_block(position.local_x(), position.y, position.local_z())
    }

    pub async fn set_block(
        &self,
        position: BlockPos,
        state: BlockStateId,
    ) -> Result<bool, WorldError> {
        self.validate_position(position)?;
        let chunk_position = position.chunk_pos();
        let chunk = match self.get_chunk(chunk_position).await {
            Some(chunk) => chunk,
            None if state == BlockStateId::AIR => return Ok(false),
            None => self.load_or_create_chunk(chunk_position).await?,
        };
        let mut chunk = chunk.write().await;
        chunk.set_block(position.local_x(), position.y, position.local_z(), state)
    }

    fn validate_position(&self, position: BlockPos) -> Result<(), WorldError> {
        if !self.settings.dimension.contains_y(position.y) {
            return Err(WorldError::PositionOutsideDimension {
                y: position.y,
                min_y: self.settings.dimension.min_y(),
                max_y: self.settings.dimension.max_y_exclusive(),
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_empty_chunk_biomes_and_empty_payload_sections() {
        let chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        let encoded = chunk
            .encode_network_payload(-4, 20, 0, |state| {
                (state == BlockStateId::AIR).then_some(0)
            })
            .unwrap();
        assert_eq!(encoded.sub_chunk_count, 0);
        assert_eq!(encoded.data, {
            let mut expected = vec![1, 0];
            expected.extend(std::iter::repeat_n(0xFF, 23));
            expected.extend([0, 0]);
            expected
        });
    }

    #[test]
    fn encodes_sparse_sub_chunks_before_biomes_and_empty_entity_arrays() {
        let mut chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        chunk.set_block(1, 0, 3, BlockStateId(42)).unwrap();
        let encoded = chunk
            .encode_network_payload(-4, 20, 0, |state| match state {
                BlockStateId::AIR => Some(0),
                BlockStateId(42) => Some(99),
                _ => None,
            })
            .unwrap();
        assert_eq!(encoded.sub_chunk_count, 5);
        assert_eq!(&encoded.data[..12], &[9, 0, 0xFC, 9, 0, 0xFD, 9, 0, 0xFE, 9, 0, 0xFF]);
        assert_eq!(&encoded.data[12..16], &[9, 1, 0, 3]);
        assert_eq!(&encoded.data[encoded.data.len() - 25..encoded.data.len() - 2], &{
            let mut biomes = vec![1, 0];
            biomes.extend(std::iter::repeat_n(0xFF, 23));
            biomes
        });
        assert_eq!(&encoded.data[encoded.data.len() - 2..], &[0, 0]);
    }

    #[test]
    fn encodes_air_sub_chunks_using_the_uniform_runtime_palette() {
        let sub_chunk = SubChunk::new(-4);
        let bytes = sub_chunk
            .encode_network(|state| (state == BlockStateId::AIR).then_some(0))
            .unwrap();
        assert_eq!(bytes, vec![9, 1, 0xFC, 1, 0]);
    }

    #[test]
    fn encodes_runtime_palette_words_in_bedrock_xzy_order() {
        let mut sub_chunk = SubChunk::new(0);
        sub_chunk.set_block(1, 2, 3, BlockStateId(42)).unwrap();
        let bytes = sub_chunk
            .encode_network(|state| match state {
                BlockStateId::AIR => Some(0),
                BlockStateId(42) => Some(99),
                _ => None,
            })
            .unwrap();

        assert_eq!(&bytes[..4], &[9, 1, 0, 3]);
        let word_offset = 4 + 9 * 4;
        let word = u32::from_le_bytes(bytes[word_offset..word_offset + 4].try_into().unwrap());
        assert_eq!(word, 1 << 18);
        assert_eq!(bytes.len(), 520);
        assert_eq!(&bytes[516..], &[4, 0, 0xC6, 0x01]);
    }

    #[test]
    fn rejects_unmapped_runtime_block_states() {
        let mut sub_chunk = SubChunk::new(0);
        sub_chunk.set_block(0, 0, 0, BlockStateId(1234)).unwrap();
        assert_eq!(
            sub_chunk.encode_network(|state| {
                (state == BlockStateId::AIR).then_some(0)
            }),
            Err(ChunkSerializationError::MissingRuntimeId(BlockStateId(1234)))
        );
    }

    #[test]
    fn block_palette_repacking_preserves_entries_across_word_boundaries() {
        let mut storage = BlockStorage::new();
        assert!(storage.set_block(63, BlockStateId(1)).unwrap());
        assert_eq!(storage.bits_per_block(), 1);
        assert!(storage.set_block(64, BlockStateId(2)).unwrap());
        assert_eq!(storage.bits_per_block(), 2);
        assert_eq!(storage.palette().len(), 3);
        assert_eq!(storage.get_block(63).unwrap(), BlockStateId(1));
        assert_eq!(storage.get_block(64).unwrap(), BlockStateId(2));
        assert_eq!(storage.get_block(65).unwrap(), BlockStateId::AIR);
        assert_eq!(storage.non_air_blocks(), 2);
    }

    #[test]
    fn block_palette_rejects_out_of_range_indices_and_caps_unique_states() {
        let mut storage = BlockStorage::new();
        assert_eq!(
            storage.get_block(SUB_CHUNK_VOLUME),
            Err(WorldError::BlockIndexOutOfRange(SUB_CHUNK_VOLUME))
        );

        for index in 0..(MAX_BLOCK_PALETTE_ENTRIES - 1) {
            storage
                .set_block(index, BlockStateId(index as u32 + 1))
                .unwrap();
        }
        assert_eq!(storage.palette().len(), MAX_BLOCK_PALETTE_ENTRIES);
        assert!(matches!(
            storage.set_block(0, BlockStateId(u32::MAX)),
            Err(WorldError::PaletteLimitExceeded)
        ));
    }

    #[test]
    fn maps_negative_block_coordinates_to_the_correct_chunk_and_local_position() {
        let position = BlockPos::new(-17, -1, -1);
        assert_eq!(position.chunk_pos(), ChunkPos::new(-2, -1));
        assert_eq!(position.local_x(), 15);
        assert_eq!(position.local_z(), 15);
    }

    #[test]
    fn maps_negative_y_coordinates_to_the_correct_sub_chunk() {
        let mut chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        assert!(chunk
            .set_block(1, -1, 2, BlockStateId(42))
            .unwrap());
        assert_eq!(chunk.sections().next().unwrap().section_y(), -1);
        assert_eq!(chunk.get_block(1, -1, 2).unwrap(), BlockStateId(42));
        assert_eq!(chunk.get_block(1, 0, 2).unwrap(), BlockStateId::AIR);
    }

    #[test]
    fn removes_empty_sub_chunks_and_tracks_revisions() {
        let mut chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        assert!(!chunk.set_block(0, 0, 0, BlockStateId::AIR).unwrap());
        assert!(chunk.set_block(0, 0, 0, BlockStateId(1)).unwrap());
        assert_eq!(chunk.revision(), 1);
        assert_eq!(chunk.sections().count(), 1);
        assert!(chunk.set_block(0, 0, 0, BlockStateId::AIR).unwrap());
        assert_eq!(chunk.revision(), 2);
        assert_eq!(chunk.sections().count(), 0);
    }

    #[tokio::test]
    async fn world_validates_dimension_bounds_and_stores_blocks_concurrently() {
        let world = World::new(WorldSettings::default()).unwrap();
        assert_eq!(
            world.get_block(BlockPos::new(0, -65, 0)).await,
            Err(WorldError::PositionOutsideDimension {
                y: -65,
                min_y: -64,
                max_y: 320,
            })
        );

        let positions = [
            BlockPos::new(-1, -64, -1),
            BlockPos::new(0, 0, 0),
            BlockPos::new(16, 319, 16),
        ];
        let mut tasks = Vec::new();
        for (index, position) in positions.into_iter().enumerate() {
            let world = world.clone();
            tasks.push(tokio::spawn(async move {
                world.set_block(position, BlockStateId(index as u32 + 1)).await.unwrap();
            }));
        }
        for task in tasks {
            task.await.unwrap();
        }

        assert_eq!(world.chunk_count().await, 3);
        assert_eq!(
            world.get_block(BlockPos::new(-1, -64, -1)).await.unwrap(),
            BlockStateId(1)
        );
        assert_eq!(
            world.get_block(BlockPos::new(0, 0, 0)).await.unwrap(),
            BlockStateId(2)
        );
        assert_eq!(
            world.get_block(BlockPos::new(16, 319, 16)).await.unwrap(),
            BlockStateId(3)
        );
    }

    #[tokio::test]
    async fn world_does_not_allocate_air_chunks_and_enforces_loaded_chunk_limit() {
        let mut settings = WorldSettings::default();
        settings.max_loaded_chunks = 1;
        let world = World::new(settings).unwrap();

        assert!(!world
            .set_block(BlockPos::new(0, 64, 0), BlockStateId::AIR)
            .await
            .unwrap());
        assert_eq!(world.chunk_count().await, 0);

        world
            .set_block(BlockPos::new(0, 64, 0), BlockStateId(1))
            .await
            .unwrap();
        assert_eq!(world.chunk_count().await, 1);

        assert_eq!(
            world
                .set_block(BlockPos::new(16, 64, 0), BlockStateId(1))
                .await,
            Err(WorldError::ChunkLimitExceeded { limit: 1 })
        );
        assert_eq!(world.chunk_count().await, 1);
    }

    #[tokio::test]
    async fn world_generates_and_registers_chunks_idempotently() {
        let world = World::new(WorldSettings::default()).unwrap();
        let generator = FlatGenerator::new(
            Dimension::Overworld,
            vec![FlatLayer {
                min_y: 0,
                max_y_exclusive: 1,
                block_state: BlockStateId(7),
            }],
        )
        .unwrap();
        let position = ChunkPos::new(-1, 2);

        let first = world.generate_chunk(&generator, position).await.unwrap();
        let second = world.generate_chunk(&generator, position).await.unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(world.chunk_count().await, 1);
        assert_eq!(
            first.read().await.get_block(0, 0, 0).unwrap(),
            BlockStateId(7)
        );

        let wrong_dimension = FlatGenerator::new(
            Dimension::Nether,
            vec![FlatLayer {
                min_y: 0,
                max_y_exclusive: 1,
                block_state: BlockStateId(1),
            }],
        )
        .unwrap();
        assert!(matches!(
            world.generate_chunk(&wrong_dimension, ChunkPos::new(3, 3)).await,
            Err(WorldGenerationError::Terrain(TerrainError::DimensionMismatch { .. }))
        ));
    }

    #[test]
    fn rejects_invalid_world_settings() {
        let mut settings = WorldSettings::default();
        settings.name.clear();
        assert_eq!(settings.validate(), Err(WorldError::InvalidWorldName));

        settings.name = "Valid".to_owned();
        settings.spawn.y = 320;
        assert!(matches!(
            settings.validate(),
            Err(WorldError::PositionOutsideDimension { .. })
        ));
    }
}
