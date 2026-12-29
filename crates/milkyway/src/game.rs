use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use milkyway_protocol::bedrock::LevelChunkPacket;
use milkyway_entity::{
    Entity, EntityError, EntityId, EntityKind, EntityRegistry, EntityRuntimeId, Transform, Vec3,
};
use milkyway_world::{
    BlockStateId, ChunkPos, FlatGenerator, FlatLayer, World, WorldError, WorldGenerationError,
    WorldSettings,
};
use tokio::sync::RwLock;

const PLAYER_ENTITY_KIND: EntityKind = EntityKind(1);
const DEFAULT_MAX_ENTITIES: usize = 16_384;

#[derive(Debug, thiserror::Error)]
pub enum GameWorldError {
    #[error(transparent)]
    World(#[from] WorldError),
    #[error(transparent)]
    Generation(#[from] WorldGenerationError),
    #[error(transparent)]
    Entity(#[from] EntityError),
    #[error("player {0} already has an entity in this world")]
    PlayerAlreadySpawned(String),
    #[error("player {0} does not have an entity in this world")]
    PlayerNotSpawned(String),
    #[error("player XUID must not be empty")]
    InvalidPlayerIdentity,
    #[error(transparent)]
    ChunkSerialization(#[from] milkyway_world::ChunkSerializationError),
}

#[derive(Debug)]
pub struct GameWorld {
    world: World,
    generator: FlatGenerator,
    entities: Arc<RwLock<EntityRegistry>>,
    players: Arc<RwLock<HashMap<String, EntityId>>>,
    next_entity_id: AtomicU64,
}

impl GameWorld {
    pub fn new(settings: WorldSettings) -> Result<Self, GameWorldError> {
        let generator = FlatGenerator::new(
            settings.dimension,
            vec![FlatLayer {
                min_y: settings.dimension.min_y(),
                max_y_exclusive: settings.spawn.y,
                block_state: BlockStateId(1),
            }],
        )
        .or_else(|error| {
            if settings.spawn.y == settings.dimension.min_y() {
                FlatGenerator::new(settings.dimension, Vec::new())
            } else {
                Err(error)
            }
        })?;

        Ok(Self {
            world: World::new(settings)?,
            generator,
            entities: Arc::new(RwLock::new(EntityRegistry::new(DEFAULT_MAX_ENTITIES)?)),
            players: Arc::new(RwLock::new(HashMap::new())),
            next_entity_id: AtomicU64::new(1),
        })
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub async fn spawn_player(&self, xuid: &str) -> Result<EntityId, GameWorldError> {
        if xuid.is_empty() {
            return Err(GameWorldError::InvalidPlayerIdentity);
        }
        if self.players.read().await.contains_key(xuid) {
            return Err(GameWorldError::PlayerAlreadySpawned(xuid.to_owned()));
        }

        let spawn = self.world.settings().spawn;
        let chunk_position = spawn.chunk_pos();
        self.world
            .generate_chunk(&self.generator, chunk_position)
            .await?;

        let id = self
            .next_entity_id
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
                current.checked_add(1)
            })
            .map_err(|_| EntityError::EntityLimitExceeded {
                limit: DEFAULT_MAX_ENTITIES,
            })?;

        let entity_id = EntityId(id);
        let entity = Entity::new(
            entity_id,
            EntityRuntimeId(id),
            PLAYER_ENTITY_KIND,
            Transform::at(Vec3::new(
                spawn.x as f32 + 0.5,
                spawn.y as f32,
                spawn.z as f32 + 0.5,
            )),
        )?;

        let mut entities = self.entities.write().await;
        let mut players = self.players.write().await;
        if players.contains_key(xuid) {
            return Err(GameWorldError::PlayerAlreadySpawned(xuid.to_owned()));
        }
        entities.insert(entity)?;
        players.insert(xuid.to_owned(), entity_id);
        Ok(entity_id)
    }

    pub async fn remove_player(&self, xuid: &str) -> Result<EntityId, GameWorldError> {
        let mut entities = self.entities.write().await;
        let mut players = self.players.write().await;
        let entity_id = players
            .remove(xuid)
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?;
        entities.remove(entity_id);
        Ok(entity_id)
    }

    pub async fn player_entity(&self, xuid: &str) -> Option<Entity> {
        let players = self.players.read().await;
        let entity_id = *players.get(xuid)?;
        drop(players);
        self.entities.read().await.get(entity_id).cloned()
    }

    pub async fn player_count(&self) -> usize {
        self.players.read().await.len()
    }

    pub async fn entity_count(&self) -> usize {
        self.entities.read().await.len()
    }

    pub async fn spawn_chunk_packet(&self) -> Result<LevelChunkPacket, GameWorldError> {
        let position = self.ensure_spawn_chunk().await?;
        let chunk = self
            .world
            .get_chunk(position)
            .await
            .ok_or(WorldError::ChunkAlreadyLoaded(position))?;
        let chunk = chunk.read().await;
        let dimension = self.world.settings().dimension;
        let min_section_y = i8::try_from(dimension.min_y().div_euclid(16))
            .map_err(|_| WorldError::SubChunkCoordinateOutOfRange(dimension.min_y()))?;
        let max_section_y = i8::try_from(dimension.max_y_exclusive().div_euclid(16))
            .map_err(|_| WorldError::SubChunkCoordinateOutOfRange(dimension.max_y_exclusive()))?;
        let encoded = chunk.encode_network_payload(
            min_section_y,
            max_section_y,
            0,
            |state| match state {
                BlockStateId::AIR => Some(0),
                BlockStateId(1) => Some(1),
                _ => None,
            },
        )?;
        Ok(LevelChunkPacket {
            chunk_x: position.x,
            chunk_z: position.z,
            dimension: match dimension {
                milkyway_world::Dimension::Overworld => 0,
                milkyway_world::Dimension::Nether => 1,
                milkyway_world::Dimension::End => 2,
            },
            sub_chunk_count: encoded.sub_chunk_count,
            serialized_chunk_data: encoded.data,
            client_biome_update: true,
            ..LevelChunkPacket::default()
        })
    }

    pub async fn ensure_spawn_chunk(&self) -> Result<ChunkPos, GameWorldError> {
        let position = self.world.settings().spawn.chunk_pos();
        self.world.generate_chunk(&self.generator, position).await?;
        Ok(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use milkyway_world::{BlockPos, Dimension};

    fn game_world() -> GameWorld {
        GameWorld::new(WorldSettings {
            name: "test".to_owned(),
            seed: 42,
            dimension: Dimension::Overworld,
            spawn: BlockPos::new(0, 64, 0),
            max_loaded_chunks: 8,
        })
        .unwrap()
    }

    #[tokio::test]
    async fn spawns_player_into_generated_world_and_removes_entity() {
        let world = game_world();
        let id = world.spawn_player("xuid-1").await.unwrap();

        let player = world.player_entity("xuid-1").await.unwrap();
        assert_eq!(player.id(), id);
        assert_eq!(player.runtime_id(), EntityRuntimeId(id.0));
        assert_eq!(player.transform().position, Vec3::new(0.5, 64.0, 0.5));
        assert_eq!(player.lifecycle(), milkyway_entity::EntityLifecycle::Spawned);
        assert_eq!(world.player_count().await, 1);
        assert_eq!(world.entity_count().await, 1);
        assert_eq!(world.world().chunk_count().await, 1);

        assert_eq!(world.remove_player("xuid-1").await.unwrap(), id);
        assert_eq!(world.player_count().await, 0);
        assert_eq!(world.entity_count().await, 0);
    }

    #[tokio::test]
    async fn serializes_generated_spawn_chunk_for_bedrock() {
        let world = game_world();
        let packet = world.spawn_chunk_packet().await.unwrap();

        assert_eq!(packet.chunk_x, 0);
        assert_eq!(packet.chunk_z, 0);
        assert_eq!(packet.dimension, 0);
        assert_eq!(packet.sub_chunk_count, 8);
        assert!(packet.client_biome_update);
        assert!(!packet.serialized_chunk_data.is_empty());
    }

    #[tokio::test]
    async fn rejects_duplicate_player_and_unknown_removal() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();

        assert!(matches!(
            world.spawn_player("xuid-1").await,
            Err(GameWorldError::PlayerAlreadySpawned(_))
        ));
        assert!(matches!(
            world.remove_player("unknown").await,
            Err(GameWorldError::PlayerNotSpawned(_))
        ));
    }

    #[tokio::test]
    async fn concurrent_spawn_does_not_duplicate_player_entities() {
        let world = Arc::new(game_world());
        let first = {
            let world = world.clone();
            tokio::spawn(async move { world.spawn_player("xuid-1").await })
        };
        let second = {
            let world = world.clone();
            tokio::spawn(async move { world.spawn_player("xuid-1").await })
        };

        let results = [first.await.unwrap(), second.await.unwrap()];
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(world.player_count().await, 1);
        assert_eq!(world.entity_count().await, 1);
    }
}
