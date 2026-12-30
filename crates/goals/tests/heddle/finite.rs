//! Independent finite checks for equality, tight mixtures, nonuniform visits,
//! padding and the widened-position blind spot of the short-layout screen.

use super::layout::{SLOT_LINES, TILE_BYTES, WIDE_TILE_BYTES};
use serde_json::{Value, json};
use std::collections::BTreeSet;

/// Short-layout lower-bound screen; exact when b is a multiple of four.
pub fn screen(b: u64, extra: u64) -> u64 {
    let capacity = (3 * b).div_ceil(2);
    let incidence = (7 * b).saturating_sub(2 * extra).div_ceil(4);
    capacity.max(incidence)
}

pub fn bound(b: u64, extra: u64) -> u64 {
    assert_eq!(
        b % 4,
        0,
        "perfect nine-line packing needs b multiple of four"
    );
    screen(b, extra)
}

fn line_set_counts(slot_lines: &[Vec<usize>]) -> (BTreeSet<usize>, u64) {
    let mut lines = BTreeSet::new();
    let mut touches = 0_u64;
    for lines_for_slot in slot_lines {
        touches += lines_for_slot.len() as u64;
        lines.extend(lines_for_slot.iter().copied());
    }
    (lines, touches)
}

fn pure_block() -> (u64, u64) {
    let mut slot_lines = [Vec::new(), Vec::new(), Vec::new(), Vec::new()];
    for (slot, lines) in slot_lines.iter_mut().enumerate() {
        for off in 0..12 {
            lines.push((slot * 12 + off) / 8);
        }
        for off in 0..6 {
            lines.push((48 + slot * 6 + off) / 8);
        }
        lines.sort_unstable();
        lines.dedup();
    }
    let (_, touches) = line_set_counts(&slot_lines);
    (6, touches)
}

fn wide_block() -> (u64, u64) {
    let touches = (0..4)
        .map(|slot| {
            let start = slot * 12;
            let mut set = BTreeSet::new();
            set.insert(start / 8);
            set.insert((start + 11) / 8);
            set.insert(6 + slot);
            set.len() as u64
        })
        .sum();
    (6, touches)
}

fn mask_touches(mask: u32) -> (Vec<usize>, u64) {
    let mut lines = BTreeSet::new();
    let mut incidences = 0_u64;
    for (slot, slot_lines) in SLOT_LINES.iter().enumerate() {
        if mask >> slot & 1 == 1 {
            incidences += slot_lines.len() as u64;
            lines.extend(slot_lines.iter().copied());
        }
    }
    (lines.into_iter().collect(), incidences)
}

pub fn proof() -> Value {
    let b = 4;
    let edges = [0, 1, 2, b / 2, b, 10 * b]
        .into_iter()
        .map(|extra| {
            json!({
                "b": b, "extra": extra, "U_lower": bound(b, extra),
                "capacity": 3 * b / 2,
                "incidence": (7 * b / 2).saturating_sub(extra).div_ceil(2)
            })
        })
        .collect::<Vec<_>>();
    json!({
        "tile_bytes": TILE_BYTES,
        "lines_per_four": 9,
        "line_bytes": 8,
        "name_bytes_per_slot": 12,
        "position_bytes_per_slot": 6,
        "U_lower": "max(3b/2, ceil((7b/2 - E)/2)) for b multiple of 4",
        "E": "T - 3b where T is total slot-line incidences",
        "name_incidence_floor": "2b",
        "position_only_incidence_floor": "2 per line",
        "tight": "even E in [0,b/2] by mixtures of 4-slot Heddle blocks and pure columns",
        "b_minus_one": {
            "slot_zero_unchanged": true,
            "touch_lower_bound": "3(b-1)",
            "changed_line_lower_bound": "ceil(9(b-1)/4) = 9b/4 - 2"
        },
        "pitch_caveat": "Pitch leaves need not visit slot 0; do not charge uniform 3b visits; price the constructed layout only",
        "edge_bounds": edges,
        "wide_tile_bytes": WIDE_TILE_BYTES
    })
}

pub fn verify() -> Value {
    let (mut grid_cases, mut tight_mixtures, mut odd_ceil, mut cap_cases) = (0, 0, 0, 0);
    let mut edge = Vec::new();
    for b in [4_u64, 8, 12, 16] {
        let blocks = b / 4;
        assert_eq!(bound(b, 0), 7 * b / 4);
        assert_eq!(bound(b, b / 2), 3 * b / 2);
        let mut previous = u64::MAX;
        for extra in 0..=b {
            let value = bound(b, extra);
            assert!(value <= previous && value >= 3 * b / 2 && value <= 9 * b / 4);
            if extra >= b / 2 {
                assert_eq!(value, 3 * b / 2);
                cap_cases += 1;
            }
            if extra % 2 == 1 {
                odd_ceil += 1;
            }
            if extra % 2 == 0 && extra <= b / 2 {
                assert_eq!(value, 7 * b / 4 - extra / 2);
            }
            previous = value;
            grid_cases += 1;
        }
        for pure_blocks in 0..=blocks {
            let u = 6 * pure_blocks + 7 * (blocks - pure_blocks);
            let extra = 2 * pure_blocks;
            assert_eq!(u, bound(b, extra));
            tight_mixtures += 1;
        }
        if b == 4 {
            edge.push(json!({
                "b": b, "U0": bound(b, 0), "U1": bound(b, 1),
                "U2": bound(b, 2), "U3": bound(b, 3), "Umany": bound(b, 10 * b)
            }));
        }
    }

    let (pure_u, pure_touches) = pure_block();
    assert_eq!((pure_u, pure_touches, bound(4, 2)), (6, 14, 6));
    let (wide_u, wide_touches) = wide_block();
    assert_eq!((wide_u, wide_touches, bound(4, 0) - 1), (6, 12, 6));
    assert!(wide_u < screen(4, 0));

    let mut masks = 0_u64;
    let (mut full_lines, mut full_touches) = (0_usize, 0_u64);
    let (mut slot0_lines, mut slot0_touches) = (0_usize, 0_u64);
    for mask in 1_u32..16 {
        let (lines, incidences) = mask_touches(mask);
        assert!((lines.len() as u64) * 8 >= incidences);
        masks += 1;
        if mask == 0b1111 {
            assert_eq!(lines, (0..9).collect::<Vec<_>>());
            assert_eq!(incidences, 12);
            full_lines = lines.len();
            full_touches = incidences;
        }
        if mask == 0b1110 {
            assert_eq!(lines, (1..9).collect::<Vec<_>>());
            assert_eq!(incidences, 9);
            slot0_lines = lines.len();
            slot0_touches = incidences;
        }
        if matches!(mask, 0b0111 | 0b1011 | 0b1101) {
            assert_eq!(incidences, 9);
        }
    }
    assert_eq!((slot0_touches, slot0_lines, full_lines), (9, 8, 9));

    let padding_names = [true, true, true, false, false];
    let padding_owners: [&[usize]; 5] = [&[0], &[0, 1], &[1], &[0], &[1]];
    let padding_u = padding_names.iter().filter(|&&name| name).count() as u64;
    let padding_t: u64 = padding_owners.iter().map(|s| s.len() as u64).sum();
    let padding = 5 * 8 - 2 * 18;
    let single = padding_owners
        .iter()
        .zip(padding_names.iter())
        .filter(|pair| !*pair.1 && pair.0.len() == 1)
        .count() as u64;
    assert_eq!((padding_u, padding_t, padding, single), (3, 6, 4, 2));
    assert!(padding_u < screen(2, 0));

    json!({
        "grid_cases": grid_cases,
        "tight_mixture_cases": tight_mixtures,
        "odd_E_ceil_cases": odd_ceil,
        "beyond_half_E_cap_cases": cap_cases,
        "edges": edge,
        "pure_column_block": {"name_lines": pure_u, "touches": pure_touches, "extra": 2},
        "mask_cases": masks,
        "full_tile": {"lines": full_lines, "touches": full_touches},
        "slot0_unchanged": {
            "lines": slot0_lines, "touches": slot0_touches,
            "changed_line_lower_bound": 7, "touch_lower_bound": 9
        },
        "three_slot_nonuniform": {
            "lines": slot0_lines, "touches": slot0_touches,
            "isolated_change_bytes": 24, "union_changed_bytes": slot0_lines * 8,
            "uniform_tile_touches": 12,
            "note": "Pitch does not visit slot 0 in every leaf; use constructed layout only"
        },
        "padding_counterexample": {
            "b": 2, "lines": 5, "padding_bytes": padding, "U": padding_u, "T": padding_t,
            "screen_U_lower": screen(2, 0), "single_incidence_position_only": single,
            "note": "padding lets a position-only line hold one slot; the two-incidence floor fails"
        },
        "wide_screen_counterexample": {
            "b": 4, "name_lines": wide_u, "touches": wide_touches,
            "short_screen_U_lower": screen(4, 0), "tile_bytes": WIDE_TILE_BYTES,
            "short_tile_bytes": TILE_BYTES, "cost_bytes": WIDE_TILE_BYTES - TILE_BYTES,
            "note": "8 B positions fill a position-only line alone; U=6 is legal in the 80 B layout"
        }
    })
}
