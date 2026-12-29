#[cfg(test)]
mod tests {
    use crate::*;
    use std::sync::Arc;

    #[test]
    fn encodes_empty_chunk_biomes_and_empty_payload_sections() {
        let chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        let encoded = chunk
            .encode_network_payload(-4, 20, 0, |state| (state == BlockStateId::AIR).then_some(0))
            .unwrap();
        assert_eq!(encoded.sub_chunk_count, 0);
        assert_eq!(encoded.data, {
            let mut expected = vec![1, 0];
            expected.extend(std::iter::repeat_n(0xFF, 23));
            expected.extend([0, 0]);
            expected
        });
    }

    #[test]
    fn encodes_sparse_sub_chunks_before_biomes_and_empty_entity_arrays() {
        let mut chunk = ChunkColumn::new(ChunkPos::new(0, 0));
        chunk.set_block(1, 0, 3, BlockStateId(42)).unwrap();
        let encoded = chunk
            .encode_network_payload(-4, 20, 0, |state| match state {
                BlockStateId::AIR => Some(0),
                BlockStateId(42) => Some(99),
                _ => None,
            })
            .unwrap();
        assert_eq!(encoded.sub_chunk_count, 5);
        assert_eq!(
            &encoded.data[..12],
            &[9, 0, 0xFC, 9, 0, 0xFD, 9, 0, 0xFE, 9, 0, 0xFF]
        );
        assert_eq!(&encoded.data[12..16], &[9, 1, 0, 3]);
        assert!(encoded.data[..encoded.data.len() - 2].ends_with(&vec![0xFF; 23]));
        assert_eq!(&encoded.data[encoded.data.len() - 2..], &[0, 0]);
    }

    #[test]
    fn encodes_air_sub_chunks_using_the_uniform_runtime_palette() {
        let sub_chunk = SubChunk::new(-4);
        let bytes = sub_chunk
            .encode_network(|state| (state == BlockStateId::AIR).then_some(0))
            .unwrap();
        assert_eq!(bytes, vec![9, 0, 0xFC]);
    }

    #[test]
    fn encodes_runtime_palette_words_in_bedrock_xzy_order() {
        let mut sub_chunk = SubChunk::new(0);
        sub_chunk.set_block(1, 2, 3, BlockStateId(42)).unwrap();
        let bytes = sub_chunk
            .encode_network(|state| match state {
                BlockStateId::AIR => Some(0),
                BlockStateId(42) => Some(99),
                _ => None,
            })
            .unwrap();

        assert_eq!(&bytes[..4], &[9, 1, 0, 3]);
        let word_offset = 4 + 9 * 4;
        let word = u32::from_le_bytes(bytes[word_offset..word_offset + 4].try_into().unwrap());
        assert_eq!(word, 1 << 18);
        assert_eq!(bytes.len(), 520);
        assert_eq!(&bytes[516..], &[4, 0, 0xC6, 0x01]);
    }

    #[test]
    fn rejects_unmapped_runtime_block_states() {
        let mut sub_chunk = SubChunk::new(0);
        sub_chunk.set_block(0, 0, 0, BlockStateId(1234)).unwrap();
        assert_eq!(
            sub_chunk.encode_network(|state| { (state == BlockStateId::AIR).then_some(0) }),
            Err(ChunkSerializationError::MissingRuntimeId(BlockStateId(
                1234
            )))
        );
    }

    #[test]
    fn block_palette_repacking_preserves_entries_across_word_boundaries() {
        let mut storage = BlockStorage::new();
        assert!(storage.set_block(63, BlockStateId(1)).unwrap());
        assert_eq!(storage.bits_per_block(), 1);
        assert!(storage.set_block(64, BlockStateId(2)).unwrap());
        assert_eq!(storage.bits_per_block(), 2);
        assert_eq!(storage.palette().len(), 3);
        assert_eq!(storage.get_block(63).unwrap(), BlockStateId(1));
        assert_eq!(storage.get_block(64).unwrap(), BlockStateId(2));
        assert_eq!(storage.get_block(65).unwrap(), BlockStateId::AIR);
        assert_eq!(storage.non_air_blocks(), 2);
    }

    #[test]
    fn block_palette_rejects_out_of_range_indices_and_caps_unique_states() {
        let mut storage = BlockStorage::new();
        assert_eq!(
            storage.get_block(SUB_CHUNK_VOLUME),
            Err(WorldError::BlockIndexOutOfRange(SUB_CHUNK_VOLUME))
        );

        for index in 0..(MAX_BLOCK_PALETTE_ENTRIES - 1) {
            storage
                .set_block(index, BlockStateId(index as u32 + 1))
                .unwrap();
        }
        assert_eq!(storage.palette().len(), MAX_BLOCK_PALETTE_ENTRIES);
        assert!(matches!(
            storage.set_block(0, BlockStateId(u32::MAX)),
            Err(WorldError::PaletteLimitExceeded)
        ));
    }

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
        assert!(chunk.set_block(1, -1, 2, BlockStateId(42)).unwrap());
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
                world
                    .set_block(position, BlockStateId(index as u32 + 1))
                    .await
                    .unwrap();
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

    #[tokio::test]
    async fn world_generates_and_registers_chunks_idempotently() {
        let world = World::new(WorldSettings::default()).unwrap();
        let generator = FlatGenerator::new(
            Dimension::Overworld,
            vec![FlatLayer {
                min_y: 0,
                max_y_exclusive: 1,
                block_state: BlockStateId(7),
            }],
        )
        .unwrap();
        let position = ChunkPos::new(-1, 2);

        let first = world.generate_chunk(&generator, position).await.unwrap();
        let second = world.generate_chunk(&generator, position).await.unwrap();
        assert!(Arc::ptr_eq(&first, &second));
        assert_eq!(world.chunk_count().await, 1);
        assert_eq!(
            first.read().await.get_block(0, 0, 0).unwrap(),
            BlockStateId(7)
        );

        let wrong_dimension = FlatGenerator::new(
            Dimension::Nether,
            vec![FlatLayer {
                min_y: 0,
                max_y_exclusive: 1,
                block_state: BlockStateId(1),
            }],
        )
        .unwrap();
        assert!(matches!(
            world
                .generate_chunk(&wrong_dimension, ChunkPos::new(3, 3))
                .await,
            Err(WorldGenerationError::Terrain(
                TerrainError::DimensionMismatch { .. }
            ))
        ));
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
