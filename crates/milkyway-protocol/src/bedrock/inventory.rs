use super::binary::{CodecError, Reader, Result, Writer};

pub const INVENTORY_TRANSACTION_PACKET_ID: u16 = 30;
pub const MOB_EQUIPMENT_PACKET_ID: u16 = 31;
pub const INTERACT_PACKET_ID: u16 = 33;
pub const CONTAINER_OPEN_PACKET_ID: u16 = 46;
pub const CONTAINER_CLOSE_PACKET_ID: u16 = 47;
pub const INVENTORY_CONTENT_PACKET_ID: u16 = 49;
pub const INVENTORY_SLOT_PACKET_ID: u16 = 50;
pub const ITEM_STACK_REQUEST_PACKET_ID: u16 = 147;
pub const ITEM_STACK_RESPONSE_PACKET_ID: u16 = 148;
pub const INVENTORY_WINDOW_ID: u32 = 0;
pub const UI_WINDOW_ID: u32 = 124;
pub const CONTAINER_COMBINED_INVENTORY: u8 = 12;
pub const CONTAINER_HOTBAR: u8 = 28;
pub const CONTAINER_INVENTORY: u8 = 29;
pub const CONTAINER_CURSOR: u8 = 59;
pub const USE_ITEM_CLICK_BLOCK: i32 = 0;
const INVENTORY_CONTAINER_TYPE: u8 = 0xFF;
const INTERACT_OPEN_INVENTORY: u8 = 6;
const MAX_ITEM_USER_DATA: usize = 64 * 1024;
const MAX_ENTRIES: usize = 128;
const EMPTY_ITEM_USER_DATA: [u8; 10] = [0; 10];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ItemStack {
    pub item_id: i16,
    pub count: u16,
    pub block_hash: u32,
    pub stack_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ItemUse {
    pub action: i32,
    pub position: [i32; 3],
    pub face: u8,
    pub hotbar_slot: i32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum InventoryTransaction {
    Use(ItemUse),
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackSlot {
    pub container: u8,
    pub slot: u8,
    pub stack_id: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StackAction {
    Transfer { count: u8, source: StackSlot, destination: StackSlot },
    Swap { source: StackSlot, destination: StackSlot },
    MineBlock { hotbar_slot: i32, stack_id: i32 },
    Unsupported(u8),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemStackRequest {
    pub id: i32,
    pub actions: Vec<StackAction>,
}

impl ItemStackRequest {
    pub fn is_supported(&self) -> bool {
        !self.actions.iter().any(|action| matches!(action, StackAction::Unsupported(_)))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StackChange {
    pub container: u8,
    pub slot: u8,
    pub count: u8,
    pub stack_id: i32,
}

fn read_count(reader: &mut Reader<'_>) -> Result<usize> {
    let length = usize::try_from(reader.read_var_u32()?).map_err(|_| CodecError::LengthOverflow)?;
    if length > MAX_ENTRIES {
        return Err(CodecError::LengthLimitExceeded { length, limit: MAX_ENTRIES });
    }
    Ok(length)
}

fn finish<T>(reader: &Reader<'_>, value: T) -> Result<T> {
    if !reader.is_empty() {
        return Err(CodecError::TrailingBytes(reader.remaining()));
    }
    Ok(value)
}

fn skip_item(reader: &mut Reader<'_>) -> Result<()> {
    reader.read_i16_le()?;
    reader.read_u16_le()?;
    reader.read_var_u32()?;
    if reader.read_bool()? {
        reader.read_var_i32()?;
    }
    reader.read_var_u32()?;
    reader.read_bytes(MAX_ITEM_USER_DATA)?;
    Ok(())
}

pub(super) fn write_item(writer: &mut Writer, item: Option<&ItemStack>) -> Result<()> {
    let Some(item) = item else {
        return writer.write_slice(&[0; 8]);
    };
    writer.write_i16_le(item.item_id)?;
    writer.write_u16_le(item.count)?;
    writer.write_var_u32(0)?;
    writer.write_bool(item.stack_id != 0)?;
    if item.stack_id != 0 {
        writer.write_var_i32(item.stack_id)?;
    }
    writer.write_var_u32(item.block_hash)?;
    writer.write_bytes(&EMPTY_ITEM_USER_DATA)
}

fn skip_legacy_slots(reader: &mut Reader<'_>) -> Result<()> {
    if reader.read_bool()? {
        for _ in 0..read_count(reader)? {
            reader.read_u8()?;
            reader.read_bytes(MAX_ENTRIES)?;
        }
    }
    Ok(())
}

fn skip_inventory_actions(reader: &mut Reader<'_>) -> Result<()> {
    for _ in 0..read_count(reader)? {
        reader.read_var_u32()?;
        if reader.read_bool()? {
            reader.read_i8()?;
        }
        if reader.read_bool()? {
            reader.read_var_u32()?;
        }
        reader.read_var_u32()?;
        skip_item(reader)?;
        skip_item(reader)?;
    }
    Ok(())
}

fn read_use_data(reader: &mut Reader<'_>) -> Result<ItemUse> {
    let action = reader.read_var_i32()?;
    reader.read_u8()?;
    let position = [reader.read_var_i32()?, reader.read_var_i32()?, reader.read_var_i32()?];
    let face = reader.read_u8()?;
    let hotbar_slot = reader.read_var_i32()?;
    reader.read_u8()?;
    skip_item(reader)?;
    reader.read_slice(24)?;
    reader.read_var_u32()?;
    reader.read_slice(2)?;
    Ok(ItemUse { action, position, face, hotbar_slot })
}

pub(super) fn read_item_use(reader: &mut Reader<'_>) -> Result<ItemUse> {
    reader.read_var_i32()?;
    skip_legacy_slots(reader)?;
    skip_inventory_actions(reader)?;
    read_use_data(reader)
}

pub fn decode_inventory_transaction(payload: &[u8]) -> Result<InventoryTransaction> {
    let mut reader = Reader::new(payload);
    reader.read_var_i32()?;
    skip_legacy_slots(&mut reader)?;
    let kind = reader.read_var_u32()?;
    if kind != 2 {
        return Ok(InventoryTransaction::Other);
    }
    skip_inventory_actions(&mut reader)?;
    let item_use = read_use_data(&mut reader)?;
    finish(&reader, InventoryTransaction::Use(item_use))
}

fn read_stack_slot(reader: &mut Reader<'_>) -> Result<StackSlot> {
    let container = reader.read_u8()?;
    if reader.read_bool()? {
        reader.read_u32_le()?;
    }
    Ok(StackSlot {
        container,
        slot: reader.read_u8()?,
        stack_id: reader.read_i32_le()?,
    })
}

pub(super) fn read_item_stack_request(reader: &mut Reader<'_>) -> Result<ItemStackRequest> {
    let id = reader.read_var_i32()?;
    let count = read_count(reader)?;
    let mut actions = Vec::with_capacity(count);
    for _ in 0..count {
        reader.read_var_u32()?;
        let action = match reader.read_u8()? {
            0 | 1 => StackAction::Transfer {
                count: reader.read_u8()?,
                source: read_stack_slot(reader)?,
                destination: read_stack_slot(reader)?,
            },
            2 => StackAction::Swap {
                source: read_stack_slot(reader)?,
                destination: read_stack_slot(reader)?,
            },
            kind @ 3..=5 => {
                reader.read_u8()?;
                read_stack_slot(reader)?;
                if kind == 3 {
                    reader.read_bool()?;
                }
                StackAction::Unsupported(kind)
            }
            11 => {
                let hotbar_slot = reader.read_var_i32()?;
                reader.read_var_i32()?;
                StackAction::MineBlock { hotbar_slot, stack_id: reader.read_i32_le()? }
            }
            kind => {
                actions.push(StackAction::Unsupported(kind));
                reader.read_slice(reader.remaining())?;
                return Ok(ItemStackRequest { id, actions });
            }
        };
        actions.push(action);
    }
    for _ in 0..read_count(reader)? {
        reader.read_string()?;
    }
    reader.read_i32_le()?;
    Ok(ItemStackRequest { id, actions })
}

pub fn decode_item_stack_requests(payload: &[u8]) -> Result<Vec<ItemStackRequest>> {
    let mut reader = Reader::new(payload);
    let count = read_count(&mut reader)?;
    let mut requests = Vec::with_capacity(count);
    for _ in 0..count {
        if reader.is_empty() && !requests.is_empty() {
            break;
        }
        requests.push(read_item_stack_request(&mut reader)?);
    }
    finish(&reader, requests)
}

pub fn encode_item_stack_response(request_id: i32, changes: Option<&[StackChange]>) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u32(1)?;
    writer.write_u8(u8::from(changes.is_none()))?;
    writer.write_var_i32(request_id)?;
    let changes = changes.unwrap_or_default();
    writer.write_bool(!changes.is_empty())?;
    if changes.is_empty() {
        return Ok(writer.into_inner());
    }
    let mut containers: Vec<u8> = Vec::new();
    for change in changes {
        if !containers.contains(&change.container) {
            containers.push(change.container);
        }
    }
    writer.write_var_u32(containers.len() as u32)?;
    for container in containers {
        writer.write_u8(container)?;
        writer.write_bool(false)?;
        let slots = changes.iter().filter(|change| change.container == container);
        writer.write_var_u32(slots.clone().count() as u32)?;
        for change in slots {
            writer.write_slice(&[change.slot, change.slot, change.count])?;
            writer.write_bool(change.stack_id > 0)?;
            if change.stack_id > 0 {
                writer.write_var_i32(change.stack_id)?;
            }
            writer.write_string("")?;
            writer.write_bool(false)?;
            writer.write_var_i32(0)?;
        }
    }
    Ok(writer.into_inner())
}

pub fn encode_inventory_content(window: u32, items: &[Option<ItemStack>]) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u32(window)?;
    writer.write_var_u32(u32::try_from(items.len()).map_err(|_| CodecError::LengthOverflow)?)?;
    for item in items {
        write_item(&mut writer, item.as_ref())?;
    }
    writer.write_u8(0)?;
    writer.write_bool(false)?;
    write_item(&mut writer, None)?;
    Ok(writer.into_inner())
}

pub fn encode_inventory_slot(window: u32, slot: u32, item: Option<&ItemStack>) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_var_u32(window)?;
    writer.write_var_u32(slot)?;
    writer.write_bool(false)?;
    writer.write_bool(false)?;
    write_item(&mut writer, item)?;
    Ok(writer.into_inner())
}

pub fn decode_selected_slot(payload: &[u8]) -> Result<Option<u8>> {
    let mut reader = Reader::new(payload);
    reader.read_var_u64()?;
    skip_item(&mut reader)?;
    reader.read_u8()?;
    let hotbar_slot = reader.read_u8()?;
    let window = reader.read_u8()?;
    finish(&reader, (u32::from(window) == INVENTORY_WINDOW_ID).then_some(hotbar_slot))
}

pub fn is_open_inventory_request(payload: &[u8]) -> bool {
    payload.first() == Some(&INTERACT_OPEN_INVENTORY)
}

pub fn encode_open_inventory(position: [i32; 3]) -> Result<Vec<u8>> {
    let mut writer = Writer::default();
    writer.write_u8(INVENTORY_WINDOW_ID as u8)?;
    writer.write_u8(INVENTORY_CONTAINER_TYPE)?;
    for value in position {
        writer.write_var_i32(value)?;
    }
    writer.write_var_i64(-1)?;
    Ok(writer.into_inner())
}

pub fn encode_container_close(request: &[u8]) -> Option<Vec<u8>> {
    match request {
        [0xFF, _, _] => None,
        [window, container_type, _] => Some(vec![*window, *container_type, 0]),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const STONE: ItemStack = ItemStack { item_id: 1, count: 3, block_hash: 300, stack_id: 5 };

    #[test]
    fn writes_items_with_the_reference_layout() {
        let slot = encode_inventory_slot(0, 2, Some(&STONE)).unwrap();
        let mut expected = vec![0, 2, 0, 0, 1, 0, 3, 0, 0, 1, 10, 0xAC, 2, 10];
        expected.extend([0; 10]);
        assert_eq!(slot, expected);

        let content = encode_inventory_content(0, &[None]).unwrap();
        assert_eq!(content, [vec![0, 1], vec![0; 8], vec![0, 0], vec![0; 8]].concat());
    }

    #[test]
    fn decodes_block_placement_transactions() {
        let mut payload = vec![0, 0, 2, 1, 0, 1, 0, 0, 2];
        payload.extend([1, 0, 3, 0, 0, 1, 10, 0, 0]);
        payload.extend([0; 8]);
        payload.extend([0, 1, 1, 126, 4, 1, 4, 0]);
        payload.extend([0; 8]);
        payload.extend([0; 24]);
        payload.extend([0xAC, 2, 1, 0]);
        assert_eq!(
            decode_inventory_transaction(&payload).unwrap(),
            InventoryTransaction::Use(ItemUse { action: 0, position: [-1, 63, 2], face: 1, hotbar_slot: 2 })
        );
        for length in 0..payload.len() {
            assert!(decode_inventory_transaction(&payload[..length]).is_err());
        }
        assert_eq!(decode_inventory_transaction(&[0, 0, 0]).unwrap(), InventoryTransaction::Other);
    }

    #[test]
    fn decodes_item_stack_requests_and_flags_unsupported_actions() {
        let transfer = [1, 1, 1, 0, 0, 2, 28, 0, 3, 7, 0, 0, 0, 59, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        let requests = decode_item_stack_requests(&transfer).unwrap();
        assert_eq!(requests, vec![ItemStackRequest {
            id: -1,
            actions: vec![StackAction::Transfer {
                count: 2,
                source: StackSlot { container: 28, slot: 3, stack_id: 7 },
                destination: StackSlot { container: 59, slot: 0, stack_id: 0 },
            }],
        }]);
        assert!(requests[0].is_supported());

        let crafting = decode_item_stack_requests(&[1, 1, 1, 10, 12, 1, 1, 0]).unwrap();
        assert_eq!(crafting[0].actions, vec![StackAction::Unsupported(12)]);
        assert!(!crafting[0].is_supported());
        assert!(decode_item_stack_requests(&[0xFF, 0xFF, 3]).is_err());
    }

    #[test]
    fn groups_response_slots_by_container() {
        let change = |container, slot, count, stack_id| StackChange { container, slot, count, stack_id };
        let response = encode_item_stack_response(
            -1,
            Some(&[change(28, 1, 2, 5), change(59, 0, 0, 0), change(28, 2, 1, 6)]),
        )
        .unwrap();
        assert_eq!(response, [
            1, 0, 1, 1, 2, 28, 0, 2, 1, 1, 2, 1, 10, 0, 0, 0, 2, 2, 1, 1, 12, 0, 0, 0, 59, 0, 1, 0,
            0, 0, 0, 0, 0, 0,
        ]);
        assert_eq!(encode_item_stack_response(-1, None).unwrap(), [1, 1, 1, 0]);
    }
}
