//! Scale rows, threshold neighbours, scope and packed-separator controls.

use crate::advice;
use serde_json::{Value, json};

const BUDGET_BYTES: u128 = 2_048_000_000_000;
const R_VALUES: [u128; 4] = [1, 2, 3, 4];
const B_VALUES: [u128; 8] = [4, 8, 16, 21, 24, 32, 36, 64];
const COPIES: [u128; 2] = [1, 4];
const SCALES: [(u64, u128); 2] = [(2, 3_586_439_360_000), (10, 17_994_439_360_000)];
const SCAN_LIMIT: u128 = 2048;
const SEPARATOR_BYTES: u128 = 16;

fn num(x: u128) -> u64 {
    u64::try_from(x).expect("fits u64")
}

fn space_blocks(w: u128, leftover: u128) -> u128 {
    let max = u128::MAX;
    let q = max / w;
    let rem = max % w;
    let rem2 = rem + 1;
    let (base, residue) = if rem2 == w { (q + 1, 0) } else { (q, rem2) };
    if residue >= leftover {
        base
    } else {
        base.saturating_sub(1)
    }
}

struct Params {
    w: u128,
    g: u128,
    leftover: u128,
    blocks: u128,
    c_low: u128,
    c_rem: u128,
    k_low: u128,
    k_rem: u128,
    caps_nonbinding: bool,
}

fn params(n: u128, b: u128, r: u128) -> Params {
    let w = b * r + 1;
    let g = n / w;
    assert!(g > 0);
    let leftover = n - g * w;
    let blocks = space_blocks(w, leftover);
    assert!(blocks >= g);
    let c_low = blocks / g;
    let c_rem = blocks % g;
    let breakpoints = n - 1;
    let k_low = breakpoints / g;
    let k_rem = breakpoints % g;
    let max_k = if k_rem > 0 { k_low + 1 } else { k_low };
    Params {
        w,
        g,
        leftover,
        blocks,
        c_low,
        c_rem,
        k_low,
        k_rem,
        caps_nonbinding: c_low >= max_k,
    }
}

fn budget_checks(bytes: u128) -> Value {
    let rows: Vec<Value> = COPIES
        .iter()
        .map(|&copies| {
            let total = bytes * copies;
            json!({
                "copies": copies,
                "total_lower_bytes": num(total),
                "exceeds_budget": total > BUDGET_BYTES
            })
        })
        .collect();
    json!(rows)
}

fn case(n: u128, b: u128, r: u128) -> Value {
    let p = params(n, b, r);
    let bytes = advice::bytes(n, b, r);
    json!({
        "r": num(r), "b": num(b), "w": num(p.w), "g": num(p.g),
        "leftover": num(p.leftover),
        "address_blocks": p.blocks.to_string(),
        "capacity_low": p.c_low.to_string(),
        "capacity_high": (p.c_low + 1).to_string(),
        "capacity_high_count": p.c_rem.to_string(),
        "breakpoint_low": num(p.k_low),
        "breakpoint_high_count": p.k_rem.to_string(),
        "capacities_nonbinding": p.caps_nonbinding,
        "bytes": num(bytes),
        "budget": budget_checks(bytes)
    })
}

fn threshold_b(n: u128, r: u128, copies: u128) -> Value {
    let mut last_excluded = None;
    for b in 1_u128..=SCAN_LIMIT {
        let bytes = advice::bytes(n, b, r);
        let total = bytes * copies;
        if total <= BUDGET_BYTES {
            let (prev_b, prev_bytes) = match last_excluded {
                Some((value, amount)) => (Some(value), Some(amount)),
                None => (None, None),
            };
            return json!({
                "scope": 1, "r": num(r), "copies": num(copies),
                "last_excluded_b": prev_b.map(num),
                "last_excluded_bytes": prev_bytes.map(num),
                "last_excluded_total_bytes": prev_bytes.map(|v| num(v * copies)),
                "first_not_excluded_b": num(b),
                "first_not_excluded_bytes": num(bytes),
                "first_not_excluded_total_bytes": num(total),
                "scan_limit": num(SCAN_LIMIT)
            });
        }
        last_excluded = Some((b, bytes));
    }
    panic!("no capacity threshold within scan limit");
}

fn threshold_r(n: u128, b: u128, copies: u128) -> Value {
    let mut last_excluded = None;
    for r in 1_u128..=SCAN_LIMIT {
        let bytes = advice::bytes(n, b, r);
        let total = bytes * copies;
        if total <= BUDGET_BYTES {
            let (prev_r, prev_bytes) = match last_excluded {
                Some((value, amount)) => (Some(value), Some(amount)),
                None => (None, None),
            };
            return json!({
                "scope": 1, "b": num(b), "copies": num(copies),
                "last_excluded_r": prev_r.map(num),
                "last_excluded_bytes": prev_bytes.map(num),
                "last_excluded_total_bytes": prev_bytes.map(|v| num(v * copies)),
                "first_not_excluded_r": num(r),
                "first_not_excluded_bytes": num(bytes),
                "first_not_excluded_total_bytes": num(total),
                "scan_limit": num(SCAN_LIMIT)
            });
        }
        last_excluded = Some((r, bytes));
    }
    panic!("no r threshold within scan limit");
}

fn split_bytes(n: u128, b: u128, r: u128, scopes: u128) -> u128 {
    let low = n / scopes;
    let high_count = n % scopes;
    let high = low + 1;
    high_count * advice::bytes(high, b, r) + (scopes - high_count) * advice::bytes(low, b, r)
}

fn scope_threshold_b(n: u128, r: u128, copies: u128, scopes: u128) -> Value {
    let mut last_excluded = None;
    for b in 1_u128..=SCAN_LIMIT {
        let bytes = split_bytes(n, b, r, scopes);
        let total = bytes * copies;
        if total <= BUDGET_BYTES {
            assert!(last_excluded.is_some(), "scope threshold above scan limit");
            let (prev_b, prev_bytes): (u128, u128) = last_excluded.unwrap();
            return json!({
                "scopes": num(scopes), "r": num(r), "copies": num(copies),
                "last_excluded_b": num(prev_b),
                "last_excluded_bytes": num(prev_bytes),
                "last_excluded_total_bytes": num(prev_bytes * copies),
                "first_not_excluded_b": num(b),
                "first_not_excluded_bytes": num(bytes),
                "first_not_excluded_total_bytes": num(total)
            });
        }
        last_excluded = Some((b, bytes));
    }
    panic!("no scope threshold within scan limit");
}

fn separator_bytes(n: u128, b: u128) -> u128 {
    SEPARATOR_BYTES * (n.div_ceil(b) - 1)
}

fn separator_control(n: u128) -> Value {
    let mut rows = Vec::new();
    for &b in &B_VALUES {
        let bytes = separator_bytes(n, b);
        assert!(
            advice::bytes(n, b, 1) <= bytes,
            "lower bound must not exceed packed-separator control"
        );
        rows.push(json!({
            "b": num(b),
            "leaves": num(n.div_ceil(b)),
            "separator_bytes": SEPARATOR_BYTES,
            "bytes": num(bytes),
            "budget": budget_checks(bytes)
        }));
    }
    let mut thresholds = Vec::new();
    for &copies in &COPIES {
        let mut found = None;
        let mut last = None;
        for b in 1_u128..=SCAN_LIMIT {
            let bytes = separator_bytes(n, b);
            let total = bytes * copies;
            if total <= BUDGET_BYTES {
                let (prev_b, prev_bytes): (u128, u128) = last.unwrap();
                found = Some(json!({
                    "copies": num(copies),
                    "last_excluded_b": num(prev_b),
                    "last_excluded_bytes": num(prev_bytes),
                    "last_excluded_total_bytes": num(prev_bytes * copies),
                    "first_not_excluded_b": num(b),
                    "first_not_excluded_bytes": num(bytes),
                    "first_not_excluded_total_bytes": num(total)
                }));
                break;
            }
            last = Some((b, bytes));
        }
        thresholds.push(found.expect("separator threshold found"));
    }
    json!({
        "assumptions": "full leaves up to capacity b, omitted first-leaf cut, full 128-bit packed separator per remaining leaf, dense physical page numbering and inverse granted free, no alignment or extra headers",
        "rows": rows,
        "thresholds": thresholds
    })
}

fn scale_row(pb: u64, n: u128) -> Value {
    let one_page = (4..=32).map(|b| advice::bytes(n, b, 1)).collect::<Vec<_>>();
    let mut cases = Vec::new();
    for &r in &R_VALUES {
        for &b in &B_VALUES {
            cases.push(case(n, b, r));
        }
    }
    let thresholds_b: Vec<Value> = R_VALUES
        .iter()
        .flat_map(|&r| COPIES.iter().map(move |&c| threshold_b(n, r, c)))
        .collect();
    let thresholds_r: Vec<Value> = B_VALUES
        .iter()
        .flat_map(|&b| COPIES.iter().map(move |&c| threshold_r(n, b, c)))
        .collect();
    let scope_thresholds: Vec<Value> = [2_u128, 4]
        .iter()
        .flat_map(|&scopes| {
            R_VALUES.iter().flat_map(move |&r| {
                COPIES
                    .iter()
                    .map(move |&c| scope_threshold_b(n, r, c, scopes))
            })
        })
        .collect();
    json!({
        "pb": pb,
        "old_names": num(n),
        "scope": 1,
        "cases": cases,
        "thresholds_b": thresholds_b,
        "thresholds_r": thresholds_r,
        "scope_thresholds": scope_thresholds,
        "one_page":one_page,
        "separator_control": separator_control(n),
        "compressed_control":super::packed::control(n,BUDGET_BYTES)
    })
}

fn one_page() -> Vec<Value> {
    let n = SCALES[0].1;
    (4_u128..=32)
        .map(|b| {
            let bytes = advice::bytes(n, b, 1);
            json!({
                "pb": 2,
                "old_names": num(n),
                "r": 1,
                "b": num(b),
                "bytes": num(bytes)
            })
        })
        .collect()
}

pub fn build(protocol_sha256: &str, shuttle_sha256: &str, finite: Value) -> Value {
    let rows: Vec<Value> = SCALES.iter().map(|&(pb, n)| scale_row(pb, n)).collect();
    let one_page = one_page();
    assert_eq!(one_page.len(), 29);
    for row in &rows {
        let cases = row["cases"].as_array().unwrap();
        assert_eq!(cases.len(), R_VALUES.len() * B_VALUES.len());
        for item in cases {
            assert_eq!(item["capacities_nonbinding"].as_bool(), Some(true));
        }
    }
    json!({
        "marker": "QOREDB_CLEFT",
        "schema": "qoredb-goals/cleft/v1",
        "protocol_sha256": protocol_sha256,
        "shuttle_protocol_sha256": shuttle_sha256,
        "synthetic": true,
        "hardware_timing": false,
        "promotion": false,
        "qualification_evidence": false,
        "deployment_authorized": false,
        "model": {
            "key_bits": 128,
            "scope": 1,
            "w": "r*b+1",
            "route_breakpoints": "at most m-1 <= n-1 strict increases",
            "family": "product of equalized disjoint w-block capacities in dedicated subranges within 2^128 keys, reserving n mod w leftover keys",
            "route_coverage_upper": "product of equalized k_i with sum k_i <= n-1; caps checked nonbinding in rows",
            "budget_bytes": num(BUDGET_BYTES),
            "copies": COPIES.iter().map(|&v| num(v)).collect::<Vec<_>>(),
            "r_values": R_VALUES.iter().map(|&v| num(v)).collect::<Vec<_>>(),
            "capacities": B_VALUES.iter().map(|&v| num(v)).collect::<Vec<_>>(),
            "rounding": "directed folio_pilot/logs.rs intervals: family ln lower, route coverage ln upper, lower bound bits divided outward; capacities/address_blocks are exact decimal strings",
            "separator_width_bytes": num(SEPARATOR_BYTES),
            "one_page_pb": 2
        },
        "finite": finite,
        "rows": rows,
        "one_page": one_page,
        "limitations": "Necessary static one-scope monotone routing advice bound only; no theorem for nonmonotone maps, no existence/implementation, no adaptive disk-read cost claim, no production format or hardware timing. Separator control is a separate explicit-capacity upper construction. Packed full 128-bit separators may be compressible; that is a different encoding. Scope split is an independent-state sensitivity, not a shared-advice theorem. Do not add this bound to a different Pitch history."
    })
}
