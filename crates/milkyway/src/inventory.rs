use milkyway_protocol::bedrock::{
    ItemStackRequest, StackAction, StackChange, StackSlot, CONTAINER_COMBINED_INVENTORY,
    CONTAINER_CURSOR, CONTAINER_HOTBAR, CONTAINER_INVENTORY,
};
use milkyway_world::BlockStateId;

pub(crate) const HOTBAR_SIZE: usize = 9;
pub(crate) const INVENTORY_SIZE: usize = 36;
const CURSOR: usize = INVENTORY_SIZE;
const MAX_STACK_SIZE: u8 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stack {
    pub(crate) block: BlockStateId,
    pub(crate) count: u8,
    pub(crate) id: i32,
}

#[derive(Debug, Clone, Copy, Default)]
struct Slot {
    stack: Option<Stack>,
    last_request: i32,
}

#[derive(Debug, Clone)]
pub(crate) struct PlayerInventory {
    slots: [Slot; INVENTORY_SIZE + 1],
    selected: usize,
    next_id: i32,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self {
            slots: [Slot::default(); INVENTORY_SIZE + 1],
            selected: 0,
            next_id: 1,
        }
    }
}

impl PlayerInventory {
    pub(crate) fn stacks(&self) -> impl Iterator<Item = Option<Stack>> + '_ {
        self.slots[..INVENTORY_SIZE].iter().map(|slot| slot.stack)
    }

    pub(crate) fn stack(&self, slot: usize) -> Option<Stack> {
        self.slots.get(slot).and_then(|slot| slot.stack)
    }

    pub(crate) fn selected(&self) -> usize {
        self.selected
    }

    pub(crate) fn select(&mut self, slot: usize) -> bool {
        if slot >= HOTBAR_SIZE {
            return false;
        }
        self.selected = slot;
        true
    }

    pub(crate) fn add(&mut self, block: BlockStateId) -> Option<usize> {
        let mergeable = self.slots[..INVENTORY_SIZE].iter().position(|slot| {
            slot.stack
                .is_some_and(|stack| stack.block == block && stack.count < MAX_STACK_SIZE)
        });
        if let Some(index) = mergeable {
            if let Some(stack) = &mut self.slots[index].stack {
                stack.count += 1;
            }
            return Some(index);
        }
        let index = self.slots[..INVENTORY_SIZE]
            .iter()
            .position(|slot| slot.stack.is_none())?;
        let id = self.allocate_id();
        self.slots[index] = Slot {
            stack: Some(Stack { block, count: 1, id }),
            last_request: 0,
        };
        Some(index)
    }

    pub(crate) fn take_one(&mut self, index: usize) {
        if let Some(slot) = self.slots.get_mut(index) {
            slot.stack = slot.stack.and_then(|stack| remaining(stack, 1));
        }
    }

    pub(crate) fn stow_cursor(&mut self) -> bool {
        let Some(stack) = self.slots[CURSOR].stack else {
            return false;
        };
        for _ in 0..stack.count {
            if self.add(stack.block).is_none() {
                break;
            }
            self.take_one(CURSOR);
        }
        true
    }

    pub(crate) fn cursor(&self) -> Option<Stack> {
        self.slots[CURSOR].stack
    }

    pub(crate) fn apply(&mut self, request: &ItemStackRequest) -> Option<Vec<StackChange>> {
        let mut draft = self.clone();
        let mut touched: Vec<(u8, u8, usize)> = Vec::new();
        for action in &request.actions {
            let slots = draft.apply_action(action)?;
            for (container, slot, index) in slots {
                draft.slots[index].last_request = request.id;
                if !touched.contains(&(container, slot, index)) {
                    touched.push((container, slot, index));
                }
            }
        }
        *self = draft;
        Some(
            touched
                .into_iter()
                .map(|(container, slot, index)| StackChange {
                    container,
                    slot,
                    count: self.slots[index].stack.map_or(0, |stack| stack.count),
                    stack_id: self.slots[index].stack.map_or(0, |stack| stack.id),
                })
                .collect(),
        )
    }

    fn apply_action(&mut self, action: &StackAction) -> Option<Vec<(u8, u8, usize)>> {
        match action {
            StackAction::Transfer { count, source, destination } => {
                let (from, to) = self.resolve_pair(source, destination)?;
                let stack = self.slots[from].stack?;
                if *count == 0 || *count > stack.count {
                    return None;
                }
                let moved = match self.slots[to].stack {
                    Some(target) => {
                        let total = target.count.checked_add(*count)?;
                        if target.block != stack.block || total > MAX_STACK_SIZE {
                            return None;
                        }
                        Stack { count: total, ..target }
                    }
                    None if *count == stack.count => stack,
                    None => Stack { count: *count, id: self.allocate_id(), ..stack },
                };
                self.slots[from].stack = remaining(stack, *count);
                self.slots[to].stack = Some(moved);
                Some(touched_pair(source, from, destination, to))
            }
            StackAction::Swap { source, destination } => {
                let (from, to) = self.resolve_pair(source, destination)?;
                let stack = self.slots[from].stack;
                self.slots[from].stack = self.slots[to].stack;
                self.slots[to].stack = stack;
                Some(touched_pair(source, from, destination, to))
            }
            StackAction::MineBlock { hotbar_slot, stack_id } => {
                let slot = u8::try_from(*hotbar_slot).ok()?;
                let index = self.resolve(&StackSlot {
                    container: CONTAINER_HOTBAR,
                    slot,
                    stack_id: *stack_id,
                })?;
                Some(vec![(CONTAINER_HOTBAR, slot, index)])
            }
            StackAction::Unsupported(_) => None,
        }
    }

    fn resolve_pair(&self, source: &StackSlot, destination: &StackSlot) -> Option<(usize, usize)> {
        let (from, to) = (self.resolve(source)?, self.resolve(destination)?);
        (from != to).then_some((from, to))
    }

    fn resolve(&self, reference: &StackSlot) -> Option<usize> {
        let slot = usize::from(reference.slot);
        let index = match reference.container {
            CONTAINER_HOTBAR if slot < HOTBAR_SIZE => slot,
            CONTAINER_INVENTORY | CONTAINER_COMBINED_INVENTORY if slot < INVENTORY_SIZE => slot,
            CONTAINER_CURSOR if slot == 0 => CURSOR,
            _ => return None,
        };
        let current = &self.slots[index];
        let expected = if reference.stack_id < 0 {
            current.last_request
        } else {
            current.stack.map_or(0, |stack| stack.id)
        };
        (reference.stack_id == expected).then_some(index)
    }

    fn allocate_id(&mut self) -> i32 {
        let id = self.next_id;
        self.next_id = id.checked_add(1).unwrap_or(1);
        id
    }
}

fn remaining(stack: Stack, taken: u8) -> Option<Stack> {
    let count = stack.count.saturating_sub(taken);
    (count > 0).then_some(Stack { count, ..stack })
}

fn touched_pair(source: &StackSlot, from: usize, destination: &StackSlot, to: usize) -> Vec<(u8, u8, usize)> {
    vec![
        (source.container, source.slot, from),
        (destination.container, destination.slot, to),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const DIRT: BlockStateId = BlockStateId(2);
    const PLANKS: BlockStateId = BlockStateId(5);

    fn slot(container: u8, slot: u8, stack_id: i32) -> StackSlot {
        StackSlot { container, slot, stack_id }
    }

    fn transfer(id: i32, count: u8, source: StackSlot, destination: StackSlot) -> ItemStackRequest {
        ItemStackRequest { id, actions: vec![StackAction::Transfer { count, source, destination }] }
    }

    fn filled(counts: &[(BlockStateId, usize)]) -> PlayerInventory {
        let mut inventory = PlayerInventory::default();
        for (block, count) in counts {
            for _ in 0..*count {
                inventory.add(*block).unwrap();
            }
        }
        inventory
    }

    #[test]
    fn stacks_items_and_reports_a_full_inventory() {
        let mut inventory = filled(&[(DIRT, 65), (PLANKS, 1)]);
        assert_eq!(inventory.stack(0).unwrap().count, 64);
        assert_eq!(inventory.stack(1).unwrap().count, 1);
        assert_eq!(inventory.stack(2).unwrap().block, PLANKS);
        for _ in 0..(33 * 64 + 63) {
            assert!(inventory.add(DIRT).is_some());
        }
        assert_eq!(inventory.add(DIRT), None);
        assert_eq!(inventory.add(PLANKS), Some(2));
    }

    #[test]
    fn splits_merges_and_swaps_stacks() {
        let mut inventory = filled(&[(DIRT, 10), (PLANKS, 1)]);
        let dirt = inventory.stack(0).unwrap().id;
        let planks = inventory.stack(1).unwrap().id;
        let changes = inventory
            .apply(&transfer(-1, 4, slot(CONTAINER_HOTBAR, 0, dirt), slot(CONTAINER_CURSOR, 0, 0)))
            .unwrap();
        assert_eq!(changes[0].count, 6);
        assert_eq!(changes[1].count, 4);
        assert_ne!(changes[0].stack_id, changes[1].stack_id);

        inventory
            .apply(&transfer(-3, 4, slot(CONTAINER_CURSOR, 0, -1), slot(CONTAINER_INVENTORY, 20, 0)))
            .unwrap();
        assert_eq!(inventory.cursor(), None);
        assert_eq!(inventory.stack(20).unwrap().count, 4);

        let swap = ItemStackRequest {
            id: -5,
            actions: vec![StackAction::Swap {
                source: slot(CONTAINER_HOTBAR, 1, planks),
                destination: slot(CONTAINER_INVENTORY, 20, -3),
            }],
        };
        inventory.apply(&swap).unwrap();
        assert_eq!(inventory.stack(1).unwrap().block, DIRT);
        assert_eq!(inventory.stack(20).unwrap().id, planks);
    }

    #[test]
    fn rejects_invalid_requests_without_partial_changes() {
        let mut inventory = filled(&[(DIRT, 10), (PLANKS, 1)]);
        let dirt = slot(CONTAINER_HOTBAR, 0, inventory.stack(0).unwrap().id);
        let planks = slot(CONTAINER_HOTBAR, 1, inventory.stack(1).unwrap().id);
        let empty = slot(CONTAINER_INVENTORY, 9, 0);
        for request in [
            transfer(-1, 11, dirt, empty),
            transfer(-1, 0, dirt, empty),
            transfer(-1, 1, dirt, planks),
            transfer(-1, 1, dirt, slot(CONTAINER_INVENTORY, 0, dirt.stack_id)),
            transfer(-1, 1, slot(CONTAINER_HOTBAR, 0, 999), empty),
            transfer(-1, 1, slot(CONTAINER_HOTBAR, 0, -7), empty),
            transfer(-1, 1, dirt, slot(CONTAINER_INVENTORY, 36, 0)),
            transfer(-1, 1, dirt, slot(CONTAINER_HOTBAR, 9, 0)),
            transfer(-1, 1, dirt, slot(6, 0, 0)),
            ItemStackRequest {
                id: -1,
                actions: vec![
                    StackAction::Transfer { count: 5, source: dirt, destination: empty },
                    StackAction::Unsupported(3),
                ],
            },
        ] {
            assert!(inventory.apply(&request).is_none());
        }
        assert_eq!(inventory.stack(0).unwrap().count, 10);
        assert_eq!(inventory.stack(9), None);
    }

    #[test]
    fn returns_cursor_items_to_the_inventory() {
        let mut inventory = filled(&[(DIRT, 10)]);
        assert!(!inventory.stow_cursor());
        let source = slot(CONTAINER_HOTBAR, 0, inventory.stack(0).unwrap().id);
        inventory.apply(&transfer(-1, 4, source, slot(CONTAINER_CURSOR, 0, 0))).unwrap();
        assert!(inventory.stow_cursor());
        assert_eq!(inventory.cursor(), None);
        assert_eq!(inventory.stack(0).unwrap().count, 10);
    }
}
