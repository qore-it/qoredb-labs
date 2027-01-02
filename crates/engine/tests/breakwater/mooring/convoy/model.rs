//! Independent protocol model for the eight-arm Convoy release panel.
use qoredb::Conflict;

pub(in super::super) const BLOCKS: u64 = 512;
pub(in super::super) const OFFERS: u64 = BLOCKS * 8;
pub(in super::super) const PERIOD_NS: u64 = 16_000_000;
pub(super) const HORIZON_NS: u64 = OFFERS * PERIOD_NS;
pub(in super::super) const WIDTHS: [u64; 4] = [4, 1, 2, 1];
pub(in super::super) const STARTS: [u64; 4] = [1, 5, 6, 8];
pub(super) const CLASSES: [&str; 4] = ["independent", "occasional", "cross", "hot"];

pub(super) fn expected_mask(block: u64) -> u64 {
    if block % 4 == 3 {
        0b0001
    } else if block % 16 == 1 {
        0b0101
    } else {
        0b1111
    }
}

pub(super) fn accepted(block: u64, member: u64) -> bool {
    expected_mask(block) & (1 << member) != 0
}

pub(super) fn conflict(block: u64, member: u64) -> Option<Conflict> {
    match (expected_mask(block), member) {
        (0b0101, 1) => Some(Conflict::Write { index: 0 }),
        (0b0101, 3) | (0b0001, 1..=3) => Some(Conflict::Condition { index: 1 }),
        _ => None,
    }
}

pub(super) fn key(part: u64, block: u64, member: u64, joint: u64) -> String {
    format!("site/{:04}/x/{block}/{member}/{joint}", 1024 * part)
}

pub(super) fn keys(block: u64, member: u64) -> [String; 2] {
    let hot = block % 4 == 3;
    let shared = block % 16 == 1;
    let p = if hot { 0 } else { member };
    let first = if hot || (shared && member == 1) {
        key(0, block, 0, 0)
    } else {
        key(p, block, member, 0)
    };
    let other = if block % 4 == 2 { (p + 1) % 4 } else { p };
    [first, key(other, block, member, 1)]
}

pub(super) fn payload(key: &str, slot: u64) -> String {
    format!("mooring {slot} {key} {}", "abc ".repeat(64))
}

pub(super) fn event_time(slot: u64) -> i64 {
    (slot % 11) as i64
}

pub(super) fn ordinary_keys(slot: u64) -> [String; 2] {
    ["current".to_owned(), format!("lane/{}", slot % 17)]
}

pub(super) struct ExpectedEvent {
    pub entity: String,
    pub event_time: i64,
    pub payload: String,
}

pub(super) struct ExpectedChange {
    pub request_id: String,
    pub events: Vec<ExpectedEvent>,
}

fn change(request_id: String, slot: u64, keys: [String; 2]) -> ExpectedChange {
    ExpectedChange {
        request_id,
        events: keys
            .into_iter()
            .map(|entity| ExpectedEvent {
                payload: payload(&entity, slot),
                event_time: event_time(slot),
                entity,
            })
            .collect(),
    }
}

pub(super) fn expected_changes() -> Vec<ExpectedChange> {
    let mut changes = Vec::with_capacity(2112);
    for block in 0..BLOCKS {
        for member in 0..4 {
            if accepted(block, member) {
                let slot = 8 * block + member + 1;
                changes.push(change(format!("convoy/{slot}"), slot, keys(block, member)));
            }
        }
        let slot = 8 * block + 7;
        changes.push(change(format!("mooring/{slot}"), slot, ordinary_keys(slot)));
    }
    changes
}

pub(super) fn changed_bytes_of(changes: &[ExpectedChange]) -> u64 {
    changes
        .iter()
        .flat_map(|change| &change.events)
        .map(|event| event.payload.len() as u64)
        .sum()
}

pub(in super::super) fn expected_changed_bytes() -> u64 {
    changed_bytes_of(&expected_changes())
}

pub(super) fn member_bytes(block: u64, member: u64) -> u64 {
    let slot = 8 * block + member + 1;
    keys(block, member)
        .iter()
        .map(|key| payload(key, slot).len() as u64)
        .sum()
}

pub(super) fn ordinary_bytes(slot: u64) -> u64 {
    ordinary_keys(slot)
        .iter()
        .map(|key| payload(key, slot).len() as u64)
        .sum()
}
