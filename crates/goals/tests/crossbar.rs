//! Deterministic structural geometry for two orthogonal crossbar queries. Synthetic only.

use qoredb_goals::canonical::sha256_hex;
use serde_json::{Map, Value, json};
use std::collections::BTreeSet;

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/crossbar-protocol.md");
const LOGICAL_2PB: u64 = 2_000_000_000_000_000;
const CELLS: usize = 16;
type Layout = [u8; CELLS];

fn payload(cell: usize) -> Vec<u8> {
    format!("event-{cell:02}-distinct-payload").into_bytes()
}

fn line_cells(along_rows: bool, index: usize) -> [usize; 4] {
    std::array::from_fn(|k| {
        if along_rows {
            index * 4 + k
        } else {
            k * 4 + index
        }
    })
}

fn expected_line(along_rows: bool, index: usize) -> Vec<(usize, Vec<u8>)> {
    (0..CELLS)
        .filter(|cell| {
            if along_rows {
                cell / 4 == index
            } else {
                cell % 4 == index
            }
        })
        .map(|cell| (cell, payload(cell)))
        .collect()
}

struct Site {
    directory: [(u8, u8, String); CELLS],
    banks: [Vec<Option<Vec<u8>>>; 4],
}

impl Site {
    fn build(layout: &Layout) -> Self {
        let mut banks: [Vec<Option<Vec<u8>>>; 4] = std::array::from_fn(|_| Vec::new());
        let directory = std::array::from_fn(|cell| {
            let bank = layout[cell];
            let slots = &mut banks[bank as usize];
            let offset = slots.len() as u8;
            let bytes = payload(cell);
            let stamp = sha256_hex(&bytes);
            slots.push(Some(bytes));
            (bank, offset, stamp)
        });
        Self { directory, banks }
    }
}

struct LineResult {
    contacts: Vec<u8>,
    members: Vec<(usize, Vec<u8>)>,
}

fn retrieve_line(site: &Site, along_rows: bool, index: usize) -> Result<LineResult, &'static str> {
    let mut used = [false; 4];
    let mut members = Vec::new();
    for cell in line_cells(along_rows, index) {
        let (bank, offset, ref stamp) = site.directory[cell];
        let b = bank as usize;
        let bank_slots = site.banks.get(b).ok_or("missing member")?;
        let slot = bank_slots.get(offset as usize).ok_or("missing member")?;
        let value = slot.as_ref().ok_or("missing member")?.clone();
        if &sha256_hex(&value) != stamp {
            return Err("swapped or corrupted member");
        }
        used[b] = true;
        members.push((cell, value));
    }
    let contacts = used
        .iter()
        .enumerate()
        .filter_map(|(bank, &open)| open.then_some(bank as u8))
        .collect();
    Ok(LineResult { contacts, members })
}

fn damaged_member_checks() -> bool {
    let rows = axis_layout(true);
    let mut missing = Site::build(&rows);
    let (bank, offset, _) = missing.directory[0];
    missing.banks[bank as usize][offset as usize] = None;
    let mut swapped = Site::build(&rows);
    let (first_bank, first_offset, _) = swapped.directory[0];
    let (second_bank, second_offset, _) = swapped.directory[4];
    let first = swapped.banks[first_bank as usize][first_offset as usize].take();
    let second = swapped.banks[second_bank as usize][second_offset as usize].take();
    swapped.banks[first_bank as usize][first_offset as usize] = second;
    swapped.banks[second_bank as usize][second_offset as usize] = first;
    retrieve_line(&missing, true, 0).err() == Some("missing member")
        && retrieve_line(&swapped, true, 0).err() == Some("swapped or corrupted member")
}

fn axis_layout(by_row: bool) -> Layout {
    std::array::from_fn(|cell| {
        if by_row {
            (cell / 4) as u8
        } else {
            (cell % 4) as u8
        }
    })
}

fn grid_layout() -> Layout {
    std::array::from_fn(|cell| (((cell / 4) / 2) * 2 + (cell % 4) / 2) as u8)
}

fn balanced(layout: &Layout) -> bool {
    let mut count = [0u8; 4];
    for &bank in layout {
        if bank >= 4 {
            return false;
        }
        count[bank as usize] += 1;
    }
    count == [4; 4]
}

fn line_contacts(layout: &Layout, along_rows: bool, index: usize) -> u8 {
    let mask = line_cells(along_rows, index)
        .into_iter()
        .fold(0u8, |mask, cell| mask | (1 << layout[cell]));
    mask.count_ones() as u8
}

fn contacts(layout: &Layout) -> (u8, u8) {
    let rows = (0..4)
        .map(|i| line_contacts(layout, true, i))
        .max()
        .unwrap();
    let cols = (0..4)
        .map(|i| line_contacts(layout, false, i))
        .max()
        .unwrap();
    (rows, cols)
}

fn diagonal_contacts() -> (u8, u8) {
    let mut rows = [0u8; 4];
    let mut cols = [0u8; 4];
    for (i, (row, col)) in rows.iter_mut().zip(cols.iter_mut()).enumerate() {
        let bit = 1u8 << i;
        *row |= bit;
        *col |= bit;
    }
    let worst = |m: [u8; 4]| m.iter().map(|x| x.count_ones() as u8).max().unwrap();
    (worst(rows), worst(cols))
}

fn walk_balanced(
    pos: usize,
    used: [u8; 4],
    max_used: i8,
    cells: &mut Layout,
    visit: &mut impl FnMut(&Layout),
) {
    if pos == CELLS {
        visit(cells);
        return;
    }
    let limit = (max_used + 2).min(4) as u8;
    for bank in 0..limit {
        let index = bank as usize;
        if used[index] == 4 {
            continue;
        }
        cells[pos] = bank;
        let mut next = used;
        next[index] += 1;
        walk_balanced(pos + 1, next, max_used.max(bank as i8), cells, visit);
    }
}

fn for_each_balanced_layout(mut visit: impl FnMut(&Layout)) {
    walk_balanced(0, [0; 4], -1, &mut [0; CELLS], &mut visit);
}

fn factorial(n: u64) -> u64 {
    (1..=n).product()
}

fn owner_permutations() -> Vec<[u8; 4]> {
    let mut out = Vec::new();
    for a in 0..4u8 {
        for b in 0..4u8 {
            if b == a {
                continue;
            }
            for c in 0..4u8 {
                if c != a && c != b {
                    out.push([a, b, c, 6 - a - b - c]);
                }
            }
        }
    }
    out
}

fn nondominated(counts: &[[u64; 5]; 5]) -> Vec<(u8, u8)> {
    let mut all = Vec::new();
    for (r, row) in counts.iter().enumerate().skip(1) {
        for (c, &count) in row.iter().enumerate().skip(1) {
            if count > 0 {
                all.push((r as u8, c as u8));
            }
        }
    }
    let mut out = all.clone();
    out.retain(|a| !all.iter().any(|b| b != a && b.0 <= a.0 && b.1 <= a.1));
    out
}

#[test]
fn deterministic_geometry_report() {
    let grid = grid_layout();
    let rows = axis_layout(true);
    let columns = axis_layout(false);
    assert!(balanced(&grid) && balanced(&rows) && balanced(&columns));
    let grid_contacts = contacts(&grid);
    assert_eq!(grid_contacts, (2, 2));
    assert_eq!(contacts(&rows), (1, 4));
    assert_eq!(contacts(&columns), (4, 1));

    let unique: BTreeSet<_> = (0..CELLS).map(payload).collect();
    assert_eq!(unique.len(), CELLS);

    let labeled = factorial(16) / factorial(4).pow(4);
    let formula = labeled / factorial(4);
    assert_eq!(formula, 2_627_625);
    assert_eq!(labeled, formula * factorial(4));

    let mut counts = [[0u64; 5]; 5];
    let mut total = 0u64;
    let mut bad_product = 0u64;
    for_each_balanced_layout(|layout| {
        assert!(balanced(layout));
        let (r, c) = contacts(layout);
        counts[r as usize][c as usize] += 1;
        total += 1;
        if u16::from(r) * u16::from(c) < 4 {
            bad_product += 1;
        }
    });
    assert_eq!(total, formula);
    assert_eq!(bad_product, 0);
    assert_eq!((counts[1][4], counts[4][1]), (1, 1));
    assert!(counts[2][2] > 0);

    let mut observed = Vec::new();
    for (r, row) in counts.iter().enumerate().skip(1) {
        for (c, &count) in row.iter().enumerate().skip(1) {
            if count > 0 {
                observed.push((r as u8, c as u8));
            }
        }
    }
    let min_product = observed
        .iter()
        .map(|&(r, c)| u16::from(r) * u16::from(c))
        .min()
        .unwrap();
    assert_eq!(min_product, 4);
    let nd = nondominated(&counts);
    assert_eq!(nd, vec![(1, 4), (2, 2), (4, 1)]);
    let min_max = observed.iter().map(|&(r, c)| r.max(c)).min().unwrap();
    assert_eq!(min_max, 2);

    let diagonal = diagonal_contacts();
    assert_eq!(diagonal, (1, 1));
    let diagonal_product = u16::from(diagonal.0) * u16::from(diagonal.1);
    assert_eq!(diagonal_product, 1);

    let permutations = owner_permutations();
    let duplicated_cells = 12u64;
    let mut owner_pairs = 0u64;
    for row_owner in &permutations {
        for column_owner in &permutations {
            let mut copies = 0u64;
            for &rb in row_owner {
                for &cb in column_owner {
                    copies += if rb == cb { 1 } else { 2 };
                }
            }
            assert_eq!(copies - CELLS as u64, duplicated_cells);
            owner_pairs += 1;
        }
    }
    assert_eq!(owner_pairs, 576);

    let two_copy_baseline = LOGICAL_2PB * 2;
    let one_survivor_duplicated = LOGICAL_2PB / CELLS as u64 * duplicated_cells;
    let one_survivor_union = LOGICAL_2PB + one_survivor_duplicated;
    let two_survivor_extra = one_survivor_duplicated * 2;
    assert_eq!(one_survivor_duplicated, 1_500_000_000_000_000);
    assert_eq!(one_survivor_union, 3_500_000_000_000_000);
    assert_eq!(two_survivor_extra, 3_000_000_000_000_000);

    let rows_site = Site::build(&rows);
    let columns_site = Site::build(&columns);
    let mut records = Vec::new();
    let mut single_contact_records = 0u64;
    let mut fanout_records = 0u64;
    let mut max_contacts = 0u64;
    for (lost, site, survivor) in [
        ("A_rows", &columns_site, "B_columns"),
        ("B_columns", &rows_site, "A_rows"),
    ] {
        for (kind, along_rows) in [("request_all", true), ("entity_union", false)] {
            for index in 0..4 {
                let expected = expected_line(along_rows, index);
                let retrieved = retrieve_line(site, along_rows, index).expect("exact fallback");
                let exact = retrieved.members == expected;
                assert!(exact);
                let contacts = retrieved.contacts.len() as u64;
                max_contacts = max_contacts.max(contacts);
                if contacts == 1 {
                    single_contact_records += 1;
                } else {
                    fanout_records += 1;
                }
                records.push(json!({
                    "lost": lost, "survivor": survivor,
                    "query": format!("{kind}:{index}"),
                    "contacts": contacts, "banks": retrieved.contacts,
                    "members": retrieved.members.len(), "exact": exact
                }));
            }
        }
    }
    assert_eq!(records.len(), 16);
    assert_eq!((single_contact_records, fanout_records), (8, 8));
    assert_eq!(max_contacts, 4);

    let mut routes = Vec::new();
    for p in [4u64, 16, 64, 256] {
        let mut n = 1u64;
        while n * n < p {
            n += 1;
        }
        assert_eq!(n * n, p);
        let cells = p * p;
        routes.push(json!({
            "p": p, "n": n, "cells": cells,
            "row_contacts": n, "column_contacts": n, "route_product": n * n,
            "duplicated_cells": cells - p,
            "duplicate_numerator": p - 1, "duplicate_denominator": p,
            "duplicated_bytes_uniform_2pb": LOGICAL_2PB / p * (p - 1)
        }));
    }

    let mut metrics = Map::new();
    for (r, row) in counts.iter().enumerate().skip(1) {
        for (c, &count) in row.iter().enumerate().skip(1) {
            if count > 0 {
                metrics.insert(format!("{r}x{c}"), json!(count));
            }
        }
    }
    let nd_json: Vec<Value> = nd.iter().map(|(r, c)| json!(format!("{r}x{c}"))).collect();
    let report = json!({
        "schema": "qoredb-goals/crossbar-geometry/v1",
        "protocol_sha256": sha256_hex(PROTOCOL),
        "synthetic": true, "nonpromotion": true,
        "qualification_evidence": false, "promotion": false,
        "deployment_authorized": false,
        "timing": false, "probabilistic": false, "performance_claim": false,
        "strongest_control": "balanced rectangular ownership (2x2 blocks over four disjoint banks); exact directory reaches offsets; no authority change",
        "authority_change": false,
        "line_semantics": {
            "request": "all events for one request ID (row)", "entity_is_single_point": false,
            "entity_union": "union over all pinned versions and old cuts for the fixed entity column owner set",
            "per_version_directory": "locates one point without requiring every member of the union"
        },
        "balanced_grid": {
            "row_contacts": grid_contacts.0, "column_contacts": grid_contacts.1,
            "product": u16::from(grid_contacts.0) * u16::from(grid_contacts.1),
            "optimal_max_contacts": min_max, "layouts": counts[2][2]},
        "directory": {"cells": CELLS, "offsets_per_bank": 4, "mapping": "ideal_cell_to_bank_offset_digest"},
        "enumeration": {
            "cells": CELLS, "banks": 4, "cells_per_bank": 4,
            "labeled_assignments": labeled, "bank_renaming_quotient": factorial(4),
            "formula": "16!/(4!^4*4!)", "expected_layouts": formula,
            "enumerated_layouts": total, "product_ge_4": bad_product == 0,
            "min_product": min_product, "metrics": metrics, "nondominated": nd_json,
            "balanced_grid_optimal": min_max == 2
        },
        "diagonal_only": {
            "active_cells": 4, "row_contacts": diagonal.0, "column_contacts": diagonal.1,
            "product": diagonal_product, "all_pairs_density_required": true
        },
        "single_contact_both": {
            "owner_pairs": owner_pairs, "cells": CELLS,
            "duplicated_cells_per_survivor": duplicated_cells, "duplicated_fraction": "3/4",
            "two_copy_baseline_bytes": two_copy_baseline,
            "one_survivor_duplicated_bytes": one_survivor_duplicated,
            "one_survivor_union_min_bytes": one_survivor_union,
            "lower_bound_bytes_replicated_above_two_copy_baseline": two_survivor_extra,
            "two_survivors_extra_copies_per_32": duplicated_cells * 2,
            "uniform_independent_payload_conditioned": true
        },
        "fractured_mirror": {
            "voters": 3, "accepting_sites": 2,
            "present_sites": ["A_rows", "B_columns"], "missing_voter_layouts": 1,
            "single_query_id_count": records.len() / 2,
            "request_query_ids": 4, "entity_query_ids": 4,
            "entity_scope": "union_over_all_pinned_versions_and_old_cuts",
            "entity_single_point_required": false, "per_version_directory": true,
            "contact_records": records.len(), "single_contact_records": single_contact_records,
            "fanout_records": fanout_records, "max_contacts": max_contacts,
            "one_contact_credit_for_fanout": false, "fallback": "bounded_exact_or_refused",
            "missing_or_swapped_refused": damaged_member_checks(),
            "records": records
        },
        "square_ownership": {
            "definition": "p=n^2 banks in an n x n grid, each owning an n x n block of the p x p all-pairs grid",
            "rows": routes}
    });
    assert_eq!(report["protocol_sha256"].as_str().unwrap().len(), 64);
    let line = serde_json::to_string(&report).unwrap();
    println!("\nQOREDB_CROSSBAR_GEOMETRY {line}");
}

#[test]
fn negative_controls_reject_skew_unbalanced_and_fanout_credit() {
    assert!(!balanced(&[0u8; 16]));
    let mut skew = grid_layout();
    skew[0] = 3;
    assert!(!balanced(&skew));

    let diagonal = diagonal_contacts();
    assert_eq!(diagonal, (1, 1));
    assert!(u16::from(diagonal.0) * u16::from(diagonal.1) < 4);

    let rows = axis_layout(true);
    let columns = axis_layout(false);
    assert_eq!(line_contacts(&columns, true, 0), 4);
    assert_eq!(line_contacts(&rows, false, 0), 4);
    let mut bad = Site::build(&columns);
    bad.directory[0].1 = u8::MAX;
    assert!(retrieve_line(&bad, false, 0).is_err());
    assert!(damaged_member_checks());
}
