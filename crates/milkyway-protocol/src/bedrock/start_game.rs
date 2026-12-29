use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{BedrockPacketCodec, START_GAME_PACKET_ID};
use super::version::ProtocolVersion;

pub const MAX_START_GAME_GAME_RULES: usize = 128;
pub const MAX_START_GAME_EXPERIMENTS: usize = 64;
const EMPTY_PLAYER_PROPERTY_NBT: &[u8; 4] = &[0x0A, 0x00, 0x00, 0x00];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SpawnPosition {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GameRuleValue {
    Null,
    Bool(bool),
    Int(i32),
    Float(f32),
}

#[derive(Debug, Clone, PartialEq)]
pub struct GameRule {
    pub name: String,
    pub can_be_modified: bool,
    pub value: GameRuleValue,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LevelExperimentToggle {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LevelSettings {
    pub seed: u64,
    pub spawn_biome_type: i16,
    pub user_defined_biome_name: String,
    pub dimension: i32,
    pub generator_type: i32,
    pub game_type: i32,
    pub hardcore: bool,
    pub difficulty: i32,
    pub default_spawn: SpawnPosition,
    pub achievements_disabled: bool,
    pub editor_world_type: i32,
    pub created_in_editor: bool,
    pub exported_from_editor: bool,
    pub editor_level_migration_version: i8,
    pub day_cycle_stop_time: i32,
    pub education_edition_offer: u32,
    pub education_features_enabled: bool,
    pub education_product_id: String,
    pub rain_level: f32,
    pub lightning_level: f32,
    pub confirmed_platform_locked_content: bool,
    pub multiplayer_game_intent: bool,
    pub lan_broadcast_intent: bool,
    pub xbox_live_broadcast_setting: i32,
    pub platform_broadcast_setting: i32,
    pub commands_enabled: bool,
    pub texture_packs_required: bool,
    pub game_rules: Vec<GameRule>,
    pub experiments: Vec<LevelExperimentToggle>,
    pub experiments_ever_toggled: bool,
    pub bonus_chest_enabled: bool,
    pub start_with_map_enabled: bool,
    pub player_permissions: i8,
    pub server_chunk_tick_range: i32,
    pub has_locked_behavior_pack: bool,
    pub has_locked_resource_pack: bool,
    pub is_from_locked_template: bool,
    pub use_msa_gamertags_only: bool,
    pub is_from_world_template: bool,
    pub world_template_option_locked: bool,
    pub only_spawn_v1_villagers: bool,
    pub persona_disabled: bool,
    pub custom_skins_disabled: bool,
    pub emote_chat_muted: bool,
    pub base_game_version: String,
    pub limited_world_width: i32,
    pub limited_world_depth: i32,
    pub nether_type: bool,
    pub edu_shared_uri_button_name: String,
    pub edu_shared_uri_link: String,
    pub force_experimental_gameplay: Option<bool>,
    pub chat_restriction_level: u8,
    pub disable_player_interactions: bool,
    pub server_editor_connection_policy: i32,
    pub allow_anonymous_block_drops_in_editor_worlds: bool,
}

impl Default for LevelSettings {
    fn default() -> Self {
        Self {
            seed: 0,
            spawn_biome_type: 0,
            user_defined_biome_name: String::new(),
            dimension: 0,
            generator_type: 1,
            game_type: 0,
            hardcore: false,
            difficulty: 1,
            default_spawn: SpawnPosition { x: 0, y: 64, z: 0 },
            achievements_disabled: false,
            editor_world_type: 0,
            created_in_editor: false,
            exported_from_editor: false,
            editor_level_migration_version: 0,
            day_cycle_stop_time: -1,
            education_edition_offer: 0,
            education_features_enabled: false,
            education_product_id: String::new(),
            rain_level: 0.0,
            lightning_level: 0.0,
            confirmed_platform_locked_content: false,
            multiplayer_game_intent: true,
            lan_broadcast_intent: false,
            xbox_live_broadcast_setting: 0,
            platform_broadcast_setting: 0,
            commands_enabled: true,
            texture_packs_required: false,
            game_rules: Vec::new(),
            experiments: Vec::new(),
            experiments_ever_toggled: false,
            bonus_chest_enabled: false,
            start_with_map_enabled: false,
            player_permissions: 0,
            server_chunk_tick_range: 4,
            has_locked_behavior_pack: false,
            has_locked_resource_pack: false,
            is_from_locked_template: false,
            use_msa_gamertags_only: false,
            is_from_world_template: false,
            world_template_option_locked: false,
            only_spawn_v1_villagers: false,
            persona_disabled: false,
            custom_skins_disabled: false,
            emote_chat_muted: false,
            base_game_version: String::new(),
            limited_world_width: 0,
            limited_world_depth: 0,
            nether_type: false,
            edu_shared_uri_button_name: String::new(),
            edu_shared_uri_link: String::new(),
            force_experimental_gameplay: None,
            chat_restriction_level: 0,
            disable_player_interactions: false,
            server_editor_connection_policy: 0,
            allow_anonymous_block_drops_in_editor_worlds: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PlayerMovementSettings {
    pub rewind_history_size: i32,
    pub server_authoritative_block_breaking: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct NetworkPermissions {
    pub server_auth_sound_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ServerTelemetryData {
    pub server_id: String,
    pub scenario_id: String,
    pub world_id: String,
    pub owner_id: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct StartGamePacket {
    pub entity_unique_id: i64,
    pub entity_runtime_id: u64,
    pub game_type: i32,
    pub position: [f32; 3],
    pub pitch: f32,
    pub yaw: f32,
    pub settings: LevelSettings,
    pub level_id: String,
    pub level_name: String,
    pub template_content_identity: String,
    pub is_trial: bool,
    pub movement_settings: PlayerMovementSettings,
    pub level_current_time: u64,
    pub enchantment_seed: i32,
    pub multiplayer_correlation_id: String,
    pub enable_item_stack_net_manager: bool,
    pub server_version: String,
    pub player_property_data: Vec<u8>,
    pub server_block_type_registry_checksum: u64,
    pub world_template_id: [u8; 16],
    pub server_enabled_client_side_generation: bool,
    pub block_network_ids_are_hashes: bool,
    pub network_permissions: NetworkPermissions,
    pub server_telemetry_data: ServerTelemetryData,
}

impl Default for StartGamePacket {
    fn default() -> Self {
        Self {
            entity_unique_id: 1,
            entity_runtime_id: 1,
            game_type: 0,
            position: [0.5, 65.0, 0.5],
            pitch: 0.0,
            yaw: 0.0,
            settings: LevelSettings::default(),
            level_id: String::new(),
            level_name: "MilkyWay".to_owned(),
            template_content_identity: String::new(),
            is_trial: false,
            movement_settings: PlayerMovementSettings::default(),
            level_current_time: 0,
            enchantment_seed: 0,
            multiplayer_correlation_id: String::new(),
            enable_item_stack_net_manager: false,
            server_version: String::new(),
            player_property_data: EMPTY_PLAYER_PROPERTY_NBT.to_vec(),
            server_block_type_registry_checksum: 0,
            world_template_id: [0; 16],
            server_enabled_client_side_generation: false,
            block_network_ids_are_hashes: false,
            network_permissions: NetworkPermissions::default(),
            server_telemetry_data: ServerTelemetryData::default(),
        }
    }
}

impl BedrockPacketCodec for StartGamePacket {
    const ID: u32 = START_GAME_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        validate_packet(self)?;

        writer.write_var_i64(self.entity_unique_id)?;
        writer.write_var_u64(self.entity_runtime_id)?;
        writer.write_var_i32(self.game_type)?;
        for value in self.position {
            writer.write_f32_le(value)?;
        }
        writer.write_f32_le(self.pitch)?;
        writer.write_f32_le(self.yaw)?;
        encode_level_settings(&self.settings, writer)?;
        writer.write_string(&self.level_id)?;
        writer.write_string(&self.level_name)?;
        writer.write_string(&self.template_content_identity)?;
        writer.write_bool(self.is_trial)?;
        writer.write_var_i32(self.movement_settings.rewind_history_size)?;
        writer.write_bool(self.movement_settings.server_authoritative_block_breaking)?;
        writer.write_u64_le(self.level_current_time)?;
        writer.write_var_i32(self.enchantment_seed)?;
        writer.write_var_u32(0)?;
        writer.write_string(&self.multiplayer_correlation_id)?;
        writer.write_bool(self.enable_item_stack_net_manager)?;
        writer.write_string(&self.server_version)?;
        writer.write_slice(EMPTY_PLAYER_PROPERTY_NBT)?;
        writer.write_u64_le(self.server_block_type_registry_checksum)?;
        writer.write_mce_uuid(&self.world_template_id)?;
        writer.write_bool(self.server_enabled_client_side_generation)?;
        writer.write_bool(self.block_network_ids_are_hashes)?;
        writer.write_bool(self.network_permissions.server_auth_sound_enabled)?;
        writer.write_bool(false)?;
        writer.write_string(&self.server_telemetry_data.server_id)?;
        writer.write_string(&self.server_telemetry_data.scenario_id)?;
        writer.write_string(&self.server_telemetry_data.world_id)?;
        writer.write_string(&self.server_telemetry_data.owner_id)?;
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let entity_unique_id = reader.read_var_i64()?;
        let entity_runtime_id = reader.read_var_u64()?;
        let game_type = reader.read_var_i32()?;
        let position = [
            reader.read_f32_le()?,
            reader.read_f32_le()?,
            reader.read_f32_le()?,
        ];
        let pitch = reader.read_f32_le()?;
        let yaw = reader.read_f32_le()?;
        let settings = decode_level_settings(reader)?;
        let level_id = reader.read_string()?;
        let level_name = reader.read_string()?;
        let template_content_identity = reader.read_string()?;
        let is_trial = reader.read_bool()?;
        let movement_settings = PlayerMovementSettings {
            rewind_history_size: reader.read_var_i32()?,
            server_authoritative_block_breaking: reader.read_bool()?,
        };
        let level_current_time = reader.read_u64_le()?;
        let enchantment_seed = reader.read_var_i32()?;
        let block_property_count = read_count(reader, 0)?;
        if block_property_count != 0 {
            return Err(CodecError::InvalidPacketFields(
                "custom block properties are not supported",
            ));
        }
        let multiplayer_correlation_id = reader.read_string()?;
        let enable_item_stack_net_manager = reader.read_bool()?;
        let server_version = reader.read_string()?;
        if reader.read_slice(EMPTY_PLAYER_PROPERTY_NBT.len())? != EMPTY_PLAYER_PROPERTY_NBT {
            return Err(CodecError::InvalidPacketFields(
                "only empty player property NBT is supported",
            ));
        }
        let server_block_type_registry_checksum = reader.read_u64_le()?;
        let world_template_id = reader.read_mce_uuid()?;
        let server_enabled_client_side_generation = reader.read_bool()?;
        let block_network_ids_are_hashes = reader.read_bool()?;
        let network_permissions = NetworkPermissions {
            server_auth_sound_enabled: reader.read_bool()?,
        };
        if reader.read_bool()? {
            return Err(CodecError::InvalidPacketFields(
                "server configuration join info is not supported",
            ));
        }
        let server_telemetry_data = ServerTelemetryData {
            server_id: reader.read_string()?,
            scenario_id: reader.read_string()?,
            world_id: reader.read_string()?,
            owner_id: reader.read_string()?,
        };
        ensure_consumed(reader)?;

        let packet = Self {
            entity_unique_id,
            entity_runtime_id,
            game_type,
            position,
            pitch,
            yaw,
            settings,
            level_id,
            level_name,
            template_content_identity,
            is_trial,
            movement_settings,
            level_current_time,
            enchantment_seed,
            multiplayer_correlation_id,
            enable_item_stack_net_manager,
            server_version,
            player_property_data: EMPTY_PLAYER_PROPERTY_NBT.to_vec(),
            server_block_type_registry_checksum,
            world_template_id,
            server_enabled_client_side_generation,
            block_network_ids_are_hashes,
            network_permissions,
            server_telemetry_data,
        };
        validate_packet(&packet)?;
        Ok(packet)
    }
}

fn encode_level_settings(settings: &LevelSettings, writer: &mut Writer) -> Result<()> {
    if settings.game_rules.len() > MAX_START_GAME_GAME_RULES {
        return Err(CodecError::LengthLimitExceeded {
            length: settings.game_rules.len(),
            limit: MAX_START_GAME_GAME_RULES,
        });
    }
    if settings.experiments.len() > MAX_START_GAME_EXPERIMENTS {
        return Err(CodecError::LengthLimitExceeded {
            length: settings.experiments.len(),
            limit: MAX_START_GAME_EXPERIMENTS,
        });
    }

    writer.write_u64_le(settings.seed)?;
    writer.write_i16_le(settings.spawn_biome_type)?;
    writer.write_string(&settings.user_defined_biome_name)?;
    writer.write_var_i32(settings.dimension)?;
    writer.write_var_i32(settings.generator_type)?;
    writer.write_var_i32(settings.game_type)?;
    writer.write_bool(settings.hardcore)?;
    writer.write_var_i32(settings.difficulty)?;
    writer.write_var_i32(settings.default_spawn.x)?;
    writer.write_var_i32(settings.default_spawn.y)?;
    writer.write_var_i32(settings.default_spawn.z)?;
    writer.write_bool(settings.achievements_disabled)?;
    writer.write_var_i32(settings.editor_world_type)?;
    writer.write_bool(settings.created_in_editor)?;
    writer.write_bool(settings.exported_from_editor)?;
    writer.write_i8(settings.editor_level_migration_version)?;
    writer.write_var_i32(settings.day_cycle_stop_time)?;
    writer.write_var_u32(settings.education_edition_offer)?;
    writer.write_bool(settings.education_features_enabled)?;
    writer.write_string(&settings.education_product_id)?;
    writer.write_f32_le(settings.rain_level)?;
    writer.write_f32_le(settings.lightning_level)?;
    writer.write_bool(settings.confirmed_platform_locked_content)?;
    writer.write_bool(settings.multiplayer_game_intent)?;
    writer.write_bool(settings.lan_broadcast_intent)?;
    writer.write_var_i32(settings.xbox_live_broadcast_setting)?;
    writer.write_var_i32(settings.platform_broadcast_setting)?;
    writer.write_bool(settings.commands_enabled)?;
    writer.write_bool(settings.texture_packs_required)?;
    writer.write_var_u32(settings.game_rules.len() as u32)?;
    for rule in &settings.game_rules {
        writer.write_string(&rule.name)?;
        writer.write_bool(rule.can_be_modified)?;
        match &rule.value {
            GameRuleValue::Null => writer.write_var_u32(0)?,
            GameRuleValue::Bool(value) => {
                writer.write_var_u32(1)?;
                writer.write_bool(*value)?;
            }
            GameRuleValue::Int(value) => {
                writer.write_var_u32(2)?;
                writer.write_i32_le(*value)?;
            }
            GameRuleValue::Float(value) => {
                if !value.is_finite() {
                    return Err(CodecError::InvalidPacketFields(
                        "game rule float must be finite",
                    ));
                }
                writer.write_var_u32(3)?;
                writer.write_f32_le(*value)?;
            }
        }
    }
    writer.write_u32_le(settings.experiments.len() as u32)?;
    for experiment in &settings.experiments {
        writer.write_string(&experiment.name)?;
        writer.write_bool(experiment.enabled)?;
    }
    writer.write_bool(settings.experiments_ever_toggled)?;
    writer.write_bool(settings.bonus_chest_enabled)?;
    writer.write_bool(settings.start_with_map_enabled)?;
    writer.write_i8(settings.player_permissions)?;
    writer.write_i32_le(settings.server_chunk_tick_range)?;
    writer.write_bool(settings.has_locked_behavior_pack)?;
    writer.write_bool(settings.has_locked_resource_pack)?;
    writer.write_bool(settings.is_from_locked_template)?;
    writer.write_bool(settings.use_msa_gamertags_only)?;
    writer.write_bool(settings.is_from_world_template)?;
    writer.write_bool(settings.world_template_option_locked)?;
    writer.write_bool(settings.only_spawn_v1_villagers)?;
    writer.write_bool(settings.persona_disabled)?;
    writer.write_bool(settings.custom_skins_disabled)?;
    writer.write_bool(settings.emote_chat_muted)?;
    writer.write_string(&settings.base_game_version)?;
    writer.write_i32_le(settings.limited_world_width)?;
    writer.write_i32_le(settings.limited_world_depth)?;
    writer.write_bool(settings.nether_type)?;
    writer.write_string(&settings.edu_shared_uri_button_name)?;
    writer.write_string(&settings.edu_shared_uri_link)?;
    match settings.force_experimental_gameplay {
        Some(value) => {
            writer.write_bool(true)?;
            writer.write_bool(value)?;
        }
        None => writer.write_bool(false)?,
    }
    writer.write_u8(settings.chat_restriction_level)?;
    writer.write_bool(settings.disable_player_interactions)?;
    writer.write_var_i32(settings.server_editor_connection_policy)?;
    writer.write_bool(settings.allow_anonymous_block_drops_in_editor_worlds)?;
    Ok(())
}

fn decode_level_settings(reader: &mut Reader<'_>) -> Result<LevelSettings> {
    let seed = reader.read_u64_le()?;
    let spawn_biome_type = reader.read_i16_le()?;
    let user_defined_biome_name = reader.read_string()?;
    let dimension = reader.read_var_i32()?;
    let generator_type = reader.read_var_i32()?;
    let game_type = reader.read_var_i32()?;
    let hardcore = reader.read_bool()?;
    let difficulty = reader.read_var_i32()?;
    let default_spawn = SpawnPosition {
        x: reader.read_var_i32()?,
        y: reader.read_var_i32()?,
        z: reader.read_var_i32()?,
    };
    let achievements_disabled = reader.read_bool()?;
    let editor_world_type = reader.read_var_i32()?;
    let created_in_editor = reader.read_bool()?;
    let exported_from_editor = reader.read_bool()?;
    let editor_level_migration_version = reader.read_i8()?;
    let day_cycle_stop_time = reader.read_var_i32()?;
    let education_edition_offer = reader.read_var_u32()?;
    let education_features_enabled = reader.read_bool()?;
    let education_product_id = reader.read_string()?;
    let rain_level = reader.read_f32_le()?;
    let lightning_level = reader.read_f32_le()?;
    let confirmed_platform_locked_content = reader.read_bool()?;
    let multiplayer_game_intent = reader.read_bool()?;
    let lan_broadcast_intent = reader.read_bool()?;
    let xbox_live_broadcast_setting = reader.read_var_i32()?;
    let platform_broadcast_setting = reader.read_var_i32()?;
    let commands_enabled = reader.read_bool()?;
    let texture_packs_required = reader.read_bool()?;

    let game_rule_count = read_count(reader, MAX_START_GAME_GAME_RULES)?;
    let mut game_rules = Vec::with_capacity(game_rule_count);
    for _ in 0..game_rule_count {
        let name = reader.read_string()?;
        let can_be_modified = reader.read_bool()?;
        let value = match reader.read_var_u32()? {
            0 => GameRuleValue::Null,
            1 => GameRuleValue::Bool(reader.read_bool()?),
            2 => GameRuleValue::Int(reader.read_i32_le()?),
            3 => GameRuleValue::Float(reader.read_f32_le()?),
            _ => {
                return Err(CodecError::InvalidPacketFields(
                    "unknown game rule value variant",
                ))
            }
        };
        game_rules.push(GameRule {
            name,
            can_be_modified,
            value,
        });
    }

    let experiment_count =
        usize::try_from(reader.read_u32_le()?).map_err(|_| CodecError::LengthOverflow)?;
    if experiment_count > MAX_START_GAME_EXPERIMENTS {
        return Err(CodecError::LengthLimitExceeded {
            length: experiment_count,
            limit: MAX_START_GAME_EXPERIMENTS,
        });
    }
    let mut experiments = Vec::with_capacity(experiment_count);
    for _ in 0..experiment_count {
        experiments.push(LevelExperimentToggle {
            name: reader.read_string()?,
            enabled: reader.read_bool()?,
        });
    }
    let experiments_ever_toggled = reader.read_bool()?;
    let bonus_chest_enabled = reader.read_bool()?;
    let start_with_map_enabled = reader.read_bool()?;
    let player_permissions = reader.read_i8()?;
    let server_chunk_tick_range = reader.read_i32_le()?;
    let has_locked_behavior_pack = reader.read_bool()?;
    let has_locked_resource_pack = reader.read_bool()?;
    let is_from_locked_template = reader.read_bool()?;
    let use_msa_gamertags_only = reader.read_bool()?;
    let is_from_world_template = reader.read_bool()?;
    let world_template_option_locked = reader.read_bool()?;
    let only_spawn_v1_villagers = reader.read_bool()?;
    let persona_disabled = reader.read_bool()?;
    let custom_skins_disabled = reader.read_bool()?;
    let emote_chat_muted = reader.read_bool()?;
    let base_game_version = reader.read_string()?;
    let limited_world_width = reader.read_i32_le()?;
    let limited_world_depth = reader.read_i32_le()?;
    let nether_type = reader.read_bool()?;
    let edu_shared_uri_button_name = reader.read_string()?;
    let edu_shared_uri_link = reader.read_string()?;
    let force_experimental_gameplay = if reader.read_bool()? {
        Some(reader.read_bool()?)
    } else {
        None
    };
    let chat_restriction_level = reader.read_u8()?;
    let disable_player_interactions = reader.read_bool()?;
    let server_editor_connection_policy = reader.read_var_i32()?;
    let allow_anonymous_block_drops_in_editor_worlds = reader.read_bool()?;

    Ok(LevelSettings {
        seed,
        spawn_biome_type,
        user_defined_biome_name,
        dimension,
        generator_type,
        game_type,
        hardcore,
        difficulty,
        default_spawn,
        achievements_disabled,
        editor_world_type,
        created_in_editor,
        exported_from_editor,
        editor_level_migration_version,
        day_cycle_stop_time,
        education_edition_offer,
        education_features_enabled,
        education_product_id,
        rain_level,
        lightning_level,
        confirmed_platform_locked_content,
        multiplayer_game_intent,
        lan_broadcast_intent,
        xbox_live_broadcast_setting,
        platform_broadcast_setting,
        commands_enabled,
        texture_packs_required,
        game_rules,
        experiments,
        experiments_ever_toggled,
        bonus_chest_enabled,
        start_with_map_enabled,
        player_permissions,
        server_chunk_tick_range,
        has_locked_behavior_pack,
        has_locked_resource_pack,
        is_from_locked_template,
        use_msa_gamertags_only,
        is_from_world_template,
        world_template_option_locked,
        only_spawn_v1_villagers,
        persona_disabled,
        custom_skins_disabled,
        emote_chat_muted,
        base_game_version,
        limited_world_width,
        limited_world_depth,
        nether_type,
        edu_shared_uri_button_name,
        edu_shared_uri_link,
        force_experimental_gameplay,
        chat_restriction_level,
        disable_player_interactions,
        server_editor_connection_policy,
        allow_anonymous_block_drops_in_editor_worlds,
    })
}

fn validate_packet(packet: &StartGamePacket) -> Result<()> {
    if packet.position.iter().any(|value| !value.is_finite())
        || !packet.pitch.is_finite()
        || !packet.yaw.is_finite()
        || !packet.settings.rain_level.is_finite()
        || !packet.settings.lightning_level.is_finite()
    {
        return Err(CodecError::InvalidPacketFields(
            "StartGame floating-point fields must be finite",
        ));
    }
    if !(0.0..=1.0).contains(&packet.settings.rain_level)
        || !(0.0..=1.0).contains(&packet.settings.lightning_level)
    {
        return Err(CodecError::InvalidPacketFields(
            "rain and lightning levels must be between zero and one",
        ));
    }
    if packet.player_property_data.as_slice() != EMPTY_PLAYER_PROPERTY_NBT {
        return Err(CodecError::InvalidPacketFields(
            "only empty player property NBT is supported",
        ));
    }
    if packet.settings.game_rules.len() > MAX_START_GAME_GAME_RULES {
        return Err(CodecError::LengthLimitExceeded {
            length: packet.settings.game_rules.len(),
            limit: MAX_START_GAME_GAME_RULES,
        });
    }
    if packet.settings.experiments.len() > MAX_START_GAME_EXPERIMENTS {
        return Err(CodecError::LengthLimitExceeded {
            length: packet.settings.experiments.len(),
            limit: MAX_START_GAME_EXPERIMENTS,
        });
    }
    if packet
        .settings
        .game_rules
        .iter()
        .any(|rule| matches!(&rule.value, GameRuleValue::Float(value) if !value.is_finite()))
    {
        return Err(CodecError::InvalidPacketFields(
            "game rule float values must be finite",
        ));
    }
    Ok(())
}

fn read_count(reader: &mut Reader<'_>, limit: usize) -> Result<usize> {
    let count = usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
    if count > limit {
        return Err(CodecError::LengthLimitExceeded {
            length: count,
            limit,
        });
    }
    Ok(count)
}

fn ensure_supported_version(version: ProtocolVersion) -> Result<()> {
    if ProtocolVersion::from_number(version.number()).is_none() {
        return Err(CodecError::UnsupportedProtocolVersion(version.number()));
    }
    Ok(())
}

fn ensure_consumed(reader: &Reader<'_>) -> Result<()> {
    if reader.remaining() != 0 {
        return Err(CodecError::TrailingBytes(reader.remaining()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_game_round_trips_both_supported_protocol_layouts() {
        let packet = StartGamePacket {
            entity_unique_id: -123,
            entity_runtime_id: 456,
            position: [12.5, 70.0, -4.5],
            pitch: 15.0,
            yaw: 90.0,
            settings: LevelSettings {
                seed: 0x0102030405060708,
                dimension: 0,
                generator_type: 1,
                game_type: 0,
                default_spawn: SpawnPosition {
                    x: -10,
                    y: 64,
                    z: 20,
                },
                game_rules: vec![
                    GameRule {
                        name: "doDaylightCycle".to_owned(),
                        can_be_modified: true,
                        value: GameRuleValue::Bool(false),
                    },
                    GameRule {
                        name: "randomTickSpeed".to_owned(),
                        can_be_modified: false,
                        value: GameRuleValue::Int(3),
                    },
                ],
                experiments: vec![LevelExperimentToggle {
                    name: "test".to_owned(),
                    enabled: true,
                }],
                base_game_version: "1.26.70".to_owned(),
                ..LevelSettings::default()
            },
            level_name: "MilkyWay Test".to_owned(),
            multiplayer_correlation_id: "00000000-0000-0000-0000-000000000001".to_owned(),
            server_version: "MilkyWay/0.1.0".to_owned(),
            world_template_id: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
            ..StartGamePacket::default()
        };

        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                StartGamePacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
        }
    }

    #[test]
    fn start_game_rejects_unsupported_property_data_and_non_finite_values() {
        let mut packet = StartGamePacket::default();
        packet.player_property_data.clear();
        assert!(packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default())
            .is_err());

        let mut packet = StartGamePacket::default();
        packet.position[1] = f32::NAN;
        assert!(packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut Writer::default())
            .is_err());
    }

    #[test]
    fn start_game_bounds_experiments_and_game_rules_before_writing() {
        let mut packet = StartGamePacket::default();
        packet.settings.experiments = vec![
            LevelExperimentToggle {
                name: "test".to_owned(),
                enabled: true,
            };
            MAX_START_GAME_EXPERIMENTS + 1
        ];
        let mut writer = Writer::default();
        assert!(packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .is_err());
        assert!(writer.is_empty());
    }
}
