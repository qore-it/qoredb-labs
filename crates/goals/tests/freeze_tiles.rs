//! Actual clock grants, independently optimized and causal controls.
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::freeze::{COMMON, HOT, OVERRIDE, Route, minimum},
};
use serde_json::{Value, json};
use std::collections::VecDeque;

const PLAN: &[u8] = include_bytes!("../../../docs/research/freeze-protocol.md");
const N: usize = 65536;
const OFFERS: usize = 255;
const RATE: usize = 40;
const VARIABLE: usize = HOT - COMMON;

fn digits(mut code: usize, n: usize) -> Vec<u8> {
    (0..n)
        .map(|_| {
            let d = code % 4;
            code /= 4;
            d as u8
        })
        .collect()
}

// Every possible default and subset of keys independently switched
// exactly. Simulate all pinned times without using the optimizer's cost.
fn brute(first: &[u8], w: usize) -> Vec<usize> {
    let n = first.len();
    let mut best = vec![n + 1; n + 1];
    for code in 0..4usize.pow((n / w) as u32) {
        let clocks = digits(code, n / w);
        for mask in 0..1usize << n {
            let mut seeds = 0;
            let mut valid = true;
            for (i, &f) in first.iter().enumerate() {
                let g = if mask & (1 << i) != 0 {
                    f
                } else {
                    clocks[i / w]
                };
                let mut needs_base = false;
                for cut in 1..=3 {
                    let newer = f != 0 && f <= cut;
                    let at_c = g != 0 && g <= cut;
                    valid &= at_c || !newer;
                    needs_base |= at_c && !newer;
                }
                seeds += usize::from(needs_base);
            }
            if valid {
                for b in &mut best[mask.count_ones() as usize..] {
                    *b = (*b).min(seeds);
                }
            }
        }
    }
    best
}

fn verify_small() -> usize {
    let mut cases = 0;
    for code in 0..256 {
        let first = digits(code, 4);
        for width in [1, 2, 4] {
            for (cap, expected) in brute(&first, width).into_iter().enumerate() {
                let budget = 4 / width + OVERRIDE * cap;
                let result = minimum(&first, width, budget).unwrap();
                let wire = result.bytes();
                assert!(wire.len() <= budget);
                assert_eq!(Route::decode(4, width, &wire).unwrap(), result);
                let copies = result.seeds(&first).unwrap();
                assert_eq!(copies.len(), expected);
                for (i, &f) in first.iter().enumerate() {
                    for cut in 0..=3 {
                        let c = result.incoming(i as u16, cut).unwrap();
                        assert!(c == (f != 0 && f <= cut) || c && copies.contains(&(i as u16)));
                    }
                }
                cases += 1;
            }
        }
    }
    cases
}

fn targets(kind: &str, t: usize) -> [usize; RATE] {
    std::array::from_fn(|j| {
        let id = (t - 1) * RATE + j;
        match kind {
            "hot" => j,
            "clustered" => id,
            "dispersed" => usize::from((id as u16).reverse_bits()),
            _ => unreachable!(),
        }
    })
}

// FIFO repair: a tile keeps its old home until ALL early gaps are
// covered. In the meantime carry exceptions for just the changed keys.
fn online(kind: &str, width: usize) -> Value {
    let tiles = N / width;
    let mut first = vec![0u8; N];
    let mut pending = VecDeque::new();
    let mut state = vec![None; tiles];
    let mut changed = vec![0usize; tiles];
    let mut clocks = vec![0u8; tiles];
    let (mut installed, mut peak, mut exceptions) = (0, 0, 0);
    let mut admitted = 0;
    for turn in 1..=OFFERS {
        for i in targets(kind, turn) {
            if first[i] != 0 {
                continue;
            }
            first[i] = turn as u8;
            let tile = i / width;
            if clocks[tile] != 0 {
                continue;
            }
            if state[tile].is_none() {
                pending.push_back(tile);
                state[tile] = Some((turn, width));
            }
            let (started, due) = state[tile].as_mut().unwrap();
            if *started == turn {
                *due -= 1;
            }
            // Later writes do not erase a promise to serve earlier pins.
            changed[tile] += 1;
            exceptions += 1;
        }
        let mut available = RATE;
        while let Some(&tile) = pending.front() {
            let (started, due) = state[tile].as_mut().unwrap();
            let n = available.min(*due);
            available -= n;
            *due -= n;
            installed += n;
            if *due != 0 {
                break;
            }
            clocks[tile] = *started as u8;
            exceptions -= changed[tile];
            pending.pop_front();
        }
        let cost = tiles + OVERRIDE * exceptions;
        if cost > VARIABLE {
            break;
        }
        peak = peak.max(cost);
        admitted = turn;
    }
    // Rebuild the exact grant for the attempted prefix to check both
    // no hidden exception and no free seed, even at the refused turn.
    let mut wire = clocks.clone();
    for (i, &f) in first.iter().enumerate() {
        if f != 0 && clocks[i / width] == 0 {
            wire.extend_from_slice(&(i as u16).to_le_bytes());
            wire.push(f);
        }
    }
    assert_eq!(wire.len(), tiles + OVERRIDE * exceptions);
    let proposal = Route::decode(N, width, &wire).unwrap();
    let seeds = proposal.seeds(&first).unwrap().len();
    assert!(seeds <= installed);
    assert_eq!(wire.len() <= VARIABLE, admitted == OFFERS);
    let ideal_prefix = minimum(&first, width, VARIABLE)
        .unwrap()
        .seeds(&first)
        .unwrap()
        .len();
    let tried = (admitted + 1).min(OFFERS);
    let bound_exceeded = ideal_prefix > RATE * tried;
    if admitted == OFFERS {
        assert!(!bound_exceeded);
    }
    json!({
        "admitted":admitted,"offered":OFFERS,"dependent_not_admitted":OFFERS-admitted,
        "attempted_through":tried,"installed_including_last_attempt":installed,
        "activated_seed_values":seeds,"bytes_of_peak_admitted_grant":COMMON+peak,
        "bytes_of_last_attempt":COMMON+wire.len(),
        "minimum_copies_last_attempt":ideal_prefix,"optimal_prefix_exceeds_all_credit":bound_exceeded
    })
}

fn compare(kind: &str, width: usize) -> Value {
    let mut first = vec![0; N];
    for turn in 1..=OFFERS {
        for id in targets(kind, turn) {
            if first[id] == 0 {
                first[id] = turn as u8;
            }
        }
    }
    let early = Route::earliest(&first, width).unwrap();
    let best = minimum(&first, width, VARIABLE).unwrap();
    let needed = best.seeds(&first).unwrap().len();
    let all = early.seeds(&first).unwrap().len();
    assert!(needed <= all && best.bytes().len() <= VARIABLE);
    assert_eq!(best, Route::decode(N, width, &best.bytes()).unwrap());
    json!({"kind":kind,"width":width,"earliest_copies":all,"offline_copies":needed,
        "exceptions":best.exceptions(),"grant_bytes":COMMON+best.bytes().len(),
        "beyond_total_service":needed>OFFERS*RATE,"online":online(kind,width)})
}

#[test]
fn offline_and_admitted_are_different_questions() {
    let checked = verify_small();
    assert_eq!(checked, 256 * 3 * 5);
    let mut rows = vec![];
    for kind in ["hot", "clustered", "dispersed"] {
        for width in [32, 64, 256, 1024, N] {
            rows.push(compare(kind, width));
        }
    }
    assert!(rows.iter().any(|r| r["beyond_total_service"] == true));
    assert!(rows.iter().any(|r| r["online"]["admitted"] == OFFERS));
    println!(
        "\nQOREDB_FREEZE_TILES {}",
        json!({
            "schema":"qoredb-goals/freeze-tiles/v1","protocol_sha256":sha256_hex(PLAN),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"exhaustive":checked,"rows":rows
        })
    );
}

#[test]
fn a_changed_clock_is_not_authority() {
    assert!(Route::decode(2, 0, &[1]).is_err());
    assert!(Route::decode(2, 1, &[1]).is_err());
    assert!(Route::decode(2, 2, &[1, 0]).is_err());
    assert!(Route::decode(2, 2, &[1, 2, 0, 0]).is_err());
    assert!(Route::decode(2, 2, &[1, 1, 0, 0, 1, 0, 0]).is_err());
    assert!(Route::decode(2, 2, &[1, 1, 0, 0, 0, 0, 0]).is_err());
    assert!(Route::decode(2, 2, &[1, 1, 0, 1]).is_err());
    assert!(Route::decode(2, 2, &[2]).unwrap().seeds(&[1, 2]).is_err());
    assert!(minimum(&[1, 2], 1, 1).is_err());
    let early = Route::earliest(&[1, 3], 2).unwrap();
    assert_eq!(early.seeds(&[1, 3]).unwrap(), [1]);
    assert!(early.incoming(1, 2).unwrap());
    assert!(early.incoming(2, 1).is_err());
}
