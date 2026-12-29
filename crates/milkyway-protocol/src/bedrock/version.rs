#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ProtocolVersion(pub u32);

impl ProtocolVersion {
    pub const V1_26_60: Self = Self(2225);
    pub const V1_26_70: Self = Self(2259);

    pub const fn number(self) -> u32 {
        self.0
    }

    pub const fn from_number(number: u32) -> Option<Self> {
        match number {
            2225 => Some(Self::V1_26_60),
            2259 => Some(Self::V1_26_70),
            _ => None,
        }
    }

    pub const fn game_version(self) -> &'static str {
        match self.0 {
            2225 => "1.26.60",
            2259 => "1.26.70",
            _ => "unknown",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_only_explicitly_supported_protocol_versions() {
        assert_eq!(
            ProtocolVersion::from_number(2225),
            Some(ProtocolVersion::V1_26_60)
        );
        assert_eq!(
            ProtocolVersion::from_number(2259),
            Some(ProtocolVersion::V1_26_70)
        );
        assert_eq!(ProtocolVersion::from_number(2272), None);
    }
}
