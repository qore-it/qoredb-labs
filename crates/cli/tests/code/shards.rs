//! Independent shard math and status assertions for the systematic (4,2) code.
//! Every check derives its expectation from reconstructed bytes rather than a
//! stored digest, the engine's placement helper or an assumed length.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::support::{PAIRS, SLOTS, sha256, shard_files, slot_shards};

/// Multiplication by x in GF(256) modulo the polynomial 0x11d.
pub fn xtime(byte: u8) -> u8 {
    (byte << 1) ^ if byte & 0x80 != 0 { 0x1d } else { 0 }
}

/// The four rows of the systematic (4,2) code over the whole object bytes.
pub fn encode(role: usize, bytes: &[u8]) -> Vec<u8> {
    bytes
        .chunks(2)
        .map(|pair| {
            let a = pair[0];
            let b = pair.get(1).copied().unwrap_or(0);
            match role {
                0 => a,
                1 => b,
                2 => a ^ b,
                3 => a ^ xtime(b),
                _ => unreachable!("four roles"),
            }
        })
        .collect()
}

fn inverse_xtime(target: u8) -> u8 {
    (0..=255u8)
        .find(|byte| xtime(*byte) == target)
        .expect("xtime is a bijection")
}

fn third_times(target: u8) -> u8 {
    (0..=255u8)
        .find(|byte| byte ^ xtime(*byte) == target)
        .expect("1+x is invertible")
}

/// Recovers one (even, odd) byte pair from any two distinct roles.
fn solve(first: (usize, u8), second: (usize, u8)) -> (u8, u8) {
    let ((i, x), (j, y)) = if first.0 < second.0 {
        (first, second)
    } else {
        (second, first)
    };
    match (i, j) {
        (0, 1) => (x, y),
        (0, 2) => (x, x ^ y),
        (0, 3) => (x, inverse_xtime(x ^ y)),
        (1, 2) => (x ^ y, x),
        (1, 3) => (y ^ xtime(x), x),
        (2, 3) => {
            let b = third_times(x ^ y);
            (x ^ b, b)
        }
        _ => panic!("two distinct roles are required, got {i} and {j}"),
    }
}

fn interleave(first: (usize, &[u8]), second: (usize, &[u8])) -> Vec<u8> {
    assert_eq!(first.1.len(), second.1.len(), "shards differ in length");
    let mut bytes = Vec::with_capacity(first.1.len() * 2);
    for (&x, &y) in first.1.iter().zip(second.1) {
        let (a, b) = solve((first.0, x), (second.0, y));
        bytes.push(a);
        bytes.push(b);
    }
    bytes
}

/// Rebuilds one whole object from any two shards and authenticates it against
/// its own name, which is the whole-object digest. No stored length is used.
pub fn reconstruct(name: &str, first: (usize, &[u8]), second: (usize, &[u8])) -> Vec<u8> {
    let expected = name
        .strip_suffix(".q42")
        .unwrap_or_else(|| panic!("shard name {name} does not end in .q42"));
    let first = (role_of(first.0, name), first.1);
    let second = (role_of(second.0, name), second.1);
    let raw = interleave(first, second);
    if sha256(&raw) == expected {
        return raw;
    }
    if raw.last() == Some(&0) {
        let trimmed = &raw[..raw.len() - 1];
        if sha256(trimmed) == expected {
            return trimmed.to_vec();
        }
    }
    panic!("shards of {name} do not reconstruct the named object");
}

/// The name carries the whole-object digest, so digest[0] fixes which role a
/// pair holds without any stored metadata.
pub fn role_of(slot: usize, name: &str) -> usize {
    let stem = name
        .strip_suffix(".q42")
        .unwrap_or_else(|| panic!("shard name {name} does not end in .q42"));
    let first = u8::from_str_radix(&stem[0..2], 16).expect("digest byte 0");
    (slot / 2 + PAIRS - usize::from(first) % PAIRS) % PAIRS
}

/// Role assignment: role i belongs to group (digest[0]+i)%4 at the slot chosen
/// by bit `group` of digest[1]. Verified from the reconstructed bytes.
pub fn expected_slots(object: &[u8]) -> [usize; 4] {
    let digest = Sha256::digest(object);
    std::array::from_fn(|role| {
        let group = (usize::from(digest[0]) + role) % PAIRS;
        2 * group + usize::from((digest[1] >> group) & 1)
    })
}

/// Half-shard bytes per slot derived from a sixteen-entry mask census.
pub fn mask_slots(loads: &[u64; 16]) -> [u64; SLOTS] {
    let mut slots = [0u64; SLOTS];
    for (mask, load) in loads.iter().enumerate() {
        for group in 0..PAIRS {
            slots[slot_bit(mask as u8, group)] += load;
        }
    }
    slots
}

/// Busiest two-group flow derived from a sixteen-entry mask census.
pub fn mask_peak(loads: &[u64; 16]) -> u64 {
    let mut links = [[0u64; SLOTS]; SLOTS];
    for (mask, load) in loads.iter().enumerate() {
        for first in 0..PAIRS {
            for second in first + 1..PAIRS {
                links[slot_bit(mask as u8, first)][slot_bit(mask as u8, second)] += load;
            }
        }
    }
    links.iter().flatten().copied().max().unwrap_or(0)
}

/// Slot low bits are mask bits 0..3, one per group.
pub fn slot_bit(mask: u8, group: usize) -> usize {
    2 * group + usize::from((mask >> group) & 1)
}

pub struct ObjectShards {
    pub name: String,
    pub slots: Vec<(usize, Vec<u8>)>,
}

/// Every shard name with the slots that hold it, in slot order.
pub fn objects(code: &Path) -> Vec<ObjectShards> {
    let mut grouped: Vec<ObjectShards> = Vec::new();
    for slot in 0..SLOTS {
        for file in slot_shards(code, slot) {
            let name = file
                .file_name()
                .expect("shard name")
                .to_string_lossy()
                .into_owned();
            let bytes = fs::read(&file).expect("read shard");
            match grouped.iter_mut().find(|object| object.name == name) {
                Some(object) => object.slots.push((slot, bytes)),
                None => grouped.push(ObjectShards {
                    name,
                    slots: vec![(slot, bytes)],
                }),
            }
        }
    }
    grouped.sort_by(|a, b| a.name.cmp(&b.name));
    grouped
}

/// Verifies the whole coded layout independently: one shard per pair, the
/// exact (4,2) rows, ceil(length/2) bytes per file, and every one of the six
/// shard pairs reconstructing the named object.
pub fn assert_four_shards(code: &Path, external_ranges: u64) {
    let files = shard_files(code);
    assert_eq!(
        files.len() as u64,
        4 * external_ranges,
        "expected four shards of each sealed range below {}: {files:?}",
        code.display()
    );
    for pair in 0..PAIRS {
        let count =
            slot_shards(code, pair * 2).len() as u64 + slot_shards(code, pair * 2 + 1).len() as u64;
        assert_eq!(
            count, external_ranges,
            "pair {pair} must hold one shard of every range, found {count}"
        );
    }
    let objects = objects(code);
    assert_eq!(objects.len() as u64, external_ranges, "object count");
    for object in objects {
        assert_eq!(
            object.slots.len(),
            4,
            "{} shard count: {:?}",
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
        let expected = expected_slots(&whole);
        let mut file_slots: Vec<usize> = object.slots.iter().map(|(slot, _)| *slot).collect();
        let mut assigned = expected.to_vec();
        file_slots.sort_unstable();
        assigned.sort_unstable();
        assert_eq!(
            file_slots, assigned,
            "{} is not placed by digest[0]/digest[1]",
            object.name
        );
        let expected_length = whole.len().div_ceil(2);
        for (slot, bytes) in &object.slots {
            assert_eq!(
                bytes.len(),
                expected_length,
                "{} shard at slot-{slot} is not ceil(length/2)",
                object.name
            );
            let role = role_of(*slot, &object.name);
            assert_eq!(
                *slot, expected[role],
                "{} role {role} sits in the wrong slot",
                object.name
            );
            assert_eq!(
                bytes,
                &encode(role, &whole),
                "{} role {role} at slot-{slot} is not the coded row",
                object.name
            );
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
    }
}

pub const CODE_STATUS_FIELDS: &[&str] = &[
    "store_id",
    "head",
    "external_through",
    "external_ranges",
    "external_bytes",
    "enabled",
    "available_mask",
    "shards",
    "shard_reads",
    "missing",
    "invalid_lengths",
    "pair_checks",
    "pair_rejections",
    "verified_reads",
    "read_bytes",
    "slot_read_bytes",
    "created",
    "reused",
    "written_bytes",
    "readback_bytes",
];

pub const CODE_COUNTERS: &[&str] = &[
    "shard_reads",
    "missing",
    "invalid_lengths",
    "pair_checks",
    "pair_rejections",
    "verified_reads",
    "read_bytes",
    "created",
    "reused",
    "written_bytes",
    "readback_bytes",
];

pub fn assert_code_status(state: &Value) {
    for field in CODE_STATUS_FIELDS {
        assert!(
            state.get(*field).is_some(),
            "code status misses {field}: {state}"
        );
    }
    assert!(state["store_id"].is_array(), "{state}");
    assert!(state["enabled"].is_boolean(), "{state}");
    let mask = state["available_mask"]
        .as_u64()
        .unwrap_or_else(|| panic!("available_mask is not an integer: {state}"));
    assert!(mask <= 255, "available_mask is not u8: {state}");
    let shards = state["shards"]
        .as_u64()
        .unwrap_or_else(|| panic!("shards is not an integer: {state}"));
    assert!(
        shards == 0 || shards == 4,
        "shards must be four or zero: {state}"
    );
    assert_eq!(
        shards == 4,
        state["enabled"].as_bool().unwrap_or(false),
        "four shards exactly when enabled: {state}"
    );
    let slot_bytes = state["slot_read_bytes"]
        .as_array()
        .unwrap_or_else(|| panic!("slot_read_bytes is not an array: {state}"));
    assert_eq!(slot_bytes.len(), SLOTS, "one slot entry: {state}");
    for (index, bytes) in slot_bytes.iter().enumerate() {
        assert!(
            bytes.as_u64().is_some(),
            "slot_read_bytes[{index}] is not a count: {state}"
        );
    }
    for counter in CODE_COUNTERS {
        assert!(
            state[counter].as_u64().is_some(),
            "{counter} is not a count: {state}"
        );
    }
}

pub fn assert_all_counters_zero(state: &Value) {
    for counter in CODE_COUNTERS {
        assert_eq!(
            state[*counter],
            json!(0),
            "{counter} did not reset: {state}"
        );
    }
    let slots = state["slot_read_bytes"].as_array().expect("slot array");
    for (index, bytes) in slots.iter().enumerate() {
        assert_eq!(json!(0), *bytes, "slot {index} was not zero: {state}");
    }
}
