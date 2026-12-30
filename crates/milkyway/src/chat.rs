use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc;

const OUTBOX_CAPACITY: usize = 256;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outbound {
    Message(String),
    Kick(String),
    Block { position: [i32; 3], hash: u32 },
}

#[derive(Debug, Clone, Default)]
pub struct ChatHub {
    outboxes: Arc<Mutex<HashMap<String, mpsc::Sender<Outbound>>>>,
}

impl ChatHub {
    pub fn join(&self, xuid: &str) -> mpsc::Receiver<Outbound> {
        let (sender, receiver) = mpsc::channel(OUTBOX_CAPACITY);
        self.outboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(xuid.to_owned(), sender);
        receiver
    }

    pub fn leave(&self, xuid: &str) {
        self.outboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(xuid);
    }

    pub fn deliver(&self, target: Option<&str>, outbound: Outbound) {
        let outboxes = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        for (xuid, sender) in outboxes.iter() {
            if target.is_some_and(|target| target != xuid) {
                continue;
            }
            let _ = sender.try_send(outbound.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delivers_to_one_player_or_everyone() {
        let hub = ChatHub::default();
        let mut first = hub.join("1");
        let mut second = hub.join("2");

        hub.deliver(Some("2"), Outbound::Message("private".to_owned()));
        hub.deliver(None, Outbound::Message("public".to_owned()));

        assert_eq!(first.try_recv(), Ok(Outbound::Message("public".to_owned())));
        assert_eq!(second.try_recv(), Ok(Outbound::Message("private".to_owned())));
        assert_eq!(second.try_recv(), Ok(Outbound::Message("public".to_owned())));
    }
}
