use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;

use crate::{
    BlockPos, BlockStateId, ChunkColumn, ChunkPos, FlatGenerator, StorageError, TerrainError,
    WorldError, WorldSettings, WorldStorage,
};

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

    pub async fn is_chunk_loaded(&self, position: ChunkPos) -> bool {
        self.chunks.read().await.contains_key(&position)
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
