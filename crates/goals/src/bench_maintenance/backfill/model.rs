//! Deterministic mixed-entity workload and independent answer checks for the
//! maintenance backfill comparison.

use std::collections::BTreeMap;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::bench_server::matched::{Result, ensure};
use crate::bench_server::protocol::{
    BranchCut, BranchVersion, CommitRequest, Mutation, Operation, StoreId,
};

pub const TERM: &str = "ticket0r1";
pub const SEED_SLOTS: u64 = 4096;
pub const MAX_LIVE_SLOTS: u64 = 38_400;

const BYTE_SCHEDULE: [usize; 8] = [1000, 2000, 3000, 6000, 12000, 24000, 96000, 256000];
const ALPHABET: &[u8; 64] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789ab";
const FEED_DOMAIN: &[u8] = b"qoredb/release-audit/feed/v1\0";

fn shape(slot: u64) -> (u64, u64) {
    (slot % 8, 1 + slot / 8)
}

fn key(index: u64) -> u64 {
    if index.is_multiple_of(5) {
        (index / 5) % 32
    } else {
        32 + (index - index / 5) % 8192
    }
}

fn entity(writer: u64, index: u64, ordinal: usize) -> String {
    let suffix = if ordinal == 0 { 'a' } else { 'b' };
    format!("orders/{writer}/{key:04}/{suffix}", key = key(index))
}

fn event_time(index: u64) -> Option<i64> {
    let base = 1_700_000_000i64 + index as i64;
    Some(if index.is_multiple_of(7) {
        base - 600
    } else {
        base
    })
}

fn payload_state(writer: u64, index: u64) -> u64 {
    (((writer + 1) << 32) | index).wrapping_mul(0x9e37_79b9_7f4a_7c15)
}

fn fill_token(state: &mut u64, len: usize, out: &mut Vec<u8>) {
    for _ in 0..len {
        let mut x = *state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *state = x;
        out.push(ALPHABET[(x >> 58) as usize]);
    }
}

fn combined_bytes(writer: u64, index: u64) -> usize {
    BYTE_SCHEDULE[((index - 1 + writer) % 8) as usize]
}

fn ticket(writer: u64, index: u64) -> String {
    format!("ticket{writer}r{index}")
}

fn first_prefix(writer: u64, index: u64) -> String {
    let ticket = ticket(writer, index);
    let status = if index.is_multiple_of(3) {
        "shipped"
    } else {
        "reserved"
    };
    format!("{ticket} {ticket} {status} ")
}

fn second_prefix(writer: u64, index: u64) -> String {
    format!("{} ", ticket(writer, index))
}

fn payloads(writer: u64, index: u64) -> (String, String) {
    let total = combined_bytes(writer, index);
    let prefix = first_prefix(writer, index);
    let mut state = payload_state(writer, index);
    let first_token = 256 - prefix.len();
    let mut first = Vec::with_capacity(256);
    first.extend_from_slice(prefix.as_bytes());
    fill_token(&mut state, first_token, &mut first);
    let prefix = second_prefix(writer, index);
    let second_len = total - 256;
    let second_token = second_len - prefix.len();
    let mut second = Vec::with_capacity(second_len);
    second.extend_from_slice(prefix.as_bytes());
    fill_token(&mut state, second_token, &mut second);
    (
        String::from_utf8(first).expect("generated payload is ASCII"),
        String::from_utf8(second).expect("generated payload is ASCII"),
    )
}

fn expected_payload(writer: u64, index: u64, ordinal: usize) -> String {
    let (first, second) = payloads(writer, index);
    if ordinal == 0 { first } else { second }
}

pub fn request(slot: u64) -> CommitRequest {
    let (writer, index) = shape(slot);
    let (first, second) = payloads(writer, index);
    let time = event_time(index);
    CommitRequest {
        request_id: format!("mixed/{writer}/{index}"),
        mutations: vec![
            Mutation {
                entity: entity(writer, index, 0),
                event_time: time,
                operation: Operation::Put { payload: first },
            },
            Mutation {
                entity: entity(writer, index, 1),
                event_time: time,
                operation: Operation::Put { payload: second },
            },
        ],
    }
}

fn expected_hit(
    id: StoreId,
    req: &CommitRequest,
    ordinal: usize,
    numerator: u64,
    denominator: u64,
) -> Value {
    let mutation = &req.mutations[ordinal];
    json!({
        "version": {
            "origin": "main",
            "origin_id": id,
            "predecessor_origin": null,
            "prior_live_origin": null,
            "id": {"transaction": 1, "ordinal": ordinal},
            "entity": &mutation.entity,
            "event_time": mutation.event_time,
            "predecessor": null,
            "prior_live": null,
            "operation": &mutation.operation,
        },
        "score": {
            "numerator": numerator,
            "denominator": denominator,
        },
    })
}

pub fn check_search(page: &Value, cut: &BranchCut) -> Result<()> {
    ensure(
        cut.branch == "main" && cut.branch_id == cut.store_id,
        "search cut is not the main branch",
    )?;
    let n = cut.sequence;
    ensure(
        (1..=SEED_SLOTS + MAX_LIVE_SLOTS).contains(&n),
        "search cut beyond the generated history",
    )?;
    ensure(page["cut"] == json!(cut), "search cut differs from the pin")?;
    ensure(
        page["selector"] == "all",
        "search selector is not the all history selector",
    )?;
    ensure(
        page["terms"] == json!([TERM]),
        "search terms differ from the fixed probe",
    )?;
    ensure(page["branch"] == "main", "search branch is not main")?;
    ensure(
        page["documents"] == json!(2 * n),
        "search document count differs from two versions per transaction",
    )?;
    ensure(
        page["tokens"] == json!(6 * n),
        "search token count differs from six tokens per transaction",
    )?;
    ensure(
        page["total_hits"] == json!(2),
        "search total hit count differs from the two first-pair versions",
    )?;
    ensure(
        page.get("next") == Some(&Value::Null),
        "search page unexpectedly offers a continuation",
    )?;
    ensure(page["items"].is_array(), "search items are not an array")?;
    let items = page["items"].as_array().expect("checked search item array");
    ensure(
        items.len() == 2,
        "search page does not contain exactly two hits",
    )?;
    let req = request(0);
    let expected = json!([
        expected_hit(cut.store_id, &req, 0, 48 * n, 78 * n),
        expected_hit(cut.store_id, &req, 1, 24 * n, 42 * n),
    ]);
    ensure(
        page["items"] == expected,
        "search versions, origins, scores or order differ from the first transaction",
    )?;
    Ok(())
}

pub fn check_point(
    found: Option<BranchVersion>,
    id: StoreId,
    seq: u64,
    slot: u64,
    ordinal: usize,
) -> Result<()> {
    ensure(
        ordinal <= 1,
        "point ordinal is outside the two generated puts",
    )?;
    ensure(found.is_some(), "point version is missing")?;
    let row = found.expect("checked point presence");
    let (writer, index) = shape(slot);
    let expected_entity = entity(writer, index, ordinal);
    let expected_time = event_time(index);
    let expected_payload = expected_payload(writer, index, ordinal);
    ensure(
        row.origin == "main" && row.origin_id == id,
        "point origin is not the main store",
    )?;
    ensure(
        row.version.id.transaction == seq && row.version.id.ordinal == ordinal as u16,
        "point version identity differs from the ordered transaction",
    )?;
    ensure(
        row.version.entity == expected_entity,
        "point entity differs from the generated key",
    )?;
    ensure(
        row.version.event_time == expected_time,
        "point event time differs from the generated clock",
    )?;
    ensure(
        matches!(&row.version.operation, Operation::Put { payload } if payload == &expected_payload),
        "point payload differs from the generated contents",
    )?;
    ensure(
        row.version.prior_live.is_none(),
        "point put unexpectedly carries a prior live version",
    )?;
    let predecessor_origin = row.version.predecessor.as_ref().map(|_| "main");
    ensure(
        row.predecessor_origin.as_deref() == predecessor_origin,
        "point predecessor origin is not main",
    )?;
    let prior_live_origin = row.version.prior_live.as_ref().map(|_| "main");
    ensure(
        row.prior_live_origin.as_deref() == prior_live_origin,
        "point prior live origin is not main",
    )?;
    Ok(())
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn put_id(out: &mut Vec<u8>, id: Option<(u64, u16)>) {
    match id {
        Some((transaction, ordinal)) => {
            out.push(1);
            out.extend_from_slice(&transaction.to_be_bytes());
            out.extend_from_slice(&ordinal.to_be_bytes());
        }
        None => out.push(0),
    }
}

fn hex(hasher: Sha256) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(64);
    for byte in hasher.finalize() {
        out.push(HEX[usize::from(byte >> 4)] as char);
        out.push(HEX[usize::from(byte & 0x0f)] as char);
    }
    out
}

fn check_order(order: &[u64]) -> Result<()> {
    let seed = SEED_SLOTS as usize;
    ensure(
        order.len() >= seed,
        "feed order is shorter than the exact 4096-slot seed",
    )?;
    ensure(
        order.len() <= (SEED_SLOTS + MAX_LIVE_SLOTS) as usize,
        "feed order exceeds the 4096 + 38400 slot bound",
    )?;
    for (position, &slot) in order[..seed].iter().enumerate() {
        ensure(
            slot == position as u64,
            "feed seed is not the exact sequence of the first 4096 slots",
        )?;
    }
    let live = order.len() - seed;
    let mut next: [u64; 8] = std::array::from_fn(|writer| SEED_SLOTS + writer as u64);
    for &slot in &order[seed..] {
        ensure(
            slot >= SEED_SLOTS && slot < SEED_SLOTS + live as u64,
            "feed live slot is outside the contiguous live prefix",
        )?;
        let writer = (slot % 8) as usize;
        ensure(
            slot == next[writer],
            "feed history skips, repeats or reorders a writer slot",
        )?;
        next[writer] += 8;
    }
    Ok(())
}

pub fn feed_digest(id: StoreId, order: &[u64]) -> Result<String> {
    check_order(order)?;
    let mut hasher = Sha256::new();
    hasher.update(FEED_DOMAIN);
    let mut latest: BTreeMap<String, (u64, u16)> = BTreeMap::new();
    let mut record = Vec::new();
    for (position, &slot) in order.iter().enumerate() {
        let sequence = position as u64 + 1;
        let req = request(slot);
        record.clear();
        record.extend_from_slice(&id.0);
        record.extend_from_slice(&sequence.to_be_bytes());
        put_bytes(&mut record, req.request_id.as_bytes());
        record.extend_from_slice(&(req.mutations.len() as u64).to_be_bytes());
        for (ordinal, mutation) in req.mutations.iter().enumerate() {
            let ordinal = ordinal as u16;
            record.extend_from_slice(&sequence.to_be_bytes());
            record.extend_from_slice(&ordinal.to_be_bytes());
            put_bytes(&mut record, mutation.entity.as_bytes());
            match mutation.event_time {
                Some(time) => {
                    record.push(1);
                    record.extend_from_slice(&time.to_be_bytes());
                }
                None => record.push(0),
            }
            put_id(&mut record, latest.get(&mutation.entity).copied());
            put_id(&mut record, None);
            match &mutation.operation {
                Operation::Put { payload } => {
                    record.push(1);
                    put_bytes(&mut record, payload.as_bytes());
                }
                Operation::Delete { reason } => {
                    record.push(2);
                    put_bytes(&mut record, reason.as_bytes());
                }
                Operation::Restore { payload } => {
                    record.push(3);
                    put_bytes(&mut record, payload.as_bytes());
                }
            }
            latest.insert(mutation.entity.clone(), (sequence, ordinal));
        }
        let len = record.len() as u64;
        hasher.update(len.to_be_bytes());
        hasher.update(&record);
    }
    Ok(hex(hasher))
}

#[cfg(test)]
mod tests;
