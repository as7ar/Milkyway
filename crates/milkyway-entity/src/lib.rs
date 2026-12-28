use std::collections::HashMap;

pub const MAX_ENTITY_ATTRIBUTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityRuntimeId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EntityKind(pub u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct AttributeId(pub u32);

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };

    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rotation {
    pub pitch: f32,
    pub yaw: f32,
}

impl Rotation {
    pub const ZERO: Self = Self {
        pitch: 0.0,
        yaw: 0.0,
    };

    pub const fn new(pitch: f32, yaw: f32) -> Self {
        Self { pitch, yaw }
    }

    fn is_finite(self) -> bool {
        self.pitch.is_finite() && self.yaw.is_finite()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Transform {
    pub position: Vec3,
    pub rotation: Rotation,
    pub velocity: Vec3,
}

impl Transform {
    pub const fn new(position: Vec3, rotation: Rotation, velocity: Vec3) -> Self {
        Self {
            position,
            rotation,
            velocity,
        }
    }

    pub const fn at(position: Vec3) -> Self {
        Self::new(position, Rotation::ZERO, Vec3::ZERO)
    }

    pub fn validate(self) -> Result<(), EntityError> {
        if !self.position.is_finite()
            || !self.rotation.is_finite()
            || !self.velocity.is_finite()
        {
            return Err(EntityError::NonFiniteTransform);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Attribute {
    min: f32,
    max: f32,
    default: f32,
    current: f32,
}

impl Attribute {
    pub fn new(min: f32, max: f32, default: f32, current: f32) -> Result<Self, EntityError> {
        if !min.is_finite()
            || !max.is_finite()
            || !default.is_finite()
            || !current.is_finite()
            || min > max
            || default < min
            || default > max
            || current < min
            || current > max
        {
            return Err(EntityError::InvalidAttribute);
        }
        Ok(Self {
            min,
            max,
            default,
            current,
        })
    }

    pub const fn min(self) -> f32 {
        self.min
    }

    pub const fn max(self) -> f32 {
        self.max
    }

    pub const fn default(self) -> f32 {
        self.default
    }

    pub const fn current(self) -> f32 {
        self.current
    }

    pub fn set_current(&mut self, value: f32) -> Result<(), EntityError> {
        if !value.is_finite() || value < self.min || value > self.max {
            return Err(EntityError::InvalidAttribute);
        }
        self.current = value;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntityLifecycle {
    Created,
    Spawned,
    Removed,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum EntityError {
    #[error("entity transform contains a non-finite value")]
    NonFiniteTransform,
    #[error("entity attribute is non-finite or outside its configured range")]
    InvalidAttribute,
    #[error("entity has reached the maximum of {MAX_ENTITY_ATTRIBUTES} attributes")]
    AttributeLimitExceeded,
    #[error("entity registry capacity must be greater than zero")]
    InvalidEntityLimit,
    #[error("entity registry capacity of {limit} has been reached")]
    EntityLimitExceeded { limit: usize },
    #[error("entity ID {0:?} is already registered")]
    DuplicateEntityId(EntityId),
    #[error("entity runtime ID {0:?} is already registered")]
    DuplicateRuntimeId(EntityRuntimeId),
    #[error("entity is not in the Created lifecycle state")]
    InvalidLifecycleTransition,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    id: EntityId,
    runtime_id: EntityRuntimeId,
    kind: EntityKind,
    transform: Transform,
    attributes: HashMap<AttributeId, Attribute>,
    lifecycle: EntityLifecycle,
}

impl Entity {
    pub fn new(
        id: EntityId,
        runtime_id: EntityRuntimeId,
        kind: EntityKind,
        transform: Transform,
    ) -> Result<Self, EntityError> {
        transform.validate()?;
        Ok(Self {
            id,
            runtime_id,
            kind,
            transform,
            attributes: HashMap::new(),
            lifecycle: EntityLifecycle::Created,
        })
    }

    pub const fn id(&self) -> EntityId {
        self.id
    }

    pub const fn runtime_id(&self) -> EntityRuntimeId {
        self.runtime_id
    }

    pub const fn kind(&self) -> EntityKind {
        self.kind
    }

    pub const fn transform(&self) -> Transform {
        self.transform
    }

    pub const fn lifecycle(&self) -> EntityLifecycle {
        self.lifecycle
    }

    pub fn attributes(&self) -> &HashMap<AttributeId, Attribute> {
        &self.attributes
    }

    pub fn set_transform(&mut self, transform: Transform) -> Result<(), EntityError> {
        transform.validate()?;
        self.transform = transform;
        Ok(())
    }

    pub fn set_attribute(
        &mut self,
        id: AttributeId,
        attribute: Attribute,
    ) -> Result<(), EntityError> {
        if !self.attributes.contains_key(&id)
            && self.attributes.len() >= MAX_ENTITY_ATTRIBUTES
        {
            return Err(EntityError::AttributeLimitExceeded);
        }
        self.attributes.insert(id, attribute);
        Ok(())
    }

    pub fn set_attribute_value(
        &mut self,
        id: AttributeId,
        value: f32,
    ) -> Result<(), EntityError> {
        self.attributes
            .get_mut(&id)
            .ok_or(EntityError::InvalidAttribute)?
            .set_current(value)
    }
}

#[derive(Debug)]
pub struct EntityRegistry {
    max_entities: usize,
    entities: HashMap<EntityId, Entity>,
    runtime_ids: HashMap<EntityRuntimeId, EntityId>,
}

impl EntityRegistry {
    pub fn new(max_entities: usize) -> Result<Self, EntityError> {
        if max_entities == 0 {
            return Err(EntityError::InvalidEntityLimit);
        }
        Ok(Self {
            max_entities,
            entities: HashMap::new(),
            runtime_ids: HashMap::new(),
        })
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entities.is_empty()
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        self.entities.get(&id)
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        self.entities.get_mut(&id)
    }

    pub fn get_by_runtime_id(&self, runtime_id: EntityRuntimeId) -> Option<&Entity> {
        let id = self.runtime_ids.get(&runtime_id)?;
        self.entities.get(id)
    }

    pub fn insert(&mut self, mut entity: Entity) -> Result<(), EntityError> {
        if entity.lifecycle != EntityLifecycle::Created {
            return Err(EntityError::InvalidLifecycleTransition);
        }
        if self.entities.contains_key(&entity.id) {
            return Err(EntityError::DuplicateEntityId(entity.id));
        }
        if self.runtime_ids.contains_key(&entity.runtime_id) {
            return Err(EntityError::DuplicateRuntimeId(entity.runtime_id));
        }
        if self.entities.len() >= self.max_entities {
            return Err(EntityError::EntityLimitExceeded {
                limit: self.max_entities,
            });
        }

        entity.lifecycle = EntityLifecycle::Spawned;
        self.runtime_ids.insert(entity.runtime_id, entity.id);
        self.entities.insert(entity.id, entity);
        Ok(())
    }

    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        let mut entity = self.entities.remove(&id)?;
        self.runtime_ids.remove(&entity.runtime_id);
        entity.lifecycle = EntityLifecycle::Removed;
        Some(entity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(id: u64, runtime_id: u64) -> Entity {
        Entity::new(
            EntityId(id),
            EntityRuntimeId(runtime_id),
            EntityKind(1),
            Transform::at(Vec3::new(1.0, 2.0, 3.0)),
        )
        .unwrap()
    }

    #[test]
    fn validates_transforms_and_attributes() {
        assert_eq!(
            Transform::at(Vec3::new(f32::NAN, 0.0, 0.0)).validate(),
            Err(EntityError::NonFiniteTransform)
        );
        assert!(Attribute::new(0.0, 20.0, 10.0, 20.0).is_ok());
        assert_eq!(
            Attribute::new(0.0, 20.0, 10.0, 21.0),
            Err(EntityError::InvalidAttribute)
        );
    }

    #[test]
    fn registry_tracks_lifecycle_and_runtime_ids() {
        let mut registry = EntityRegistry::new(2).unwrap();
        registry.insert(entity(1, 100)).unwrap();
        registry.insert(entity(2, 200)).unwrap();
        assert_eq!(registry.len(), 2);
        assert_eq!(
            registry.get_by_runtime_id(EntityRuntimeId(100)).unwrap().id(),
            EntityId(1)
        );
        assert_eq!(
            registry.get(EntityId(1)).unwrap().lifecycle(),
            EntityLifecycle::Spawned
        );

        let removed = registry.remove(EntityId(1)).unwrap();
        assert_eq!(removed.lifecycle(), EntityLifecycle::Removed);
        assert!(registry.get_by_runtime_id(EntityRuntimeId(100)).is_none());
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn rejects_duplicate_ids_and_capacity_overflow() {
        let mut registry = EntityRegistry::new(1).unwrap();
        registry.insert(entity(1, 100)).unwrap();
        assert_eq!(
            registry.insert(entity(1, 200)),
            Err(EntityError::DuplicateEntityId(EntityId(1)))
        );
        assert_eq!(
            registry.insert(entity(2, 100)),
            Err(EntityError::DuplicateRuntimeId(EntityRuntimeId(100)))
        );
        assert_eq!(
            registry.insert(entity(3, 300)),
            Err(EntityError::EntityLimitExceeded { limit: 1 })
        );
    }

    #[test]
    fn attribute_updates_preserve_bounds() {
        let mut entity = entity(1, 1);
        entity
            .set_attribute(
                AttributeId(1),
                Attribute::new(0.0, 20.0, 20.0, 20.0).unwrap(),
            )
            .unwrap();
        entity.set_attribute_value(AttributeId(1), 12.5).unwrap();
        assert_eq!(
            entity.attributes()[&AttributeId(1)].current(),
            12.5
        );
        assert_eq!(
            entity.set_attribute_value(AttributeId(1), 21.0),
            Err(EntityError::InvalidAttribute)
        );
    }
}
