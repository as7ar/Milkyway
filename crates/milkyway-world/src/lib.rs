use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use tokio::sync::RwLock;

pub const CHUNK_SIZE: i32 = 16;
pub const SUB_CHUNK_VOLUME: usize = 16 * 16 * 16;
pub const MAX_WORLD_NAME_BYTES: usize = 64;
pub const DEFAULT_MAX_LOADED_CHUNKS: usize = 4096;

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
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubChunk {
    section_y: i8,
    blocks: Box<[BlockStateId; SUB_CHUNK_VOLUME]>,
    non_air_blocks: usize,
}

impl SubChunk {
    pub fn new(section_y: i8) -> Self {
        Self {
            section_y,
            blocks: Box::new([BlockStateId::AIR; SUB_CHUNK_VOLUME]),
            non_air_blocks: 0,
        }
    }

    pub const fn section_y(&self) -> i8 {
        self.section_y
    }

    pub const fn non_air_blocks(&self) -> usize {
        self.non_air_blocks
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
        Ok(self.blocks[Self::index(local_x, local_y, local_z)?])
    }

    pub fn set_block(
        &mut self,
        local_x: u8,
        local_y: u8,
        local_z: u8,
        state: BlockStateId,
    ) -> Result<bool, WorldError> {
        let index = Self::index(local_x, local_y, local_z)?;
        let previous = self.blocks[index];
        if previous == state {
            return Ok(false);
        }

        if previous == BlockStateId::AIR && state != BlockStateId::AIR {
            self.non_air_blocks += 1;
        } else if previous != BlockStateId::AIR && state == BlockStateId::AIR {
            self.non_air_blocks -= 1;
        }
        self.blocks[index] = state;
        Ok(true)
    }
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
