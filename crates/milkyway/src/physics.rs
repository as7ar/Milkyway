use milkyway_entity::{Rotation, Transform, Vec3};
use milkyway_protocol::bedrock::PlayerAuthInputPacket;
use milkyway_world::{BlockPos, BlockStateId, Dimension, World, WorldError};

const PLAYER_HALF_WIDTH: f32 = 0.3;
const PLAYER_HEIGHT: f32 = 1.8;
const WALK_SPEED: f32 = 0.1;
const SPRINT_SPEED_MULTIPLIER: f32 = 1.3;
const WALK_AIR_SPEED: f32 = 0.02;
const SPRINT_AIR_SPEED: f32 = 0.026;
const JUMP_VELOCITY: f32 = 0.42;
const JUMP_SPRINT_IMPULSE: f32 = 0.2;
const JUMP_DELAY_TICKS: u8 = 10;
const GRAVITY: f32 = 0.08;
const GRAVITY_MULTIPLIER: f32 = 0.98;
const AIR_FRICTION: f32 = 0.91;
const GROUND_FRICTION: f32 = 0.6;
const POSITION_CORRECTION_THRESHOLD: f32 = 0.5;
const VELOCITY_CORRECTION_THRESHOLD: f32 = 0.5;
const COLLISION_EPSILON: f32 = 1.0e-6;

#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct PlayerPhysicsState {
    pub(crate) on_ground: bool,
    sprinting: bool,
    jump_delay: u8,
}

impl PlayerPhysicsState {
    pub(crate) const fn spawned() -> Self {
        Self { on_ground: true, sprinting: false, jump_delay: 0 }
    }

    pub(crate) const fn at_position(on_ground: bool) -> Self {
        Self { on_ground, sprinting: false, jump_delay: 0 }
    }
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct MovementResult {
    pub(crate) position: Vec3,
    pub(crate) rotation: Rotation,
    pub(crate) velocity: Vec3,
    pub(crate) on_ground: bool,
    pub(crate) corrected: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct CollisionFlags {
    x: bool,
    y: bool,
    z: bool,
}

pub(crate) async fn simulate(
    world: &World,
    current: Transform,
    input: &PlayerAuthInputPacket,
    state: &mut PlayerPhysicsState,
) -> Result<MovementResult, WorldError> {
    state.sprinting = input.has_input_flag(20) || input.has_input_flag(25);
    if input.has_input_flag(26) {
        state.sprinting = false;
    }

    let mut velocity = current.velocity;
    let impulse_x = input.move_vector.x * 0.98;
    let impulse_z = input.move_vector.y * 0.98;
    let input_length_squared = impulse_x * impulse_x + impulse_z * impulse_z;
    let movement_speed = if state.sprinting { WALK_SPEED * SPRINT_SPEED_MULTIPLIER } else { WALK_SPEED };
    let relative_speed = if state.on_ground { movement_speed } else if state.sprinting { SPRINT_AIR_SPEED } else { WALK_AIR_SPEED };

    if input_length_squared >= 1.0e-4 {
        let force = relative_speed / input_length_squared.sqrt().max(1.0);
        let strafe = impulse_x * force;
        let forward = impulse_z * force;
        let yaw = input.rotation.y.rem_euclid(360.0).to_radians();
        let (sin_yaw, cos_yaw) = yaw.sin_cos();
        velocity.x += strafe * cos_yaw - forward * sin_yaw;
        velocity.z += strafe * sin_yaw + forward * cos_yaw;
    }

    if input.has_input_flag(31) && state.on_ground && state.jump_delay == 0 {
        velocity.y = velocity.y.max(JUMP_VELOCITY);
        if state.sprinting {
            let yaw = input.rotation.y.rem_euclid(360.0).to_radians();
            velocity.x -= yaw.sin() * JUMP_SPRINT_IMPULSE;
            velocity.z += yaw.cos() * JUMP_SPRINT_IMPULSE;
        }
        state.jump_delay = JUMP_DELAY_TICKS;
    }
    state.jump_delay = state.jump_delay.saturating_sub(1);

    let displacement = velocity;
    let (position, collisions) = move_with_collisions(world, world.settings().dimension, current.position, displacement).await?;
    let on_ground = (collisions.y && displacement.y < 0.0)
        || (state.on_ground && !collisions.y && displacement.y == 0.0);

    if collisions.x { velocity.x = 0.0; }
    if collisions.y { velocity.y = 0.0; }
    if collisions.z { velocity.z = 0.0; }

    velocity.y = (velocity.y - GRAVITY) * GRAVITY_MULTIPLIER;
    let friction = if on_ground { AIR_FRICTION * GROUND_FRICTION } else { AIR_FRICTION };
    velocity.x *= friction;
    velocity.z *= friction;

    state.on_ground = on_ground;
    let rotation = Rotation::new(input.rotation.x, input.rotation.y);
    let position_error = distance(position, Vec3::new(input.position.x, input.position.y, input.position.z));
    let velocity_error = distance(velocity, Vec3::new(input.position_delta.x, input.position_delta.y, input.position_delta.z));

    Ok(MovementResult {
        position, rotation, velocity, on_ground,
        corrected: position_error > POSITION_CORRECTION_THRESHOLD
            || velocity_error > VELOCITY_CORRECTION_THRESHOLD,
    })
}

async fn move_with_collisions(
    world: &World,
    dimension: Dimension,
    mut position: Vec3,
    velocity: Vec3,
) -> Result<(Vec3, CollisionFlags), WorldError> {
    let mut collisions = CollisionFlags::default();
    let (dy, hit_y) = clip_axis(world, dimension, position, velocity.y, 1).await?;
    position.y += dy;
    collisions.y = hit_y;
    let (dx, hit_x) = clip_axis(world, dimension, position, velocity.x, 0).await?;
    position.x += dx;
    collisions.x = hit_x;
    let (dz, hit_z) = clip_axis(world, dimension, position, velocity.z, 2).await?;
    position.z += dz;
    collisions.z = hit_z;
    Ok((position, collisions))
}

async fn clip_axis(
    world: &World,
    dimension: Dimension,
    position: Vec3,
    requested_delta: f32,
    axis: usize,
) -> Result<(f32, bool), WorldError> {
    if requested_delta == 0.0 { return Ok((0.0, false)); }

    let (min, max) = bounds(position);
    let mut swept_min = min;
    let mut swept_max = max;
    if requested_delta > 0.0 { swept_max[axis] += requested_delta; }
    else { swept_min[axis] += requested_delta; }

    let min_x = swept_min[0].floor() as i32;
    let min_y = swept_min[1].floor() as i32;
    let min_z = swept_min[2].floor() as i32;
    let max_x = (swept_max[0] - COLLISION_EPSILON).floor() as i32;
    let max_y = (swept_max[1] - COLLISION_EPSILON).floor() as i32;
    let max_z = (swept_max[2] - COLLISION_EPSILON).floor() as i32;
    let mut allowed = requested_delta;

    for y in min_y..=max_y {
        for x in min_x..=max_x {
            for z in min_z..=max_z {
                let block_min = [x as f32, y as f32, z as f32];
                let block_max = [block_min[0] + 1.0, block_min[1] + 1.0, block_min[2] + 1.0];
                let mut overlaps = true;
                for other in 0..3 {
                    if other == axis { continue; }
                    if max[other] <= block_min[other] + COLLISION_EPSILON
                        || min[other] >= block_max[other] - COLLISION_EPSILON {
                        overlaps = false;
                        break;
                    }
                }
                if !overlaps { continue; }

                let block_pos = BlockPos::new(x, y, z);
                let solid = if !dimension.contains_y(y) {
                    true
                } else if !world.is_chunk_loaded(block_pos.chunk_pos()).await {
                    true
                } else {
                    world.get_block(block_pos).await? != BlockStateId::AIR
                };
                if !solid { continue; }

                if requested_delta > 0.0 {
                    if block_min[axis] >= max[axis] - COLLISION_EPSILON {
                        if block_min[axis] <= max[axis] + allowed + COLLISION_EPSILON {
                            allowed = allowed.min((block_min[axis] - max[axis]).max(0.0));
                        }
                    } else if block_max[axis] > min[axis] + COLLISION_EPSILON
                        && block_min[axis] < max[axis] - COLLISION_EPSILON {
                        allowed = 0.0;
                    }
                } else if block_max[axis] <= min[axis] + COLLISION_EPSILON {
                    if block_max[axis] >= min[axis] + allowed - COLLISION_EPSILON {
                        allowed = allowed.max((block_max[axis] - min[axis]).min(0.0));
                    }
                } else if block_min[axis] < max[axis] - COLLISION_EPSILON
                    && block_max[axis] > min[axis] + COLLISION_EPSILON {
                    allowed = 0.0;
                }
            }
        }
    }

    Ok((allowed, (allowed - requested_delta).abs() > COLLISION_EPSILON))
}

fn bounds(position: Vec3) -> ([f32; 3], [f32; 3]) {
    (
        [position.x - PLAYER_HALF_WIDTH, position.y, position.z - PLAYER_HALF_WIDTH],
        [position.x + PLAYER_HALF_WIDTH, position.y + PLAYER_HEIGHT, position.z + PLAYER_HALF_WIDTH],
    )
}

fn distance(a: Vec3, b: Vec3) -> f32 {
    let x = a.x - b.x;
    let y = a.y - b.y;
    let z = a.z - b.z;
    (x * x + y * y + z * z).sqrt()
}
