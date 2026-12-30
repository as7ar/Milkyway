use super::ProtocolVersion;

const PRE_START_GAME: &[(u16, &[u8])] = &[
    (313, include_bytes!("../../data/bedrock/common/jigsaw_structure_data.bin")),
    (337, include_bytes!("../../data/bedrock/common/voxel_shapes.bin")),
];
const EMPTY_CREATIVE_CONTENT: &[u8] = &[0, 0];

const V1_26_60: &'static [(u16, &'static [u8])] = &[
    (162, include_bytes!("../../data/bedrock/1.26.60/item_registry.bin")),
    (145, EMPTY_CREATIVE_CONTENT),
    (122, include_bytes!("../../data/bedrock/1.26.60/biome_definition_list.bin")),
    (119, include_bytes!("../../data/bedrock/1.26.60/available_actor_identifiers.bin")),
];

const V1_26_70: &'static [(u16, &'static [u8])] = &[
    (162, include_bytes!("../../data/bedrock/1.26.70/item_registry.bin")),
    (145, EMPTY_CREATIVE_CONTENT),
    (122, include_bytes!("../../data/bedrock/1.26.70/biome_definition_list.bin")),
    (119, include_bytes!("../../data/bedrock/1.26.70/available_actor_identifiers.bin")),
];

pub fn pre_start_game_packets() -> &'static [(u16, &'static [u8])] {
    PRE_START_GAME
}

pub fn initial_registry_packets(version: ProtocolVersion) -> Option<&'static [(u16, &'static [u8])]> {
    match version {
        ProtocolVersion::V1_26_60 => Some(V1_26_60),
        ProtocolVersion::V1_26_70 => Some(V1_26_70),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bedrock::{BedrockBatch, BedrockPacket};

    #[test]
    fn provides_complete_version_specific_registry_payloads() {
        let expected_ids = [162, 145, 122, 119];
        let versions = [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70];
        let payloads = versions.map(|version| {
            let packets = initial_registry_packets(version).unwrap();
            assert_eq!(
                packets.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
                expected_ids
            );
            assert!(packets.iter().all(|(_, payload)| !payload.is_empty()));

            let encoded = BedrockBatch::from_packets(
                packets
                    .iter()
                    .map(|(id, payload)| BedrockPacket::new(*id, payload.to_vec()).unwrap())
                    .collect(),
            )
            .encode()
            .unwrap();
            let decoded = BedrockBatch::decode(&encoded).unwrap();
            assert_eq!(decoded.packets().len(), expected_ids.len());
            for (packet, (expected_id, expected_payload)) in
                decoded.packets().iter().zip(packets.iter())
            {
                assert_eq!(packet.id, *expected_id);
                assert_eq!(packet.payload, *expected_payload);
            }

            packets.iter().map(|(_, payload)| payload.len()).collect::<Vec<_>>()
        });

        assert_ne!(payloads[0], payloads[1]);
    }

    #[test]
    fn rejects_versions_without_captured_registry_data() {
        assert!(initial_registry_packets(ProtocolVersion(2272)).is_none());
    }
}
