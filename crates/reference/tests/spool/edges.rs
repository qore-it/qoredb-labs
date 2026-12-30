//! Heddle layout checks and actual scoped, third-leaf, two-step carry cases.
use super::codec::Capsule;
use super::format::{
    NARROW_MAX_ORD, Prefix, Slot, Suffix, decode_tile, encode_tile, lines_for, name_line_set,
    slot_line_set, tile_bytes,
};
use super::gate::Meter;
use super::route::{Interrupt, submit};
use super::store::Store;
use super::support::{capsule, check_all, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

fn heddle_value() -> Value {
    let mut roundtrips = 0u64;
    let mut touched = 0u64;
    for width in 0..=1u8 {
        let suffix = |seed: u8| -> Suffix {
            let mut s = [0u8; 12];
            for (i, b) in s.iter_mut().enumerate() {
                *b = seed.wrapping_add(i as u8);
            }
            s
        };
        let ords: [u64; 4] = if width == 0 {
            [1, 0x0102_0304_0506, (1 << 47) + 3, NARROW_MAX_ORD]
        } else {
            [1, (1 << 48) + 7, u64::MAX, 99]
        };
        let slots = [
            Some(Slot {
                suffix: suffix(0x10),
                ordinal: ords[0],
            }),
            Some(Slot {
                suffix: suffix(0x20),
                ordinal: ords[1],
            }),
            Some(Slot {
                suffix: suffix(0x30),
                ordinal: ords[2],
            }),
            Some(Slot {
                suffix: suffix(0x40),
                ordinal: ords[3],
            }),
        ];
        let raw = encode_tile(width, &slots);
        assert_eq!(raw.len(), tile_bytes(width));
        assert_eq!(decode_tile(width, &raw, 0xf).unwrap(), slots);
        roundtrips += 2;
        if width == 0 {
            let s0 = slots[0].unwrap();
            let s2 = slots[2].unwrap();
            assert_eq!(&raw[..8], &s0.suffix[..8]);
            assert_eq!(&raw[32..36], &s0.suffix[8..]);
            assert_eq!(&raw[36..40], &slots[1].unwrap().suffix[8..]);
            assert_eq!(&raw[40..44], &s2.suffix[8..]);
            assert_eq!(&raw[44..48], &s2.ordinal.to_le_bytes()[..4]);
            assert_eq!(&raw[48..52], &slots[3].unwrap().suffix[8..]);
            assert_eq!(&raw[56..62], &s0.ordinal.to_le_bytes()[..6]);
            assert_eq!(&raw[62..64], &s2.ordinal.to_le_bytes()[4..6]);
            assert_eq!(&raw[64..70], &slots[1].unwrap().ordinal.to_le_bytes()[..6]);
            assert_eq!(&raw[70..72], &slots[3].unwrap().ordinal.to_le_bytes()[4..6]);
        } else {
            for local in 0..4 {
                assert_eq!(
                    &raw[local * 12..(local + 1) * 12],
                    &slots[local].unwrap().suffix
                );
                assert_eq!(
                    &raw[48 + local * 8..56 + local * 8],
                    &slots[local].unwrap().ordinal.to_le_bytes()
                );
            }
        }
        for local in 0..4 {
            let mut next = slots;
            let mut slot = slots[local].unwrap();
            slot.suffix[0] ^= 0xff;
            slot.suffix[11] ^= 0x55;
            slot.ordinal = if width == 0 {
                2 + local as u64
            } else {
                (1 << 48) + 20 + local as u64
            };
            next[local] = Some(slot);
            let raw2 = encode_tile(width, &next);
            let changed = raw
                .as_chunks::<8>()
                .0
                .iter()
                .zip(raw2.as_chunks::<8>().0.iter())
                .filter(|(a, b)| a != b)
                .count();
            assert_eq!(changed, 3);
            assert_eq!(changed, slot_line_set(width, local).len());
            assert_eq!(decode_tile(width, &raw2, 0xf).unwrap(), next);
            touched += changed as u64;
            roundtrips += 1;
        }
        let zero = [
            Some(Slot {
                suffix: [0; 12],
                ordinal: 1,
            }),
            None,
            None,
            None,
        ];
        let raw_zero = encode_tile(width, &zero);
        assert_eq!(decode_tile(width, &raw_zero, 1).unwrap(), zero);
        roundtrips += 1;
        assert_eq!(name_line_set(width).len(), if width == 0 { 7 } else { 6 });
        assert_eq!(lines_for(width), if width == 0 { 9 } else { 10 });
        for local in 0..4 {
            assert_eq!(slot_line_set(width, local).len(), 3);
            let pos = if width == 0 { 7 + local % 2 } else { 6 + local };
            assert!(!name_line_set(width).contains(&pos));
        }
    }
    let zero = Slot {
        suffix: [0; 12],
        ordinal: 1,
    };
    let narrow_max = Slot {
        suffix: [0; 12],
        ordinal: NARROW_MAX_ORD,
    };
    let narrow_over = Slot {
        suffix: [0; 12],
        ordinal: NARROW_MAX_ORD + 1,
    };
    let wide_max = Slot {
        suffix: [0; 12],
        ordinal: u64::MAX,
    };
    let zero_ord = Slot {
        suffix: [0; 12],
        ordinal: 0,
    };
    assert!(zero.validate(0).is_ok() && narrow_max.validate(0).is_ok());
    assert!(narrow_over.validate(0) == Err("ordinal-width"));
    assert!(narrow_over.validate(1).is_ok() && wide_max.validate(1).is_ok());
    assert!(zero_ord.validate(0) == Err("zero-ordinal"));
    assert!(encode_tile(0, &[Some(narrow_max), None, None, None]).len() == 72);
    assert!(
        decode_tile(0, &encode_tile(0, &[Some(narrow_max), None, None, None]), 1).unwrap()[0]
            == Some(narrow_max)
    );
    json!({
        "narrow_tile_bytes": 72,
        "wide_tile_bytes": 80,
        "narrow_name_lines_per_tile": 7,
        "wide_name_lines_per_tile": 6,
        "narrow_name_lines_per_leaf": 14,
        "wide_name_lines_per_leaf": 12,
        "narrow_position_only_lines_per_tile": 2,
        "wide_position_only_lines_per_tile": 4,
        "slot_touches_narrow": [3, 3, 3, 3],
        "slot_touches_wide": [3, 3, 3, 3],
        "roundtrips": roundtrips,
        "isolated_line_touches": touched,
        "all_zero_suffix_with_mask": true,
        "narrow_max_ordinal_ok": true,
        "narrow_over_rejected": true,
        "wide_max_ordinal_ok": true,
        "zero_ordinal_rejected": true,
    })
}

pub fn run(root: &Path) -> (Meter, Value) {
    let dir = root.join("edges");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let mut oracle = Meter::default();
    let mut rows: Vec<Capsule> = Vec::new();
    let mut tag = 1u64;
    let same_suffix = [0xaau8; 12];
    let specs = [
        (1u8, 0u32, [0u8; 12]),
        (2, 0, [0u8; 12]),
        (1, u32::MAX, [0xffu8; 12]),
        (2, u32::MAX, [0xffu8; 12]),
        (1, 1, same_suffix),
        (1, 2, same_suffix),
        (2, 1, same_suffix),
        (2, 2, same_suffix),
    ];
    let scoped_count = specs.len();
    for (scope, high, suffix) in specs {
        let row = capsule(scope, name_for(high, suffix), tag);
        let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        assert_eq!(res.ordinal, tag);
        rows.push(row);
        tag += 1;
    }
    let mut suffix_counts: BTreeMap<Suffix, usize> = BTreeMap::new();
    for row in &rows {
        *suffix_counts
            .entry(row.name[4..].try_into().unwrap())
            .or_default() += 1;
    }
    let equal_groups = suffix_counts.values().filter(|&&n| n > 1).count();
    assert_eq!(*suffix_counts.get(&same_suffix).unwrap(), 4);
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    for row in &rows {
        let reader = store.open_reader(&gate, &mut oracle).unwrap();
        let got =
            super::lookup::lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut oracle)
                .unwrap()
                .unwrap();
        assert!(same(&got, row));
    }
    let pitch_prefix = Prefix { scope: 1, high: 7 };
    let mut two_step = 0u64;
    let mut right_moves = 0u64;
    let mut left_moves = 0u64;
    let mut rechecked = 0u64;
    let values: Vec<u64> = (1..=32u64).map(|x| 10 * x).chain([325, 85]).collect();
    for v in values {
        let row = capsule(1, name_for(7, suffix_value(v)), tag);
        let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        assert_eq!(res.ordinal, tag);
        rows.push(row);
        tag += 1;
    }
    let pin = gate.owner(pitch_prefix).unwrap();
    let owner = store.load_owner_full(&pin, &mut oracle, false).unwrap();
    let occupancy: Vec<usize> = owner
        .leaves
        .iter()
        .map(super::format::Leaf::count)
        .collect();
    assert_eq!(occupancy, vec![8, 1, 8, 8, 8, 1]);
    for v in 171..=178u64 {
        let row = capsule(1, name_for(7, suffix_value(v)), tag);
        let res = submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        if res.stats.max_span >= 2 || res.stats.carry_left + res.stats.carry_right >= 2 {
            two_step += 1;
        }
        if res.stats.carry_right > 0 {
            right_moves += 1;
        }
        if res.stats.carry_left > 0 {
            left_moves += 1;
        }
        rows.push(row);
        tag += 1;
        check_all(&store, &gate, &rows, &mut oracle).unwrap();
        rechecked += rows.len() as u64 * 2;
    }
    assert_eq!((two_step, right_moves, left_moves), (8, 7, 1));
    let pin = gate.owner(pitch_prefix).unwrap();
    let owner = store.load_owner_full(&pin, &mut oracle, false).unwrap();
    assert!(owner.leaves.len() >= 3);
    (
        m.clone(),
        json!({
            "heddle": heddle_value(),
            "scoped_cases": scoped_count,
            "equal_suffix_groups": equal_groups,
            "full_width_zero_and_max": true,
            "pitch_occupancy": occupancy,
            "two_step_updates": two_step,
            "carry_right_updates": right_moves,
            "carry_left_updates": left_moves,
            "leaves_after_growth": owner.leaves.len(),
            "rechecked_directions": rechecked,
            "format_limit":capacity(),
            "work": m.clone(),
            "oracle": oracle,
        }),
    )
}

fn capacity() -> Value {
    use super::{
        format::{B, MAX_LEAVES},
        owner::{decode_owner_file, encode_owner},
        route::derive_owner,
    };
    let prefix = Prefix { scope: 2, high: 9 };
    let max = (B * MAX_LEAVES) as u64;
    let mut current = None;
    for ordinal in 1..=max {
        let member = Slot {
            suffix: suffix_value(ordinal),
            ordinal,
        };
        let (next, _) = derive_owner(current.as_ref(), prefix, member, 0, ordinal).unwrap();
        current = Some(next);
    }
    let owner = current.unwrap();
    let encoded = encode_owner(&owner).unwrap();
    let decoded = decode_owner_file(&encoded.raw, &encoded.root, encoded.chunks).unwrap();
    assert_eq!(decoded, owner);
    let member = Slot {
        suffix: suffix_value(max + 1),
        ordinal: max + 1,
    };
    assert_eq!(
        derive_owner(Some(&decoded), prefix, member, 0, max + 1).unwrap_err(),
        "owner leaf cap"
    );
    assert_eq!(decoded.slots_count(), B * MAX_LEAVES);
    json!({"max_ascending":max,"first_refused":max+1,"encoded_bytes":encoded.raw.len(),
        "on_disk":false})
}
