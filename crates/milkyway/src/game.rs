use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::inventory::{PlayerInventory, Stack};
use crate::physics::{self, PlayerPhysicsState};

use milkyway_protocol::bedrock::{
    ItemStack, ItemStackRequest, ItemUse, LevelChunkPacket, PlayerAuthInputPacket,
    PlayerBlockAction, StackChange, PLAYER_ACTION_ABORT_BREAK, USE_ITEM_CLICK_BLOCK,
    PLAYER_ACTION_CONTINUE_DESTROY_BLOCK, PLAYER_ACTION_PREDICT_DESTROY_BLOCK,
    PLAYER_ACTION_START_BREAK, PLAYER_ACTION_STOP_BREAK,
};
use milkyway_entity::{
    Entity, EntityError, EntityId, EntityKind, EntityRegistry, EntityRuntimeId, Rotation, Transform, Vec3,
};
use milkyway_world::{
    BlockPos, BlockStateId, ChunkPos, FlatGenerator, FlatLayer, World, WorldError, WorldGenerationError, TerrainError,
    WorldSettings,
};
use tokio::sync::{Mutex, RwLock};

const PLAYER_ENTITY_KIND: EntityKind = EntityKind(1);
const DEFAULT_MAX_ENTITIES: usize = 16_384;
const PLAYER_HALF_WIDTH: f32 = 0.3;
const PLAYER_HEIGHT: f32 = 1.8;
const MAX_PLAYER_INPUT_TICK_GAP: u64 = 20;
const PLAYER_EYE_HEIGHT: f32 = 1.62;
const MAX_BLOCK_REACH: f32 = 7.0;
const BREAK_TICK_TOLERANCE: u64 = 2;

#[derive(Debug, thiserror::Error)]
pub enum GameWorldError {
    #[error(transparent)]
    World(#[from] WorldError),
    #[error(transparent)]
    Generation(#[from] WorldGenerationError),
    #[error(transparent)]
    Terrain(#[from] TerrainError),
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
    #[error("requested player movement is invalid or outside world limits")]
    InvalidMovement,
    #[error("player input tick is duplicated, stale, or too far ahead")]
    InvalidInputTick,
    #[error("chunk streaming radius must be between zero and four")]
    InvalidChunkRadius,
}

const BLOCK_NAMES: [&str; 7] = [
    "minecraft:air",
    "minecraft:stone",
    "minecraft:dirt",
    "minecraft:grass_block",
    "minecraft:cobblestone",
    "minecraft:oak_planks",
    "minecraft:glass",
];

const ITEM_IDS: [i16; BLOCK_NAMES.len()] = [0, 1, 3, 2, 4, 5, 20];
const BLOCK_DROPS: [Option<BlockStateId>; BLOCK_NAMES.len()] = [
    None,
    Some(BlockStateId(4)),
    Some(BlockStateId(2)),
    Some(BlockStateId(2)),
    Some(BlockStateId(4)),
    Some(BlockStateId(5)),
    None,
];
const PLACEMENT_TOLERANCE: f32 = 0.01;
const HAND_BREAK_TICKS: [u64; BLOCK_NAMES.len()] = [0, 150, 15, 18, 200, 60, 9];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct BlockBreaking {
    position: BlockPos,
    started: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockBreakUpdate {
    Started { position: [i32; 3], ticks: u64 },
    Stopped { position: [i32; 3] },
    Broken { position: [i32; 3], previous: u32, hash: u32 },
    Rejected { position: [i32; 3], hash: u32 },
    Collected { slot: u32, item: ItemStack },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockPlacement {
    pub placed: Option<([i32; 3], u32)>,
    pub restored: Option<([i32; 3], u32)>,
    pub slot: u32,
    pub item: Option<ItemStack>,
}

fn network_item(stack: Stack) -> Option<ItemStack> {
    Some(ItemStack {
        item_id: *ITEM_IDS.get(stack.block.0 as usize)?,
        count: u16::from(stack.count),
        block_hash: state_network_hash(stack.block)?,
        stack_id: stack.id,
    })
}

fn block_coordinates(position: BlockPos) -> [i32; 3] {
    [position.x, position.y, position.z]
}

fn state_network_hash(state: BlockStateId) -> Option<u32> {
    BLOCK_NAMES.get(state.0 as usize).map(|name| block_network_hash(name))
}

fn block_network_hash(name: &str) -> u32 {
    let mut data = vec![10, 0, 0, 8, 4, 0];
    data.extend_from_slice(b"name");
    data.extend_from_slice(&(name.len() as u16).to_le_bytes());
    data.extend_from_slice(name.as_bytes());
    data.extend_from_slice(&[10, 6, 0]);
    data.extend_from_slice(b"states");
    data.extend_from_slice(&[0, 0]);
    data.iter().fold(0x811c_9dc5, |hash, byte| {
        (hash ^ u32::from(*byte)).wrapping_mul(0x0100_0193)
    })
}

#[derive(Debug)]
pub struct GameWorld {
    world: World,
    generator: FlatGenerator,
    entities: Arc<RwLock<EntityRegistry>>,
    players: Arc<RwLock<HashMap<String, EntityId>>>,
    next_entity_id: AtomicU64,
    movement_lock: Mutex<()>,
    player_input_ticks: RwLock<HashMap<String, u64>>,
    player_physics: RwLock<HashMap<String, PlayerPhysicsState>>,
    player_breaking: Mutex<HashMap<String, BlockBreaking>>,
    inventories: Mutex<HashMap<String, PlayerInventory>>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlayerMovementResult {
    pub position: Vec3,
    pub rotation: Rotation,
    pub velocity: Vec3,
    pub on_ground: bool,
    pub tick: u64,
    pub corrected: bool,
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
            movement_lock: Mutex::new(()),
            player_input_ticks: RwLock::new(HashMap::new()),
            player_physics: RwLock::new(HashMap::new()),
            player_breaking: Mutex::new(HashMap::new()),
            inventories: Mutex::new(HashMap::new()),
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
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |current| {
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

        let _movement = self.movement_lock.lock().await;
        let mut entities = self.entities.write().await;
        let mut players = self.players.write().await;
        if players.contains_key(xuid) {
            return Err(GameWorldError::PlayerAlreadySpawned(xuid.to_owned()));
        }
        entities.insert(entity)?;
        players.insert(xuid.to_owned(), entity_id);
        self.player_physics.write().await.insert(xuid.to_owned(), PlayerPhysicsState::spawned());
        self.inventories.lock().await.insert(xuid.to_owned(), PlayerInventory::default());
        Ok(entity_id)
    }

    pub async fn remove_player(&self, xuid: &str) -> Result<EntityId, GameWorldError> {
        let _movement = self.movement_lock.lock().await;
        let mut entities = self.entities.write().await;
        let mut players = self.players.write().await;
        let entity_id = players
            .remove(xuid)
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?;
        entities.remove(entity_id);
        self.player_input_ticks.write().await.remove(xuid);
        self.player_physics.write().await.remove(xuid);
        self.player_breaking.lock().await.remove(xuid);
        self.inventories.lock().await.remove(xuid);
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

    pub async fn chunk_packets_around(
        &self,
        position: Vec3,
        radius: i32,
    ) -> Result<Vec<LevelChunkPacket>, GameWorldError> {
        if !(0..=4).contains(&radius) {
            return Err(GameWorldError::InvalidChunkRadius);
        }
        if !position.x.is_finite() || !position.z.is_finite() {
            return Err(GameWorldError::InvalidMovement);
        }
        let block_x = position.x.floor();
        let block_z = position.z.floor();
        if block_x < i32::MIN as f32
            || block_x >= i32::MAX as f32
            || block_z < i32::MIN as f32
            || block_z >= i32::MAX as f32
        {
            return Err(GameWorldError::InvalidMovement);
        }
        let center = BlockPos::new(block_x as i32, 0, block_z as i32).chunk_pos();
        let capacity = usize::try_from((radius * 2 + 1).pow(2)).unwrap_or(0);
        let mut packets = Vec::with_capacity(capacity);
        for z in -radius..=radius {
            for x in -radius..=radius {
                let chunk_position = ChunkPos::new(
                    center.x.checked_add(x).ok_or(GameWorldError::InvalidMovement)?,
                    center.z.checked_add(z).ok_or(GameWorldError::InvalidMovement)?,
                );
                self.world.generate_chunk(&self.generator, chunk_position).await?;
                packets.push(self.encode_chunk_packet(chunk_position).await?);
            }
        }
        Ok(packets)
    }

    async fn encode_chunk_packet(
        &self,
        position: ChunkPos,
    ) -> Result<LevelChunkPacket, GameWorldError> {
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
            state_network_hash,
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

    pub async fn move_player_to(
        &self,
        xuid: &str,
        requested: Vec3,
        rotation: Rotation,
        max_distance: f32,
    ) -> Result<Vec3, GameWorldError> {
        if !requested.x.is_finite()
            || !requested.y.is_finite()
            || !requested.z.is_finite()
            || !rotation.pitch.is_finite()
            || !rotation.yaw.is_finite()
            || requested.x.abs() > 30_000_000.0
            || requested.z.abs() > 30_000_000.0
            || rotation.pitch.abs() > 90.0
            || !max_distance.is_finite()
            || max_distance <= 0.0
            || max_distance > 8.0
        {
            return Err(GameWorldError::InvalidMovement);
        }

        let _movement = self.movement_lock.lock().await;
        let (entity_id, current) = {
            let entities = self.entities.read().await;
            let players = self.players.read().await;
            let entity_id = *players
                .get(xuid)
                .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?;
            let current = entities
                .get(entity_id)
                .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
                .transform();
            (entity_id, current)
        };
        let dx = requested.x - current.position.x;
        let dy = requested.y - current.position.y;
        let dz = requested.z - current.position.z;
        if dx.mul_add(dx, dy.mul_add(dy, dz * dz)) > max_distance * max_distance {
            return Err(GameWorldError::InvalidMovement);
        }

        let mut position = current.position;
        for (axis, delta) in [(0, dx), (1, dy), (2, dz)] {
            let mut candidate = position;
            match axis {
                0 => candidate.x += delta,
                1 => candidate.y += delta,
                _ => candidate.z += delta,
            }
            if !self.collides(candidate).await? {
                position = candidate;
            }
        }

        self.entities
            .write()
            .await
            .get_mut(entity_id)
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
            .set_transform(Transform::new(
                position,
                rotation,
                Vec3::new(0.0, 0.0, 0.0),
            ))?;
        let on_ground = self.is_on_ground(position).await?;
        self.player_physics.write().await.insert(xuid.to_owned(), PlayerPhysicsState::at_position(on_ground));
        Ok(position)
    }

    pub async fn apply_player_input(
        &self,
        xuid: &str,
        input: &PlayerAuthInputPacket,
    ) -> Result<PlayerMovementResult, GameWorldError> {
        let requested = Vec3::new(input.position.x, input.position.y, input.position.z);
        let rotation = Rotation::new(input.rotation.x, input.rotation.y);
        if !requested.x.is_finite()
            || !requested.y.is_finite()
            || !requested.z.is_finite()
            || !rotation.pitch.is_finite()
            || !rotation.yaw.is_finite()
            || rotation.pitch.abs() > 90.0
            || requested.x.abs() > 30_000_000.0
            || requested.z.abs() > 30_000_000.0
            || requested.y < self.world.settings().dimension.min_y() as f32
            || requested.y + PLAYER_HEIGHT > self.world.settings().dimension.max_y_exclusive() as f32
            || input.move_vector.x.abs() > 1.01
            || input.move_vector.y.abs() > 1.01
        {
            return Err(GameWorldError::InvalidMovement);
        }

        let _movement = self.movement_lock.lock().await;
        let (entity_id, current) = {
            let entities = self.entities.read().await;
            let players = self.players.read().await;
            let entity_id = *players.get(xuid)
                .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?;
            let current = entities.get(entity_id)
                .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
                .transform();
            (entity_id, current)
        };

        {
            let ticks = self.player_input_ticks.read().await;
            if let Some(previous) = ticks.get(xuid) {
                input.client_tick.checked_sub(*previous)
                    .filter(|delta| *delta > 0 && *delta <= MAX_PLAYER_INPUT_TICK_GAP)
                    .ok_or(GameWorldError::InvalidInputTick)?;
            }
        }

        let mut physics_state = self.player_physics.read().await.get(xuid).copied()
            .unwrap_or_else(PlayerPhysicsState::spawned);
        let movement = physics::simulate(&self.world, current, input, &mut physics_state).await?;
        if !movement.position.x.is_finite() || !movement.position.y.is_finite()
            || !movement.position.z.is_finite() || !movement.velocity.x.is_finite()
            || !movement.velocity.y.is_finite() || !movement.velocity.z.is_finite()
        {
            return Err(GameWorldError::InvalidMovement);
        }

        self.entities.write().await.get_mut(entity_id)
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
            .set_transform(Transform::new(movement.position, movement.rotation, movement.velocity))?;
        self.player_physics.write().await.insert(xuid.to_owned(), physics_state);
        self.player_input_ticks.write().await.insert(xuid.to_owned(), input.client_tick);

        Ok(PlayerMovementResult {
            position: movement.position,
            rotation: movement.rotation,
            velocity: movement.velocity,
            on_ground: movement.on_ground,
            tick: input.client_tick,
            corrected: movement.corrected,
        })
    }

    pub async fn apply_block_actions(
        &self,
        xuid: &str,
        actions: &[PlayerBlockAction],
        tick: u64,
    ) -> Result<Vec<BlockBreakUpdate>, GameWorldError> {
        let feet = self
            .player_entity(xuid)
            .await
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
            .transform()
            .position;
        let mut breaking = self.player_breaking.lock().await;
        let mut updates = Vec::new();
        for action in actions {
            let position = BlockPos::new(action.position[0], action.position[1], action.position[2]);
            match action.action {
                PLAYER_ACTION_START_BREAK | PLAYER_ACTION_CONTINUE_DESTROY_BLOCK => {
                    if breaking.get(xuid).is_some_and(|current| current.position == position) {
                        continue;
                    }
                    if let Some(previous) = breaking.remove(xuid) {
                        updates.push(BlockBreakUpdate::Stopped { position: block_coordinates(previous.position) });
                    }
                    let Some((_, ticks)) = self.breakable_block(feet, position).await? else {
                        continue;
                    };
                    breaking.insert(xuid.to_owned(), BlockBreaking { position, started: tick });
                    updates.push(BlockBreakUpdate::Started { position: block_coordinates(position), ticks });
                }
                PLAYER_ACTION_ABORT_BREAK => {
                    if let Some(previous) = breaking.remove(xuid) {
                        updates.push(BlockBreakUpdate::Stopped { position: block_coordinates(previous.position) });
                    }
                }
                PLAYER_ACTION_PREDICT_DESTROY_BLOCK | PLAYER_ACTION_STOP_BREAK => {
                    let current = breaking.remove(xuid);
                    if let Some(current) = current {
                        updates.push(BlockBreakUpdate::Stopped { position: block_coordinates(current.position) });
                    }
                    let position = match (action.action, current) {
                        (PLAYER_ACTION_STOP_BREAK, None) => continue,
                        (PLAYER_ACTION_STOP_BREAK, Some(current)) => current.position,
                        _ => position,
                    };
                    if !self.is_reachable(feet, position) {
                        continue;
                    }
                    let finished = match self.breakable_block(feet, position).await? {
                        Some((state, ticks)) => current
                            .filter(|current| {
                                current.position == position
                                    && tick.saturating_sub(current.started) + BREAK_TICK_TOLERANCE >= ticks
                            })
                            .and_then(|_| Some((state, state_network_hash(state)?))),
                        None => None,
                    };
                    if let Some((state, previous)) = finished {
                        self.world.set_block(position, BlockStateId::AIR).await?;
                        updates.push(BlockBreakUpdate::Broken {
                            position: block_coordinates(position),
                            previous,
                            hash: block_network_hash(BLOCK_NAMES[0]),
                        });
                        if let Some(drop) = BLOCK_DROPS.get(state.0 as usize).copied().flatten() {
                            updates.extend(self.collect(xuid, drop).await);
                        }
                    } else if let Some(hash) = state_network_hash(self.world.get_block(position).await?) {
                        updates.push(BlockBreakUpdate::Rejected { position: block_coordinates(position), hash });
                    }
                }
                action => tracing::trace!(action, "ignored player block action"),
            }
        }
        Ok(updates)
    }

    async fn collect(&self, xuid: &str, block: BlockStateId) -> Option<BlockBreakUpdate> {
        let mut inventories = self.inventories.lock().await;
        let inventory = inventories.get_mut(xuid)?;
        let slot = inventory.add(block)?;
        Some(BlockBreakUpdate::Collected {
            slot: slot as u32,
            item: inventory.stack(slot).and_then(network_item)?,
        })
    }

    pub async fn inventory_items(&self, xuid: &str) -> Vec<Option<ItemStack>> {
        self.inventories.lock().await.get(xuid).map_or_else(Vec::new, |inventory| {
            inventory.stacks().map(|stack| stack.and_then(network_item)).collect()
        })
    }

    pub async fn cursor_item(&self, xuid: &str) -> Option<ItemStack> {
        self.inventories.lock().await.get(xuid)?.cursor().and_then(network_item)
    }

    pub async fn select_hotbar_slot(&self, xuid: &str, slot: u8) -> bool {
        self.inventories
            .lock()
            .await
            .get_mut(xuid)
            .is_some_and(|inventory| inventory.select(usize::from(slot)))
    }

    pub async fn apply_item_request(
        &self,
        xuid: &str,
        request: &ItemStackRequest,
    ) -> Option<Vec<StackChange>> {
        self.inventories.lock().await.get_mut(xuid)?.apply(request)
    }

    pub async fn stow_cursor(&self, xuid: &str) -> bool {
        self.inventories
            .lock()
            .await
            .get_mut(xuid)
            .is_some_and(PlayerInventory::stow_cursor)
    }

    pub async fn place_block(
        &self,
        xuid: &str,
        item_use: &ItemUse,
    ) -> Result<Option<BlockPlacement>, GameWorldError> {
        if item_use.action != USE_ITEM_CLICK_BLOCK {
            return Ok(None);
        }
        let _movement = self.movement_lock.lock().await;
        let feet = self
            .player_entity(xuid)
            .await
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?
            .transform()
            .position;
        let mut inventories = self.inventories.lock().await;
        let inventory = inventories
            .get_mut(xuid)
            .ok_or_else(|| GameWorldError::PlayerNotSpawned(xuid.to_owned()))?;
        if !usize::try_from(item_use.hotbar_slot).is_ok_and(|slot| inventory.select(slot)) {
            return Ok(None);
        }
        let slot = inventory.selected();
        let Some(stack) = inventory.stack(slot) else {
            return Ok(None);
        };
        let mut placement = BlockPlacement {
            placed: None,
            restored: None,
            slot: slot as u32,
            item: network_item(stack),
        };
        let clicked = BlockPos::new(item_use.position[0], item_use.position[1], item_use.position[2]);
        if !self.is_reachable(feet, clicked) {
            return Ok(Some(placement));
        }
        let [dx, dy, dz] = match item_use.face {
            0 => [0, -1, 0],
            1 => [0, 1, 0],
            2 => [0, 0, -1],
            3 => [0, 0, 1],
            4 => [-1, 0, 0],
            5 => [1, 0, 0],
            _ => return Ok(Some(placement)),
        };
        let target = BlockPos::new(clicked.x + dx, clicked.y + dy, clicked.z + dz);
        if !self.world.settings().dimension.contains_y(target.y) {
            return Ok(Some(placement));
        }
        self.world.generate_chunk(&self.generator, clicked.chunk_pos()).await?;
        self.world.generate_chunk(&self.generator, target.chunk_pos()).await?;
        let current = self.world.get_block(target).await?;
        let allowed = current == BlockStateId::AIR
            && self.is_reachable(feet, target)
            && self.world.get_block(clicked).await? != BlockStateId::AIR
            && !self.is_occupied(target).await;
        if !allowed {
            placement.restored = state_network_hash(current).map(|hash| (block_coordinates(target), hash));
            return Ok(Some(placement));
        }
        self.world.set_block(target, stack.block).await?;
        inventory.take_one(slot);
        placement.placed = state_network_hash(stack.block).map(|hash| (block_coordinates(target), hash));
        placement.item = inventory.stack(slot).and_then(network_item);
        Ok(Some(placement))
    }

    async fn is_occupied(&self, block: BlockPos) -> bool {
        let entities = self.entities.read().await;
        let players = self.players.read().await;
        let overlaps = |low: f32, high: f32, block: i32| {
            high - PLACEMENT_TOLERANCE > block as f32 && low + PLACEMENT_TOLERANCE < block as f32 + 1.0
        };
        let occupied = players.values().filter_map(|id| entities.get(*id)).any(|player| {
            let position = player.transform().position;
            overlaps(position.x - PLAYER_HALF_WIDTH, position.x + PLAYER_HALF_WIDTH, block.x)
                && overlaps(position.y, position.y + PLAYER_HEIGHT, block.y)
                && overlaps(position.z - PLAYER_HALF_WIDTH, position.z + PLAYER_HALF_WIDTH, block.z)
        });
        occupied
    }

    fn is_reachable(&self, feet: Vec3, position: BlockPos) -> bool {
        let dx = position.x as f32 + 0.5 - feet.x;
        let dy = position.y as f32 + 0.5 - feet.y - PLAYER_EYE_HEIGHT;
        let dz = position.z as f32 + 0.5 - feet.z;
        self.world.settings().dimension.contains_y(position.y)
            && dx * dx + dy * dy + dz * dz <= MAX_BLOCK_REACH * MAX_BLOCK_REACH
    }

    async fn breakable_block(
        &self,
        feet: Vec3,
        position: BlockPos,
    ) -> Result<Option<(BlockStateId, u64)>, GameWorldError> {
        if !self.is_reachable(feet, position) || position.y == self.world.settings().dimension.min_y() {
            return Ok(None);
        }
        self.world
            .generate_chunk(&self.generator, position.chunk_pos())
            .await?;
        let state = self.world.get_block(position).await?;
        if state == BlockStateId::AIR {
            return Ok(None);
        }
        Ok(HAND_BREAK_TICKS.get(state.0 as usize).map(|ticks| (state, *ticks)))
    }

    async fn is_on_ground(&self, position: Vec3) -> Result<bool, GameWorldError> {
        let y = (position.y - 0.05).floor() as i32;
        if !self.world.settings().dimension.contains_y(y) {
            return Ok(false);
        }
        let min_x = (position.x - PLAYER_HALF_WIDTH).floor() as i32;
        let max_x = (position.x + PLAYER_HALF_WIDTH).floor() as i32;
        let min_z = (position.z - PLAYER_HALF_WIDTH).floor() as i32;
        let max_z = (position.z + PLAYER_HALF_WIDTH).floor() as i32;
        for z in min_z..=max_z {
            for x in min_x..=max_x {
                if self.world.get_block(BlockPos::new(x, y, z)).await?
                    != BlockStateId::AIR
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    async fn collides(&self, position: Vec3) -> Result<bool, GameWorldError> {
        let min_x = (position.x - PLAYER_HALF_WIDTH).floor() as i32;
        let max_x = (position.x + PLAYER_HALF_WIDTH).floor() as i32;
        let min_y = position.y.floor() as i32;
        let max_y = (position.y + PLAYER_HEIGHT - f32::EPSILON).floor() as i32;
        let min_z = (position.z - PLAYER_HALF_WIDTH).floor() as i32;
        let max_z = (position.z + PLAYER_HALF_WIDTH).floor() as i32;
        for y in min_y..=max_y {
            if !self.world.settings().dimension.contains_y(y) {
                return Ok(true);
            }
            for z in min_z..=max_z {
                for x in min_x..=max_x {
                    if self.world.get_block(BlockPos::new(x, y, z)).await?
                        != BlockStateId::AIR
                    {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    pub async fn set_named_block(
        &self,
        position: [i32; 3],
        name: &str,
    ) -> Result<Option<u32>, GameWorldError> {
        let Some(index) = BLOCK_NAMES.iter().position(|known| *known == name) else {
            return Ok(None);
        };
        let position = BlockPos::new(position[0], position[1], position[2]);
        self.world
            .generate_chunk(&self.generator, position.chunk_pos())
            .await?;
        self.world
            .set_block(position, BlockStateId(index as u32))
            .await?;
        Ok(Some(block_network_hash(name)))
    }

    pub async fn spawn_chunk_packet(&self) -> Result<LevelChunkPacket, GameWorldError> {
        let position = self.ensure_spawn_chunk().await?;
        self.encode_chunk_packet(position).await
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

    #[test]
    fn computes_reference_block_network_hashes() {
        assert_eq!(block_network_hash("minecraft:air"), 3_690_217_760);
        assert_eq!(block_network_hash("minecraft:stone"), 2_150_698_529);
    }
    use milkyway_world::{BlockPos, Dimension};

    fn game_world() -> GameWorld {
        GameWorld::new(WorldSettings {
            name: "test".to_owned(),
            seed: 42,
            dimension: Dimension::Overworld,
            spawn: BlockPos::new(0, 64, 0),
            max_loaded_chunks: 64,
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
    async fn streams_a_bounded_chunk_square_around_the_player() {
        let world = game_world();
        let packets = world
            .chunk_packets_around(Vec3::new(0.5, 64.0, 0.5), 2)
            .await
            .unwrap();

        assert_eq!(packets.len(), 25);
        assert_eq!(world.world().chunk_count().await, 25);
        assert_eq!(
            packets.first().map(|packet| (packet.chunk_x, packet.chunk_z)),
            Some((-2, -2))
        );
        assert_eq!(
            packets.last().map(|packet| (packet.chunk_x, packet.chunk_z)),
            Some((2, 2))
        );
    }

    #[tokio::test]
    async fn moves_player_and_prevents_movement_through_solid_blocks() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        world
            .world()
            .set_block(BlockPos::new(2, 64, 0), BlockStateId(1))
            .await
            .unwrap();

        let position = world
            .move_player_to(
                "xuid-1",
                Vec3::new(2.5, 64.0, 0.5),
                Rotation::ZERO,
                3.0,
            )
            .await
            .unwrap();

        assert!(position.x < 1.7);
        assert_eq!(position.y, 64.0);
        assert_eq!(position.z, 0.5);
    }

    #[tokio::test]
    async fn rejects_teleport_distance_and_invalid_chunk_radius() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();

        assert!(matches!(
            world.move_player_to(
                "xuid-1",
                Vec3::new(100.0, 64.0, 0.5),
                Rotation::ZERO,
                1.5,
            ).await,
            Err(GameWorldError::InvalidMovement)
        ));
        assert!(matches!(
            world.chunk_packets_around(Vec3::new(0.5, 64.0, 0.5), 5).await,
            Err(GameWorldError::InvalidChunkRadius)
        ));
    }

    fn player_input(position: Vec3, tick: u64) -> PlayerAuthInputPacket {
        PlayerAuthInputPacket {
            rotation: milkyway_protocol::bedrock::PlayerAuthVec2::new(0.0, 0.0),
            position: milkyway_protocol::bedrock::PlayerAuthVec3::new(position.x, position.y, position.z),
            move_vector: milkyway_protocol::bedrock::PlayerAuthVec2::new(1.0, 0.0),
            head_rotation: 0.0,
            input_flags: Vec::new(),
            input_mode: 1,
            play_mode: 0,
            interaction_model: 1,
            interact_rotation: milkyway_protocol::bedrock::PlayerAuthVec2::new(0.0, 0.0),
            client_tick: tick,
            position_delta: milkyway_protocol::bedrock::PlayerAuthVec3::new(0.0, 0.0, 0.0),
            item_use: None,
            item_stack_request: None,
            block_actions: Vec::new(),
            analog_move_vector: milkyway_protocol::bedrock::PlayerAuthVec2::new(1.0, 0.0),
            camera_orientation: milkyway_protocol::bedrock::PlayerAuthVec3::new(0.0, 0.0, 1.0),
            raw_move_vector: milkyway_protocol::bedrock::PlayerAuthVec2::new(1.0, 0.0),
        }
    }

    #[tokio::test]
    async fn accepts_bounded_player_input_and_rejects_replayed_ticks() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();

        let result = world
            .apply_player_input("xuid-1", &player_input(Vec3::new(0.598, 64.0, 0.5), 1))
            .await
            .unwrap();
        assert!(!result.corrected);
        assert!((result.position.x - 0.598).abs() < 0.001);
        assert_eq!(result.position.y, 64.0);
        assert_eq!(result.position.z, 0.5);
        assert!(result.on_ground);

        assert!(matches!(
            world
                .apply_player_input("xuid-1", &player_input(Vec3::new(0.7, 64.0, 0.5), 1))
                .await,
            Err(GameWorldError::InvalidInputTick)
        ));
    }

    #[tokio::test]
    async fn simulates_collision_and_corrects_excessive_client_prediction() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        world
            .world()
            .set_block(BlockPos::new(1, 64, 0), BlockStateId(1))
            .await
            .unwrap();

        let collision = world
            .apply_player_input("xuid-1", &player_input(Vec3::new(0.8, 64.0, 0.5), 1))
            .await
            .unwrap();
        assert!((collision.position.x - 0.598).abs() < 0.001);
        assert!(!collision.corrected);

        let excessive = world
            .apply_player_input("xuid-1", &player_input(Vec3::new(10.0, 64.0, 0.5), 2))
            .await
            .unwrap();
        assert!(excessive.corrected);
        assert!((excessive.position.x - 0.7).abs() < 0.001);
    }

    #[tokio::test]
    async fn simulates_server_authoritative_gravity_and_jump() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();

        let mut jump = player_input(Vec3::new(0.5, 64.42, 0.5), 1);
        jump.move_vector = milkyway_protocol::bedrock::PlayerAuthVec2::new(0.0, 0.0);
        jump.input_flags = vec![31];
        jump.position_delta = milkyway_protocol::bedrock::PlayerAuthVec3::new(0.0, 0.3332, 0.0);
        let jumped = world.apply_player_input("xuid-1", &jump).await.unwrap();
        assert!((jumped.position.y - 64.42).abs() < 0.001);
        assert!((jumped.velocity.y - 0.3332).abs() < 0.001);
        assert!(!jumped.on_ground);
        assert!(!jumped.corrected);

        let mut falling = player_input(Vec3::new(0.5, 64.7532, 0.5), 2);
        falling.move_vector = milkyway_protocol::bedrock::PlayerAuthVec2::new(0.0, 0.0);
        falling.position_delta = milkyway_protocol::bedrock::PlayerAuthVec3::new(0.0, 0.248136, 0.0);
        let next = world.apply_player_input("xuid-1", &falling).await.unwrap();
        assert!((next.position.y - 64.7532).abs() < 0.001);
        assert!((next.velocity.y - 0.248136).abs() < 0.001);
        assert!(!next.on_ground);
    }

    fn block_action(action: i32, position: [i32; 3]) -> PlayerBlockAction {
        PlayerBlockAction { action, position, face: 1 }
    }

    async fn dirt_world() -> GameWorld {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        world.set_named_block([1, 64, 0], "minecraft:dirt").await.unwrap();
        world
    }

    #[tokio::test]
    async fn breaks_a_block_after_its_break_time() {
        let world = dirt_world().await;
        let position = [1, 64, 0];
        let started = world
            .apply_block_actions("xuid-1", &[block_action(PLAYER_ACTION_START_BREAK, position)], 10)
            .await
            .unwrap();
        assert_eq!(started, vec![BlockBreakUpdate::Started { position, ticks: 15 }]);
        let repeated = world
            .apply_block_actions("xuid-1", &[block_action(PLAYER_ACTION_CONTINUE_DESTROY_BLOCK, position)], 15)
            .await
            .unwrap();
        assert!(repeated.is_empty());

        let finish = [
            block_action(PLAYER_ACTION_PREDICT_DESTROY_BLOCK, position),
            block_action(PLAYER_ACTION_STOP_BREAK, [0; 3]),
        ];
        let finished = world.apply_block_actions("xuid-1", &finish, 25).await.unwrap();
        let item = ItemStack {
            item_id: 3,
            count: 1,
            block_hash: block_network_hash("minecraft:dirt"),
            stack_id: 1,
        };
        assert_eq!(world.inventory_items("xuid-1").await[0], Some(item));
        assert_eq!(finished, vec![
            BlockBreakUpdate::Stopped { position },
            BlockBreakUpdate::Broken {
                position,
                previous: block_network_hash("minecraft:dirt"),
                hash: block_network_hash("minecraft:air"),
            },
            BlockBreakUpdate::Collected { slot: 0, item },
        ]);
        assert_eq!(world.world().get_block(BlockPos::new(1, 64, 0)).await.unwrap(), BlockStateId::AIR);
    }

    #[tokio::test]
    async fn rejects_early_unstarted_and_aborted_breaks() {
        let world = dirt_world().await;
        let position = [1, 64, 0];
        let rejected = BlockBreakUpdate::Rejected { position, hash: block_network_hash("minecraft:dirt") };
        let start = [block_action(PLAYER_ACTION_START_BREAK, position)];
        let predict = [block_action(PLAYER_ACTION_PREDICT_DESTROY_BLOCK, position)];

        assert_eq!(world.apply_block_actions("xuid-1", &predict, 1).await.unwrap(), vec![rejected]);
        world.apply_block_actions("xuid-1", &start, 2).await.unwrap();
        let early = world.apply_block_actions("xuid-1", &predict, 5).await.unwrap();
        assert_eq!(early.last(), Some(&rejected));

        world.apply_block_actions("xuid-1", &start, 6).await.unwrap();
        let abort = [block_action(PLAYER_ACTION_ABORT_BREAK, position)];
        assert_eq!(
            world.apply_block_actions("xuid-1", &abort, 7).await.unwrap(),
            vec![BlockBreakUpdate::Stopped { position }]
        );
        assert_eq!(world.apply_block_actions("xuid-1", &predict, 100).await.unwrap(), vec![rejected]);
        assert_eq!(world.world().get_block(BlockPos::new(1, 64, 0)).await.unwrap(), BlockStateId(2));
    }

    fn click(position: [i32; 3], face: u8) -> ItemUse {
        ItemUse { action: USE_ITEM_CLICK_BLOCK, position, face, hotbar_slot: 0 }
    }

    #[tokio::test]
    async fn places_held_blocks_and_consumes_them() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        assert_eq!(world.place_block("xuid-1", &click([2, 63, 0], 1)).await.unwrap(), None);
        world.collect("xuid-1", BlockStateId(2)).await.unwrap();

        let placement = world.place_block("xuid-1", &click([2, 63, 0], 1)).await.unwrap().unwrap();
        assert_eq!(placement.placed, Some(([2, 64, 0], block_network_hash("minecraft:dirt"))));
        assert_eq!(placement.item, None);
        assert_eq!(world.world().get_block(BlockPos::new(2, 64, 0)).await.unwrap(), BlockStateId(2));
        assert_eq!(world.place_block("xuid-1", &click([2, 64, 0], 1)).await.unwrap(), None);
    }

    #[tokio::test]
    async fn rejects_obstructed_floating_and_distant_placements() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        world.collect("xuid-1", BlockStateId(2)).await.unwrap();
        let air = block_network_hash("minecraft:air");
        for (position, face, restored) in [
            ([0, 63, 0], 1, Some(([0, 64, 0], air))),
            ([2, 65, 0], 1, Some(([2, 66, 0], air))),
            ([2, 62, 0], 1, Some(([2, 63, 0], block_network_hash("minecraft:stone")))),
            ([2, 63, 0], 9, None),
            ([40, 63, 0], 1, None),
            ([i32::MAX, 63, i32::MIN], 5, None),
        ] {
            let placement = world.place_block("xuid-1", &click(position, face)).await.unwrap().unwrap();
            assert_eq!(placement.placed, None);
            assert_eq!(placement.restored, restored);
            assert_eq!(placement.item.unwrap().count, 1);
        }
    }

    #[tokio::test]
    async fn ignores_block_actions_out_of_reach_without_loading_chunks() {
        let world = game_world();
        world.spawn_player("xuid-1").await.unwrap();
        for position in [[40, 64, 0], [i32::MAX, 63, i32::MIN], [0, i32::MIN, 0]] {
            let actions = [
                block_action(PLAYER_ACTION_START_BREAK, position),
                block_action(PLAYER_ACTION_PREDICT_DESTROY_BLOCK, position),
            ];
            assert!(world.apply_block_actions("xuid-1", &actions, 500).await.unwrap().is_empty());
        }
        assert_eq!(world.world().chunk_count().await, 1);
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
