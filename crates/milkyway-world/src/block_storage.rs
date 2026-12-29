use std::collections::HashMap;

use crate::{BlockStateId, WorldError, MAX_BLOCK_PALETTE_ENTRIES, SUB_CHUNK_VOLUME};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockStorage {
    pub(super) palette: Vec<BlockStateId>,
    pub(super) palette_lookup: HashMap<BlockStateId, u16>,
    pub(super) bits_per_block: u8,
    pub(super) words: Vec<u64>,
    pub(super) non_air_blocks: usize,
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

    pub fn set_block(&mut self, index: usize, state: BlockStateId) -> Result<bool, WorldError> {
        if index >= SUB_CHUNK_VOLUME {
            return Err(WorldError::BlockIndexOutOfRange(index));
        }

        let previous_palette_index = read_packed(&self.words, self.bits_per_block, index) as usize;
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
    words[word_index] =
        (words[word_index] & !(first_mask << bit_offset)) | ((value & first_mask) << bit_offset);

    if first_bits < bits {
        let remaining_bits = bits - first_bits;
        let remaining_mask = (1u64 << remaining_bits) - 1;
        words[word_index + 1] =
            (words[word_index + 1] & !remaining_mask) | ((value >> first_bits) & remaining_mask);
    }
}
