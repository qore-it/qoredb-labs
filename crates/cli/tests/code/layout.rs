//! Independent coded placement math and status checks. Every expectation is
//! derived from reconstructed shard bytes, the named whole-object digest and
//! the sealed range ordinal, never from the engine's placement helper.

use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};

use crate::shards::{expected_slots, objects, reconstruct};
use crate::support::{PAIRS, SLOTS, shard_files, slot_shards};

pub const PLACEMENT_FIELDS: [&str; 13] = [
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "enabled",
    "mode",
    "durable",
    "marker_bytes",
    "odd_ranges",
    "bucket_bytes",
    "slot_bytes",
    "peak_link_bytes",
];

pub const ZERO_BUCKETS: [u64; SLOTS] = [0; SLOTS];
pub const ZERO_SLOTS: [u64; SLOTS] = [0; SLOTS];

pub fn half(bytes: usize) -> u64 {
    bytes.div_ceil(2) as u64
}

/// The exact field set and type of the placement report, including the rule
/// that only a durable marker can carry nonzero loads.
pub fn assert_placement_status(state: &Value) {
    let fields = state
        .as_object()
        .unwrap_or_else(|| panic!("placement status is not an object: {state}"));
    let mut found: Vec<&str> = fields.keys().map(String::as_str).collect();
    found.sort_unstable();
    let mut expected = PLACEMENT_FIELDS;
    expected.sort_unstable();
    assert_eq!(found, expected, "placement field set: {state}");
    assert!(
        state["store_id"]
            .as_array()
            .is_some_and(|id| id.len() == 16)
    );
    for field in [
        "head",
        "external_through",
        "external_ranges",
        "external_bytes",
        "marker_bytes",
        "odd_ranges",
        "peak_link_bytes",
    ] {
        assert!(
            state[field].as_u64().is_some(),
            "{field} is not a count: {state}"
        );
    }
    assert!(state["enabled"].is_boolean(), "{state}");
    assert!(state["durable"].is_boolean(), "{state}");
    let mode = state["mode"]
        .as_str()
        .unwrap_or_else(|| panic!("mode is not a string: {state}"));
    assert!(
        matches!(mode, "digest" | "cycle" | "balanced"),
        "unknown placement mode: {state}"
    );
    for field in ["bucket_bytes", "slot_bytes"] {
        let entries = state[field]
            .as_array()
            .unwrap_or_else(|| panic!("{field} is not an array: {state}"));
        assert_eq!(entries.len(), SLOTS, "{field} entries: {state}");
        for (index, entry) in entries.iter().enumerate() {
            assert!(
                entry.as_u64().is_some(),
                "{field}[{index}] is not a count: {state}"
            );
        }
    }
    let durable = state["durable"].as_bool().expect("durable");
    let marker = state["marker_bytes"].as_u64().expect("marker bytes");
    assert_eq!(marker, if durable { 108 } else { 0 }, "{state}");
    if mode == "digest" {
        assert!(!durable, "digest placement is not durable: {state}");
    }
    if !durable {
        assert_eq!(state["odd_ranges"], json!(0), "{state}");
        assert_eq!(state["bucket_bytes"], json!(ZERO_BUCKETS), "{state}");
        assert_eq!(state["slot_bytes"], json!(ZERO_SLOTS), "{state}");
        assert_eq!(state["peak_link_bytes"], json!(0), "{state}");
    }
}

pub struct Placed {
    pub name: String,
    pub whole: Vec<u8>,
    pub digest: [u8; 32],
    /// Slot index in group order 0..=3.
    pub slots: [usize; 4],
    pub ordinal: u64,
}

/// Verifies the geometry of `ranges` coded ranges and returns each whole body
/// with its group slots and sealed range ordinal.
pub fn placed_objects(code: &Path, ranges: u64) -> Vec<Placed> {
    let files = shard_files(code);
    assert_eq!(
        files.len() as u64,
        4 * ranges,
        "expected four shards of each coded range below {}: {files:?}",
        code.display()
    );
    for pair in 0..PAIRS {
        let count =
            slot_shards(code, pair * 2).len() as u64 + slot_shards(code, pair * 2 + 1).len() as u64;
        assert_eq!(count, ranges, "pair {pair} holds {count} shards");
    }
    let mut placed = Vec::new();
    for object in objects(code) {
        assert_eq!(
            object.slots.len(),
            4,
            "{} shards: {:?}",
            object.name,
            object.slots
        );
        let pairs: Vec<usize> = object.slots.iter().map(|(slot, _)| slot / 2).collect();
        assert_eq!(pairs, vec![0, 1, 2, 3], "one shard per pair: {pairs:?}");
        let whole = reconstruct(
            &object.name,
            (object.slots[0].0, &object.slots[0].1),
            (object.slots[1].0, &object.slots[1].1),
        );
        let mut slots = [0usize; 4];
        for (slot, bytes) in &object.slots {
            assert_eq!(
                bytes.len(),
                whole.len().div_ceil(2),
                "{} shard at slot-{slot} is not ceil(length/2)",
                object.name
            );
            slots[slot / 2] = *slot;
        }
        for first in 0..3 {
            for second in first + 1..4 {
                assert_eq!(
                    reconstruct(
                        &object.name,
                        (object.slots[first].0, &object.slots[first].1),
                        (object.slots[second].0, &object.slots[second].1)
                    ),
                    whole,
                    "{} shards {first},{second} disagree",
                    object.name
                );
            }
        }
        let digest: [u8; 32] = Sha256::digest(&whole).into();
        let named: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!(format!("{named}.q42"), object.name, "shard name identity");
        let ordinal = ordinal_of(&whole);
        placed.push(Placed {
            name: object.name,
            whole,
            digest,
            slots,
            ordinal,
        });
    }
    placed.sort_by_key(|object| object.ordinal);
    placed
}

pub fn assert_ordinals(placed: &[Placed], expected: &[u64]) {
    let found: Vec<u64> = placed.iter().map(|object| object.ordinal).collect();
    assert_eq!(found, expected, "sealed range ordinals");
}

/// The sealed body carries its own canonical frames, so the first document
/// index fixes the zero-based range ordinal for a two-row range.
fn ordinal_of(whole: &[u8]) -> u64 {
    let text = String::from_utf8_lossy(whole);
    let mut first = None;
    for (offset, _) in text.match_indices("code-doc-") {
        let digits: String = text[offset + 9..]
            .chars()
            .take_while(|character| character.is_ascii_digit())
            .collect();
        let index: u64 = digits
            .parse()
            .unwrap_or_else(|_| panic!("coded document marker {digits:?} is not a number"));
        first = Some(first.map_or(index, |prior: u64| prior.min(index)));
    }
    let first = first.expect("a sealed coded range carries no code-doc marker");
    assert_eq!(
        first % 2,
        1,
        "two-row range starts at an odd document: {first}"
    );
    (first - 1) / 2
}

/// Bits 0, 1, 2 of the bucket choose groups 0..=2 and their parity chooses
/// group 3, so the four slot low bits name the bucket uniquely.
pub fn bucket_of(slots: &[usize; 4]) -> u8 {
    let mut bucket = 0u8;
    for (group, slot) in slots.iter().enumerate().take(3) {
        if slot & 1 == 1 {
            bucket |= 1 << group;
        }
    }
    assert_eq!(
        (bucket.count_ones() & 1) as usize,
        slots[3] & 1,
        "group 3 low bit is not the bucket parity"
    );
    bucket
}

/// Roles keep the digest rotation; only the slot low bit comes from the bucket.
pub fn slots_for(digest: &[u8; 32], bucket: u8) -> [usize; 4] {
    std::array::from_fn(|role| {
        let group = (usize::from(digest[0]) + role) % PAIRS;
        slot_of(bucket, group)
    })
}

/// Bits 0, 1, 2 choose groups 0..=2 and the bucket parity chooses group 3.
pub fn slot_of(bucket: u8, group: usize) -> usize {
    let bit = if group == 3 {
        (bucket.count_ones() & 1) as usize
    } else {
        usize::from((bucket >> group) & 1)
    };
    2 * group + bit
}

pub fn digest_slots(whole: &[u8]) -> [usize; 4] {
    expected_slots(whole)
}

/// Least accumulated half-shard bytes first, then the lowest bucket number.
pub fn balanced_buckets(placed: &[Placed]) -> Vec<u8> {
    let mut loads = [0u64; SLOTS];
    let mut buckets = Vec::new();
    for object in placed {
        let bucket = (0..SLOTS)
            .min_by_key(|bucket| (loads[*bucket], *bucket))
            .expect("eight buckets");
        loads[bucket] += half(object.whole.len());
        buckets.push(bucket as u8);
    }
    buckets
}

/// Every durable load the marker reports must equal the placement computed
/// from reconstructed bodies.
pub fn assert_loads(state: &Value, placed: &[Placed]) {
    let mut buckets = [0u64; SLOTS];
    let mut external = 0u64;
    let mut odd = 0u64;
    for object in placed {
        external += object.whole.len() as u64;
        if object.whole.len() % 2 == 1 {
            odd += 1;
        }
        buckets[usize::from(bucket_of(&object.slots))] += half(object.whole.len());
    }
    assert_eq!(state["external_bytes"], json!(external), "{state}");
    assert_eq!(state["odd_ranges"], json!(odd), "{state}");
    assert_eq!(state["bucket_bytes"], json!(buckets), "{state}");
    assert_eq!(
        buckets.iter().sum::<u64>(),
        (external + odd) / 2,
        "half-shard bytes disagree with the object lengths"
    );

    let mut slots = [0u64; SLOTS];
    let mut links = [[0u64; SLOTS]; SLOTS];
    for (bucket, load) in buckets.iter().enumerate() {
        for group in 0..PAIRS {
            let first = slot_of(bucket as u8, group);
            slots[first] += load;
            for other in group + 1..PAIRS {
                links[first][slot_of(bucket as u8, other)] += load;
            }
        }
    }
    assert_eq!(state["slot_bytes"], json!(slots), "{state}");
    let peak = links.iter().flatten().copied().max().unwrap_or(0);
    assert_eq!(
        state["peak_link_bytes"],
        json!(peak),
        "the busiest two-slot link disagrees: {state}"
    );
}
