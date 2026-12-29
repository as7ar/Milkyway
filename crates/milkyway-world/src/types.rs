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
    PositionOutsideDimension { y: i32, min_y: i32, max_y: i32 },
    #[error("local chunk coordinates must be between 0 and 15")]
    InvalidLocalCoordinates,
    #[error("sub-chunk Y coordinate {0} cannot be represented")]
    SubChunkCoordinateOutOfRange(i32),
    #[error("block index {0} is outside the sub-chunk")]
    BlockIndexOutOfRange(usize),
    #[error("block palette reached its maximum of {MAX_BLOCK_PALETTE_ENTRIES} entries")]
    PaletteLimitExceeded,
}
