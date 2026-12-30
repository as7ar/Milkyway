use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::mpsc;

const OUTBOX_CAPACITY: usize = 64;

/// Bounded per-player message queues shared by sessions and plugins.
#[derive(Debug, Clone, Default)]
pub struct ChatHub {
    outboxes: Arc<Mutex<HashMap<String, mpsc::Sender<String>>>>,
}

impl ChatHub {
    /// Registers a player and returns the queue its session must drain.
    pub fn join(&self, xuid: &str) -> mpsc::Receiver<String> {
        let (sender, receiver) = mpsc::channel(OUTBOX_CAPACITY);
        self.outboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(xuid.to_owned(), sender);
        receiver
    }

    /// Removes a player's queue.
    pub fn leave(&self, xuid: &str) {
        self.outboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(xuid);
    }

    /// Queues a message for one player, or for everyone when `target` is `None`.
    pub fn deliver(&self, target: Option<&str>, message: &str) {
        if message.is_empty() {
            return;
        }
        let outboxes = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        for (xuid, sender) in outboxes.iter() {
            if target.is_some_and(|target| target != xuid) {
                continue;
            }
            let _ = sender.try_send(message.to_owned());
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

        hub.deliver(Some("2"), "private");
        hub.deliver(None, "public");

        assert_eq!(first.try_recv().as_deref(), Ok("public"));
        assert_eq!(second.try_recv().as_deref(), Ok("private"));
        assert_eq!(second.try_recv().as_deref(), Ok("public"));
    }
}
