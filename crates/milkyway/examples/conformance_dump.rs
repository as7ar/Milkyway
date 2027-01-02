use milkyway::GameWorld;
use milkyway_entity::Vec3;
use milkyway_protocol::bedrock::*;
use milkyway_world::*;

fn emit<P: BedrockPacketCodec>(version: ProtocolVersion, packet: &P) {
    let mut writer = Writer::new(16 * 1024 * 1024);
    packet.encode_payload(version, &mut writer).unwrap();
    print_line(version, P::ID, &writer.into_inner());
}

fn print_line(version: ProtocolVersion, id: u32, payload: &[u8]) {
    let hex: String = payload.iter().map(|byte| format!("{byte:02x}")).collect();
    println!("{} {} {}", version.number(), id, hex);
}

#[tokio::main]
async fn main() {
    let selected = std::env::args().nth(1).and_then(|value| value.parse().ok()).unwrap_or(2259);
    if let Some(version) = ProtocolVersion::from_number(selected) {
        emit(version, &NetworkSettingsPacket {
            compression_threshold: 256,
            compression_algorithm: PacketCompressionAlgorithm::Zlib,
            client_throttle_enabled: false,
            client_throttle_threshold: 0,
            client_throttle_scalar: 0.0,
            sctp_recovery_profile: (version.number() >= 2259).then_some(SctpRecoveryProfile::Default),
        });
        emit(version, &DisconnectPacket {
            reason: 49,
            hide_disconnect_reason: false,
            messages: Some(DisconnectMessages {
                message: "test".to_owned(),
                filtered_message: String::new(),
            }),
        });
        emit(version, &ServerToClientHandshakePacket { token: "a.b.c".to_owned() });
        emit(version, &PlayStatusPacket { status: PlayStatus::LoginSuccess });
        emit(version, &ResourcePacksInfoPacket::default());
        emit(version, &ResourcePackStackPacket {
            base_game_version: version.game_version().to_owned(),
            ..ResourcePackStackPacket::default()
        });
        emit(version, &StartGamePacket::default());
        emit(version, &TextPacket::raw("server"));
        print_line(
            version,
            u32::from(AVAILABLE_COMMANDS_PACKET_ID),
            &encode_available_commands(version, &[("place".to_owned(), "desc".to_owned())]).unwrap(),
        );
        print_line(
            version,
            u32::from(UPDATE_BLOCK_PACKET_ID),
            &encode_update_block([-1, 64, 2], 3_690_217_760).unwrap(),
        );
        print_line(
            version,
            u32::from(LEVEL_EVENT_PACKET_ID),
            &encode_level_event(LEVEL_EVENT_START_CRACKING, [-1, 64, 2], 436).unwrap(),
        );
        let item = ItemStack { item_id: 3, count: 5, block_hash: 3_690_217_760, stack_id: 7 };
        let change = StackChange { container: CONTAINER_HOTBAR, slot: 1, count: 5, stack_id: 7 };
        for (id, payload) in [
            (INVENTORY_CONTENT_PACKET_ID, encode_inventory_content(INVENTORY_WINDOW_ID, &[Some(item), None])),
            (INVENTORY_SLOT_PACKET_ID, encode_inventory_slot(INVENTORY_WINDOW_ID, 1, Some(&item))),
            (ITEM_STACK_RESPONSE_PACKET_ID, encode_item_stack_response(-1, Some(&[change]))),
            (CONTAINER_OPEN_PACKET_ID, encode_open_inventory([0, 64, 0])),
        ] {
            print_line(version, u32::from(id), &payload.unwrap());
        }
        emit(version, &TextPacket {
            text_type: TEXT_TYPE_CHAT,
            source_name: "ASTAR".to_owned(),
            message: "hi".to_owned(),
            xuid: "1".to_owned(),
        });
        for &(id, payload) in pre_start_game_packets() {
            print_line(version, u32::from(id), payload);
        }
        for &(id, payload) in initial_registry_packets(version).unwrap() {
            print_line(version, u32::from(id), payload);
        }
        emit(version, &ChunkRadiusUpdatedPacket { radius: 2 });
        emit(version, &NetworkChunkPublisherUpdatePacket {
            position: [0, 65, 0],
            radius: 80,
            saved_chunks: Vec::new(),
        });
        let world = GameWorld::new(WorldSettings::default()).unwrap();
        let chunks = world.chunk_packets_around(Vec3 { x: 0.5, y: 65.0, z: 0.5 }, 0).await.unwrap();
        emit(version, &chunks[0]);
        let player = PlayerView {
            uuid: [1; 16],
            runtime_id: 2,
            unique_id: 2,
            name: "ASTAR".to_owned(),
            xuid: "1".to_owned(),
            position: [0.5, 64.0, 0.5],
            pitch: 10.0,
            yaw: -90.0,
            head_yaw: -90.0,
            on_ground: true,
        };
        for (id, payload) in [
            (PLAYER_LIST_PACKET_ID, encode_player_list_add(&player)),
            (ADD_PLAYER_PACKET_ID, encode_add_player(&player)),
            (MOVE_ACTOR_ABSOLUTE_PACKET_ID, encode_move_actor(&player)),
            (REMOVE_ACTOR_PACKET_ID, encode_remove_actor(2)),
            (PLAYER_LIST_PACKET_ID, encode_player_list_remove(&player.uuid)),
        ] {
            print_line(version, u32::from(id), &payload.unwrap());
        }
        for (id, payload) in initial_player_state_packets(1, 1).unwrap() {
            print_line(version, u32::from(id), &payload);
        }
        emit(version, &PlayStatusPacket { status: PlayStatus::PlayerSpawn });
        emit(version, &CorrectPlayerMovePredictionPacket {
            position: [0.0, 65.0, 0.0],
            position_delta: [0.0; 3],
            rotation: [0.0; 2],
            on_ground: true,
            tick: 1,
        });
    }
}
