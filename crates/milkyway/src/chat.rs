use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use milkyway_protocol::bedrock::PlayerView;
use tokio::sync::mpsc;

const OUTBOX_CAPACITY: usize = 1024;
const RELIABLE_HEADROOM: usize = OUTBOX_CAPACITY / 4;

#[derive(Debug, Clone, PartialEq)]
pub enum Outbound {
    Message(String),
    Kick(String),
    Block { position: [i32; 3], hash: u32 },
    LevelEvent { event: i32, position: [i32; 3], data: i32 },
    Spawn(Arc<PlayerView>),
    Move(Arc<PlayerView>),
    Despawn { uuid: [u8; 16], unique_id: i64 },
}

#[derive(Debug)]
struct Member {
    outbox: mpsc::Sender<Outbound>,
    view: Option<Arc<PlayerView>>,
}

#[derive(Debug, Clone, Default)]
pub struct ChatHub {
    outboxes: Arc<Mutex<HashMap<String, Member>>>,
}

impl ChatHub {
    pub fn join(&self, xuid: &str) -> mpsc::Receiver<Outbound> {
        let (outbox, receiver) = mpsc::channel(OUTBOX_CAPACITY);
        self.outboxes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(xuid.to_owned(), Member { outbox, view: None });
        receiver
    }

    pub fn show(&self, view: PlayerView) {
        let view = Arc::new(view);
        let mut members = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(outbox) = members.get(&view.xuid).map(|member| member.outbox.clone()) else {
            return;
        };
        for (xuid, member) in members.iter() {
            if *xuid == view.xuid {
                continue;
            }
            if let Some(other) = &member.view {
                let _ = outbox.try_send(Outbound::Spawn(other.clone()));
            }
            let _ = member.outbox.try_send(Outbound::Spawn(view.clone()));
        }
        if let Some(member) = members.get_mut(&view.xuid) {
            member.view = Some(view);
        }
    }

    pub fn relocate(&self, xuid: &str, position: [f32; 3], rotation: [f32; 3], on_ground: bool) {
        let mut members = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(view) = members.get_mut(xuid).and_then(|member| member.view.as_mut()) else {
            return;
        };
        let [pitch, yaw, head_yaw] = rotation;
        let mut next = PlayerView::clone(view);
        next.position = position;
        next.pitch = pitch;
        next.yaw = yaw;
        next.head_yaw = head_yaw;
        next.on_ground = on_ground;
        if next == **view {
            return;
        }
        let next = Arc::new(next);
        *view = next.clone();
        for (other, member) in members.iter() {
            if other != xuid && member.outbox.capacity() > RELIABLE_HEADROOM {
                let _ = member.outbox.try_send(Outbound::Move(next.clone()));
            }
        }
    }

    pub fn leave(&self, xuid: &str) {
        let mut members = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(view) = members.remove(xuid).and_then(|member| member.view) else {
            return;
        };
        for member in members.values() {
            let _ = member.outbox.try_send(Outbound::Despawn {
                uuid: view.uuid,
                unique_id: view.unique_id,
            });
        }
    }

    pub fn deliver(&self, target: Option<&str>, outbound: Outbound) {
        let members = self.outboxes.lock().unwrap_or_else(PoisonError::into_inner);
        for (xuid, member) in members.iter() {
            if target.is_some_and(|target| target != xuid) {
                continue;
            }
            let _ = member.outbox.try_send(outbound.clone());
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

    #[test]
    fn players_see_each_other_join_move_and_leave() {
        let view = |xuid: &str| PlayerView {
            uuid: [0; 16],
            runtime_id: 1,
            unique_id: 1,
            name: xuid.to_owned(),
            xuid: xuid.to_owned(),
            position: [0.0; 3],
            pitch: 0.0,
            yaw: 0.0,
            head_yaw: 0.0,
            on_ground: true,
        };
        let hub = ChatHub::default();
        let mut first = hub.join("1");
        hub.show(view("1"));
        let mut second = hub.join("2");
        hub.show(view("2"));
        assert!(matches!(first.try_recv(), Ok(Outbound::Spawn(other)) if other.xuid == "2"));
        assert!(matches!(second.try_recv(), Ok(Outbound::Spawn(other)) if other.xuid == "1"));

        hub.relocate("1", [1.0, 0.0, 0.0], [0.0; 3], true);
        hub.relocate("1", [1.0, 0.0, 0.0], [0.0; 3], true);
        assert!(matches!(second.try_recv(), Ok(Outbound::Move(other)) if other.position[0] == 1.0));
        assert!(second.try_recv().is_err());
        assert!(first.try_recv().is_err());

        hub.leave("1");
        assert!(matches!(second.try_recv(), Ok(Outbound::Despawn { .. })));
    }
}
