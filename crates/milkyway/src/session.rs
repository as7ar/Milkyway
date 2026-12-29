use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::RwLock;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlayerSession {
    xuid: String,
    display_name: Option<String>,
    network_id: String,
    protocol_version: u32,
}

impl PlayerSession {
    pub fn new(
        xuid: String,
        display_name: Option<String>,
        network_id: String,
        protocol_version: u32,
    ) -> Result<Self, SessionError> {
        if xuid.is_empty() || network_id.is_empty() || protocol_version == 0 {
            return Err(SessionError::InvalidIdentity);
        }
        Ok(Self {
            xuid,
            display_name,
            network_id,
            protocol_version,
        })
    }

    pub fn xuid(&self) -> &str {
        &self.xuid
    }

    pub fn display_name(&self) -> Option<&str> {
        self.display_name.as_deref()
    }

    pub fn network_id(&self) -> &str {
        &self.network_id
    }

    pub const fn protocol_version(&self) -> u32 {
        self.protocol_version
    }
}

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum SessionError {
    #[error("player session identity is incomplete")]
    InvalidIdentity,
    #[error("player {0} already has an active session")]
    AlreadyConnected(String),
    #[error("active player session limit of {limit} has been reached")]
    SessionLimitExceeded { limit: usize },
    #[error("player {0} does not have an active session")]
    NotConnected(String),
    #[error("player session limit must be greater than zero")]
    InvalidSessionLimit,
}

#[derive(Debug, Clone)]
pub struct PlayerSessionRegistry {
    max_sessions: usize,
    sessions: Arc<RwLock<HashMap<String, PlayerSession>>>,
}

impl PlayerSessionRegistry {
    pub fn new(max_sessions: usize) -> Result<Self, SessionError> {
        if max_sessions == 0 {
            return Err(SessionError::InvalidSessionLimit);
        }
        Ok(Self {
            max_sessions,
            sessions: Arc::new(RwLock::new(HashMap::new())),
        })
    }

    pub async fn insert(&self, session: PlayerSession) -> Result<(), SessionError> {
        let mut sessions = self.sessions.write().await;
        if sessions.contains_key(session.xuid()) {
            return Err(SessionError::AlreadyConnected(session.xuid.clone()));
        }
        if sessions.len() >= self.max_sessions {
            return Err(SessionError::SessionLimitExceeded {
                limit: self.max_sessions,
            });
        }
        sessions.insert(session.xuid.clone(), session);
        Ok(())
    }

    pub async fn get(&self, xuid: &str) -> Option<PlayerSession> {
        self.sessions.read().await.get(xuid).cloned()
    }

    pub async fn remove(&self, xuid: &str) -> Option<PlayerSession> {
        self.sessions.write().await.remove(xuid)
    }

    pub async fn remove_connection(&self, network_id: &str) -> Option<PlayerSession> {
        let mut sessions = self.sessions.write().await;
        let xuid = sessions
            .iter()
            .find(|(_, session)| session.network_id() == network_id)
            .map(|(xuid, _)| xuid.clone())?;
        sessions.remove(&xuid)
    }

    pub async fn len(&self) -> usize {
        self.sessions.read().await.len()
    }

    pub async fn is_empty(&self) -> bool {
        self.sessions.read().await.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session(xuid: &str, network_id: &str) -> PlayerSession {
        PlayerSession::new(
            xuid.to_owned(),
            Some("MilkyWayTest".to_owned()),
            network_id.to_owned(),
            2259,
        )
        .unwrap()
    }

    #[tokio::test]
    async fn registers_and_removes_player_sessions() {
        let registry = PlayerSessionRegistry::new(2).unwrap();
        registry.insert(session("xuid-1", "connection-1")).await.unwrap();

        let registered = registry.get("xuid-1").await.unwrap();
        assert_eq!(registered.display_name(), Some("MilkyWayTest"));
        assert_eq!(registered.protocol_version(), 2259);

        assert_eq!(registry.remove("xuid-1").await.unwrap().network_id(), "connection-1");
        assert!(registry.is_empty().await);
    }

    #[tokio::test]
    async fn rejects_duplicate_accounts_and_enforces_capacity() {
        let registry = PlayerSessionRegistry::new(1).unwrap();
        registry.insert(session("xuid-1", "connection-1")).await.unwrap();

        assert_eq!(
            registry.insert(session("xuid-1", "connection-2")).await.unwrap_err(),
            SessionError::AlreadyConnected("xuid-1".to_owned())
        );
        assert_eq!(
            registry.insert(session("xuid-2", "connection-3")).await.unwrap_err(),
            SessionError::SessionLimitExceeded { limit: 1 }
        );
    }

    #[test]
    fn rejects_zero_capacity_and_incomplete_identity() {
        assert_eq!(
            PlayerSessionRegistry::new(0).unwrap_err(),
            SessionError::InvalidSessionLimit
        );
        assert_eq!(
            PlayerSession::new(String::new(), None, "connection".to_owned(), 2259).unwrap_err(),
            SessionError::InvalidIdentity
        );
    }
}
