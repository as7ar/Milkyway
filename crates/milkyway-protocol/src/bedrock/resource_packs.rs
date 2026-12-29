use super::binary::{CodecError, Reader, Result, Writer};
use super::packet::{
    BedrockPacketCodec, RESOURCE_PACKS_INFO_PACKET_ID, RESOURCE_PACK_CLIENT_RESPONSE_PACKET_ID,
    RESOURCE_PACK_STACK_PACKET_ID,
};
use super::version::ProtocolVersion;

pub const MAX_RESOURCE_PACKS: usize = 256;
const MAX_PACK_IDS: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackIdVersion {
    pub uuid: [u8; 16],
    pub version: String,
}

impl PackIdVersion {
    fn encode(&self, writer: &mut Writer) -> Result<()> {
        writer.write_mce_uuid(&self.uuid)?;
        writer.write_string(&self.version)
    }

    fn decode(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            uuid: reader.read_mce_uuid()?,
            version: reader.read_string()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackInfo {
    pub id_version: PackIdVersion,
    pub size: u64,
    pub content_key: String,
    pub subpack_name: String,
    pub content_identity: String,
    pub has_scripts: bool,
    pub is_addon_pack: bool,
    pub is_ray_tracing_capable: bool,
    pub cdn_url: String,
}

impl ResourcePackInfo {
    fn encode(&self, writer: &mut Writer) -> Result<()> {
        self.id_version.encode(writer)?;
        writer.write_u64_le(self.size)?;
        writer.write_string(&self.content_key)?;
        writer.write_string(&self.subpack_name)?;
        writer.write_string(&self.content_identity)?;
        writer.write_bool(self.has_scripts)?;
        writer.write_bool(self.is_addon_pack)?;
        writer.write_bool(self.is_ray_tracing_capable)?;
        writer.write_string(&self.cdn_url)
    }

    fn decode(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            id_version: PackIdVersion::decode(reader)?,
            size: reader.read_u64_le()?,
            content_key: reader.read_string()?,
            subpack_name: reader.read_string()?,
            content_identity: reader.read_string()?,
            has_scripts: reader.read_bool()?,
            is_addon_pack: reader.read_bool()?,
            is_ray_tracing_capable: reader.read_bool()?,
            cdn_url: reader.read_string()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePacksInfoPacket {
    pub resource_pack_required: bool,
    pub has_addon_packs: bool,
    pub has_scripts: bool,
    pub force_disable_vibrant_visuals: bool,
    pub world_template: PackIdVersion,
    pub resource_packs: Vec<ResourcePackInfo>,
}

impl Default for ResourcePacksInfoPacket {
    fn default() -> Self {
        Self {
            resource_pack_required: false,
            has_addon_packs: false,
            has_scripts: false,
            force_disable_vibrant_visuals: false,
            world_template: PackIdVersion {
                uuid: [0; 16],
                version: String::new(),
            },
            resource_packs: Vec::new(),
        }
    }
}

impl BedrockPacketCodec for ResourcePacksInfoPacket {
    const ID: u32 = RESOURCE_PACKS_INFO_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        validate_count(self.resource_packs.len(), MAX_RESOURCE_PACKS)?;
        writer.write_bool(self.resource_pack_required)?;
        writer.write_bool(self.has_addon_packs)?;
        writer.write_bool(self.has_scripts)?;
        writer.write_bool(self.force_disable_vibrant_visuals)?;
        self.world_template.encode(writer)?;
        writer.write_var_u32(self.resource_packs.len() as u32)?;
        for pack in &self.resource_packs {
            pack.encode(writer)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let resource_pack_required = reader.read_bool()?;
        let has_addon_packs = reader.read_bool()?;
        let has_scripts = reader.read_bool()?;
        let force_disable_vibrant_visuals = reader.read_bool()?;
        let world_template = PackIdVersion::decode(reader)?;
        let count = read_count(reader, MAX_RESOURCE_PACKS)?;
        let mut resource_packs = Vec::with_capacity(count);
        for _ in 0..count {
            resource_packs.push(ResourcePackInfo::decode(reader)?);
        }
        ensure_consumed(reader)?;
        Ok(Self {
            resource_pack_required,
            has_addon_packs,
            has_scripts,
            force_disable_vibrant_visuals,
            world_template,
            resource_packs,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackStackEntry {
    pub pack_id: String,
    pub version: String,
    pub subpack_name: String,
}

impl ResourcePackStackEntry {
    fn encode(&self, writer: &mut Writer) -> Result<()> {
        writer.write_string(&self.pack_id)?;
        writer.write_string(&self.version)?;
        writer.write_string(&self.subpack_name)
    }

    fn decode(reader: &mut Reader<'_>) -> Result<Self> {
        Ok(Self {
            pack_id: reader.read_string()?,
            version: reader.read_string()?,
            subpack_name: reader.read_string()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExperimentToggle {
    pub name: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackStackPacket {
    pub texture_pack_required: bool,
    pub texture_packs: Vec<ResourcePackStackEntry>,
    pub base_game_version: String,
    pub experiments: Vec<ExperimentToggle>,
    pub experiments_ever_toggled: bool,
    pub editor_pack_types: u8,
}

impl Default for ResourcePackStackPacket {
    fn default() -> Self {
        Self {
            texture_pack_required: false,
            texture_packs: Vec::new(),
            base_game_version: String::new(),
            experiments: Vec::new(),
            experiments_ever_toggled: false,
            editor_pack_types: 0,
        }
    }
}

impl BedrockPacketCodec for ResourcePackStackPacket {
    const ID: u32 = RESOURCE_PACK_STACK_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        validate_count(self.texture_packs.len(), MAX_PACK_IDS)?;
        validate_count(self.experiments.len(), MAX_PACK_IDS)?;
        if version == ProtocolVersion::V1_26_60 && self.editor_pack_types != 0 {
            return Err(CodecError::VersionFieldMismatch {
                field: "editor_pack_types",
                protocol: version.number(),
            });
        }
        if self.editor_pack_types & !0x03 != 0 {
            return Err(CodecError::InvalidPacketFields(
                "editor_pack_types contains reserved bits",
            ));
        }

        writer.write_bool(self.texture_pack_required)?;
        writer.write_var_u32(self.texture_packs.len() as u32)?;
        for pack in &self.texture_packs {
            pack.encode(writer)?;
        }
        writer.write_string(&self.base_game_version)?;
        writer.write_u32_le(self.experiments.len() as u32)?;
        for experiment in &self.experiments {
            writer.write_string(&experiment.name)?;
            writer.write_bool(experiment.enabled)?;
        }
        writer.write_bool(self.experiments_ever_toggled)?;
        if version == ProtocolVersion::V1_26_60 {
            writer.write_bool(false)?;
        } else {
            writer.write_u8(self.editor_pack_types)?;
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let texture_pack_required = reader.read_bool()?;
        let count = read_count(reader, MAX_PACK_IDS)?;
        let mut texture_packs = Vec::with_capacity(count);
        for _ in 0..count {
            texture_packs.push(ResourcePackStackEntry::decode(reader)?);
        }
        let base_game_version = reader.read_string()?;
        let experiment_count =
            usize::try_from(reader.read_u32_le()?).map_err(|_| CodecError::LengthOverflow)?;
        if experiment_count > MAX_PACK_IDS {
            return Err(CodecError::LengthLimitExceeded {
                length: experiment_count,
                limit: MAX_PACK_IDS,
            });
        }
        let mut experiments = Vec::with_capacity(experiment_count);
        for _ in 0..experiment_count {
            experiments.push(ExperimentToggle {
                name: reader.read_string()?,
                enabled: reader.read_bool()?,
            });
        }
        let experiments_ever_toggled = reader.read_bool()?;
        let editor_pack_types = if version == ProtocolVersion::V1_26_60 {
            if reader.read_bool()? {
                return Err(CodecError::VersionFieldMismatch {
                    field: "editor_pack_types",
                    protocol: version.number(),
                });
            }
            0
        } else {
            let flags = reader.read_u8()?;
            if flags & !0x03 != 0 {
                return Err(CodecError::InvalidPacketFields(
                    "editor_pack_types contains reserved bits",
                ));
            }
            flags
        };
        ensure_consumed(reader)?;
        Ok(Self {
            texture_pack_required,
            texture_packs,
            base_game_version,
            experiments,
            experiments_ever_toggled,
            editor_pack_types,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourcePackClientResponse {
    Cancel,
    Downloading { pack_ids: Vec<String> },
    DownloadingFinished,
    ResourcePackStackFinished,
}

impl ResourcePackClientResponse {
    fn variant(&self) -> u32 {
        match self {
            Self::Cancel => 0,
            Self::Downloading { .. } => 1,
            Self::DownloadingFinished => 2,
            Self::ResourcePackStackFinished => 3,
        }
    }

    fn as_wire_str(&self) -> &'static str {
        match self {
            Self::Cancel => "cancel",
            Self::Downloading { .. } => "downloading",
            Self::DownloadingFinished => "downloadingfinished",
            Self::ResourcePackStackFinished => "resourcepackstackfinished",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResourcePackClientResponsePacket {
    pub response: ResourcePackClientResponse,
}

impl BedrockPacketCodec for ResourcePackClientResponsePacket {
    const ID: u32 = RESOURCE_PACK_CLIENT_RESPONSE_PACKET_ID;

    fn encode_payload(&self, version: ProtocolVersion, writer: &mut Writer) -> Result<()> {
        ensure_supported_version(version)?;
        writer.write_var_u32(self.response.variant())?;
        writer.write_string(self.response.as_wire_str())?;
        if let ResourcePackClientResponse::Downloading { pack_ids } = &self.response {
            validate_count(pack_ids.len(), MAX_PACK_IDS)?;
            writer.write_var_u32(pack_ids.len() as u32)?;
            for pack_id in pack_ids {
                writer.write_string(pack_id)?;
            }
        }
        Ok(())
    }

    fn decode_payload(version: ProtocolVersion, reader: &mut Reader<'_>) -> Result<Self> {
        ensure_supported_version(version)?;
        let variant = reader.read_var_u32()?;
        let response_name = reader.read_string()?;
        let response = match (variant, response_name.as_str()) {
            (0, "cancel") => ResourcePackClientResponse::Cancel,
            (1, "downloading") => {
                let count = read_count(reader, MAX_PACK_IDS)?;
                let mut pack_ids = Vec::with_capacity(count);
                for _ in 0..count {
                    pack_ids.push(reader.read_string()?);
                }
                ResourcePackClientResponse::Downloading { pack_ids }
            }
            (2, "downloadingfinished") => ResourcePackClientResponse::DownloadingFinished,
            (3, "resourcepackstackfinished") => {
                ResourcePackClientResponse::ResourcePackStackFinished
            }
            _ => {
                return Err(CodecError::InvalidPacketFields(
                    "unknown or mismatched resource pack response",
                ))
            }
        };
        ensure_consumed(reader)?;
        Ok(Self { response })
    }
}

fn validate_count(count: usize, limit: usize) -> Result<()> {
    if count > limit {
        return Err(CodecError::LengthLimitExceeded {
            length: count,
            limit,
        });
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
    fn resource_packs_info_round_trips_empty_and_populated_pack_lists() {
        let mut packet = ResourcePacksInfoPacket::default();
        packet.resource_pack_required = true;
        packet.world_template.version = "1.0.0".to_owned();
        packet.resource_packs.push(ResourcePackInfo {
            id_version: PackIdVersion {
                uuid: [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15],
                version: "2.1.0".to_owned(),
            },
            size: 0x0102030405060708,
            content_key: "key".to_owned(),
            subpack_name: "sub".to_owned(),
            content_identity: "identity".to_owned(),
            has_scripts: true,
            is_addon_pack: false,
            is_ray_tracing_capable: true,
            cdn_url: "https://cdn.invalid/pack".to_owned(),
        });

        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                ResourcePacksInfoPacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
        }
    }

    #[test]
    fn resource_pack_stack_is_versioned_and_round_trips_experiments() {
        let packet = ResourcePackStackPacket {
            texture_pack_required: true,
            texture_packs: vec![ResourcePackStackEntry {
                pack_id: "00000000-0000-0000-0000-000000000001".to_owned(),
                version: "1.0.0".to_owned(),
                subpack_name: String::new(),
            }],
            base_game_version: "1.26.70".to_owned(),
            experiments: vec![ExperimentToggle {
                name: "test_experiment".to_owned(),
                enabled: true,
            }],
            experiments_ever_toggled: true,
            editor_pack_types: 2,
        };

        let mut writer = Writer::default();
        assert!(matches!(
            packet.encode_payload(ProtocolVersion::V1_26_60, &mut writer),
            Err(CodecError::VersionFieldMismatch { .. })
        ));
        assert!(writer.is_empty());

        for version in [ProtocolVersion::V1_26_60, ProtocolVersion::V1_26_70] {
            let packet = ResourcePackStackPacket {
                editor_pack_types: if version == ProtocolVersion::V1_26_60 {
                    0
                } else {
                    2
                },
                ..packet.clone()
            };
            let mut writer = Writer::default();
            packet.encode_payload(version, &mut writer).unwrap();
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                ResourcePackStackPacket::decode_payload(version, &mut reader).unwrap(),
                packet
            );
        }
    }

    #[test]
    fn resource_pack_responses_round_trip_and_reject_unknown_variants() {
        let responses = [
            ResourcePackClientResponse::Cancel,
            ResourcePackClientResponse::Downloading {
                pack_ids: vec!["pack-id".to_owned()],
            },
            ResourcePackClientResponse::DownloadingFinished,
            ResourcePackClientResponse::ResourcePackStackFinished,
        ];
        for response in responses {
            let packet = ResourcePackClientResponsePacket { response };
            let mut writer = Writer::default();
            packet
                .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
                .unwrap();
            let mut reader = Reader::new(writer.as_slice());
            assert_eq!(
                ResourcePackClientResponsePacket::decode_payload(
                    ProtocolVersion::V1_26_70,
                    &mut reader,
                )
                .unwrap(),
                packet
            );
        }

        let mut writer = Writer::default();
        writer.write_string("Unknown").unwrap();
        let mut reader = Reader::new(writer.as_slice());
        assert!(ResourcePackClientResponsePacket::decode_payload(
            ProtocolVersion::V1_26_70,
            &mut reader
        )
        .is_err());
    }

    #[test]
    fn resource_pack_response_matches_the_wire_discriminant_and_string() {
        let packet = ResourcePackClientResponsePacket {
            response: ResourcePackClientResponse::DownloadingFinished,
        };
        let mut writer = Writer::default();
        packet
            .encode_payload(ProtocolVersion::V1_26_70, &mut writer)
            .unwrap();
        assert_eq!(
            writer.as_slice(),
            &[
                2, 19, b'd', b'o', b'w', b'n', b'l', b'o', b'a', b'd', b'i', b'n', b'g', b'f',
                b'i', b'n', b'i', b's', b'h', b'e', b'd'
            ]
        );

        let mut reader = Reader::new(&[
            1, 19, b'd', b'o', b'w', b'n', b'l', b'o', b'a', b'd', b'i', b'n', b'g', b'f', b'i',
            b'n', b'i', b's', b'h', b'e', b'd',
        ]);
        assert!(ResourcePackClientResponsePacket::decode_payload(
            ProtocolVersion::V1_26_70,
            &mut reader
        )
        .is_err());
    }

    #[test]
    fn resource_pack_array_counts_are_bounded_before_allocation() {
        let mut writer = Writer::default();
        writer.write_bool(false).unwrap();
        writer.write_bool(false).unwrap();
        writer.write_bool(false).unwrap();
        writer.write_bool(false).unwrap();
        writer.write_uuid(&[0; 16]).unwrap();
        writer.write_string("").unwrap();
        writer
            .write_var_u32((MAX_RESOURCE_PACKS as u32) + 1)
            .unwrap();
        let mut reader = Reader::new(writer.as_slice());
        assert!(matches!(
            ResourcePacksInfoPacket::decode_payload(ProtocolVersion::V1_26_70, &mut reader),
            Err(CodecError::LengthLimitExceeded { .. })
        ));
    }
}
