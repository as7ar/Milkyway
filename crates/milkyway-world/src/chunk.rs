use std::collections::{BTreeMap, HashMap};

use crate::{
    BlockStateId, BlockStorage, ChunkPos, WorldError, MAX_BLOCK_PALETTE_ENTRIES,
    MAX_NETWORK_CHUNK_DATA_SIZE, MAX_NETWORK_SUB_CHUNK_BYTES, SUB_CHUNK_VOLUME,
};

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
    pub(super) section_y: i8,
    pub(super) blocks: BlockStorage,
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

        for (network_index, palette_slot) in indices.iter_mut().enumerate() {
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
            *palette_slot = palette_index;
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
        self.blocks
            .get_block(Self::index(local_x, local_y, local_z)?)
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
    pub(super) position: ChunkPos,
    pub(super) sections: BTreeMap<i8, SubChunk>,
    pub(super) revision: u64,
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
            return Err(ChunkSerializationError::RuntimeIdOutOfRange(
                biome_runtime_id,
            ));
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
                    Some(section) => {
                        data.extend_from_slice(&section.encode_network(&mut resolve_runtime_id)?)
                    }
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
            .map(|section| section.encode_network(&mut resolve_runtime_id))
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
