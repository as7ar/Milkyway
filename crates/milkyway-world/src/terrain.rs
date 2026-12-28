use super::{
    BlockStateId, ChunkColumn, ChunkPos, Dimension, WorldError, CHUNK_SIZE,
};

pub const MAX_TERRAIN_LAYERS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlatLayer {
    pub min_y: i32,
    pub max_y_exclusive: i32,
    pub block_state: BlockStateId,
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum TerrainError {
    #[error("flat terrain layer must have a non-empty range inside its dimension")]
    InvalidLayer,
    #[error("flat terrain layer count exceeds {MAX_TERRAIN_LAYERS}")]
    TooManyLayers,
    #[error("flat terrain layers overlap")]
    OverlappingLayers,
    #[error("terrain dimension {actual:?} does not match world dimension {expected:?}")]
    DimensionMismatch { expected: Dimension, actual: Dimension },
    #[error(transparent)]
    World(#[from] WorldError),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlatGenerator {
    dimension: Dimension,
    layers: Vec<FlatLayer>,
}

impl FlatGenerator {
    pub fn new(
        dimension: Dimension,
        mut layers: Vec<FlatLayer>,
    ) -> Result<Self, TerrainError> {
        if layers.len() > MAX_TERRAIN_LAYERS {
            return Err(TerrainError::TooManyLayers);
        }
        layers.sort_unstable_by_key(|layer| layer.min_y);
        let mut previous_max = dimension.min_y();
        for layer in &layers {
            if layer.min_y < dimension.min_y()
                || layer.max_y_exclusive > dimension.max_y_exclusive()
                || layer.min_y >= layer.max_y_exclusive
            {
                return Err(TerrainError::InvalidLayer);
            }
            if layer.min_y < previous_max {
                return Err(TerrainError::OverlappingLayers);
            }
            previous_max = layer.max_y_exclusive;
        }
        Ok(Self { dimension, layers })
    }

    pub fn dimension(&self) -> Dimension {
        self.dimension
    }

    pub fn layers(&self) -> &[FlatLayer] {
        &self.layers
    }

    pub fn generate_chunk(&self, position: ChunkPos) -> Result<ChunkColumn, TerrainError> {
        let mut chunk = ChunkColumn::new(position);
        for layer in &self.layers {
            if layer.block_state == BlockStateId::AIR {
                continue;
            }
            for y in layer.min_y..layer.max_y_exclusive {
                for local_z in 0..CHUNK_SIZE as u8 {
                    for local_x in 0..CHUNK_SIZE as u8 {
                        chunk.set_block(local_x, y, local_z, layer.block_state)?;
                    }
                }
            }
        }
        Ok(chunk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_deterministic_flat_chunks_at_negative_coordinates() {
        let generator = FlatGenerator::new(
            Dimension::Overworld,
            vec![
                FlatLayer {
                    min_y: 0,
                    max_y_exclusive: 1,
                    block_state: BlockStateId(1),
                },
                FlatLayer {
                    min_y: 1,
                    max_y_exclusive: 3,
                    block_state: BlockStateId(2),
                },
            ],
        )
        .unwrap();
        let position = ChunkPos::new(-2, 3);
        let first = generator.generate_chunk(position).unwrap();
        let second = generator.generate_chunk(position).unwrap();
        assert_eq!(first, second);
        assert_eq!(first.position(), position);
        assert_eq!(first.get_block(0, 0, 0).unwrap(), BlockStateId(1));
        assert_eq!(first.get_block(0, 1, 0).unwrap(), BlockStateId(2));
        assert_eq!(first.get_block(0, 2, 0).unwrap(), BlockStateId(2));
        assert_eq!(first.get_block(0, 3, 0).unwrap(), BlockStateId::AIR);
    }

    #[test]
    fn rejects_overlapping_or_out_of_dimension_layers() {
        assert_eq!(
            FlatGenerator::new(
                Dimension::Overworld,
                vec![
                    FlatLayer {
                        min_y: 0,
                        max_y_exclusive: 3,
                        block_state: BlockStateId(1),
                    },
                    FlatLayer {
                        min_y: 2,
                        max_y_exclusive: 4,
                        block_state: BlockStateId(2),
                    },
                ],
            ),
            Err(TerrainError::OverlappingLayers)
        );

        assert_eq!(
            FlatGenerator::new(
                Dimension::Nether,
                vec![FlatLayer {
                    min_y: -1,
                    max_y_exclusive: 1,
                    block_state: BlockStateId(1),
                }],
            ),
            Err(TerrainError::InvalidLayer)
        );
    }

    #[test]
    fn rejects_excessive_layer_counts() {
        let layers = vec![
            FlatLayer {
                min_y: 0,
                max_y_exclusive: 1,
                block_state: BlockStateId(1),
            };
            MAX_TERRAIN_LAYERS + 1
        ];
        assert_eq!(
            FlatGenerator::new(Dimension::Overworld, layers),
            Err(TerrainError::TooManyLayers)
        );
    }
}
