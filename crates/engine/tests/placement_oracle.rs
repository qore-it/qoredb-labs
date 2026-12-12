//! Frozen placement oracle B2 from `docs/research/discovery-protocol.md`.

use serde_json::json;

const UNITS: [char; 4] = ['A', 'B', 'C', 'D'];
const PINNED: char = 'A';
const INITIAL: char = 'B';
const MOVABLE_UNITS: [char; 3] = ['B', 'C', 'D'];
const MAX_MOVES: u32 = 2;
const PRICES: [u64; 2] = [1, 4];

fn parse_trace(text: &str) -> Vec<char> {
    text.chars()
        .filter(|unit| !unit.is_whitespace())
        .inspect(|unit| assert!(UNITS.contains(unit), "unknown unit {unit}"))
        .collect()
}

fn unit_index(unit: char) -> usize {
    UNITS.iter().position(|&known| known == unit).unwrap()
}

fn access_cost(request: char, occupant: char) -> u64 {
    u64::from(request != PINNED && request != occupant)
}

/// Exact optimum by dynamic programming over (resident unit, moves used).
fn oracle_cost(trace: &[char], price: u64) -> u64 {
    const INF: u64 = u64::MAX / 4;
    let mut dp = [[INF; MAX_MOVES as usize + 1]; 4];
    dp[unit_index(INITIAL)][0] = 0;
    for &request in trace {
        let mut next = [[INF; MAX_MOVES as usize + 1]; 4];
        for occupant in MOVABLE_UNITS {
            let slot = unit_index(occupant);
            for moves in 0..=MAX_MOVES as usize {
                let base = dp[slot][moves];
                if base == INF {
                    continue;
                }
                let stay = base + access_cost(request, occupant);
                next[slot][moves] = next[slot][moves].min(stay);
                if moves == MAX_MOVES as usize {
                    continue;
                }
                for target in MOVABLE_UNITS {
                    if target == occupant {
                        continue;
                    }
                    let moved = base + price + access_cost(request, target);
                    let target_slot = unit_index(target);
                    next[target_slot][moves + 1] = next[target_slot][moves + 1].min(moved);
                }
            }
        }
        dp = next;
    }
    *dp.iter().flatten().min().expect("one schedule exists")
}

struct Enumeration {
    best: u64,
    schedules: u64,
}

/// Independent check: simulate every legal action sequence, keep the minimum.
fn exhaustive_min(trace: &[char], price: u64) -> Enumeration {
    fn walk(
        trace: &[char],
        price: u64,
        occupant: char,
        moves: u32,
        spent: u64,
        out: &mut Enumeration,
    ) {
        let Some((&request, rest)) = trace.split_first() else {
            out.best = out.best.min(spent);
            out.schedules += 1;
            return;
        };
        for target in MOVABLE_UNITS {
            let change = u32::from(target != occupant);
            if moves + change <= MAX_MOVES {
                let slow = u64::from(![PINNED, target].contains(&request));
                let cost = spent + price * u64::from(change) + slow;
                walk(rest, price, target, moves + change, cost, out);
            }
        }
    }

    let mut out = Enumeration {
        best: u64::MAX,
        schedules: 0,
    };
    walk(trace, price, INITIAL, 0, 0, &mut out);
    out
}

fn binomial(requests: usize, moves: usize) -> u64 {
    if moves > requests {
        return 0;
    }
    let mut result = 1;
    for step in 0..moves {
        result = result * (requests - step) as u64 / (step + 1) as u64;
    }
    result
}

/// Each move has exactly two legal targets, so the enumeration must contain
/// `sum_k C(n, k) * 2^k` schedules.
fn expected_schedules(requests: usize) -> u64 {
    (0..=MAX_MOVES as usize)
        .map(|moves| binomial(requests, moves) * 2u64.pow(moves as u32))
        .sum()
}

fn stay_cost(trace: &[char]) -> u64 {
    trace
        .iter()
        .filter(|&&request| request != PINNED && request != INITIAL)
        .count() as u64
}

fn reactive(trace: &[char], price: u64, streak: usize) -> u64 {
    let (mut occupant, mut moves, mut cost) = (INITIAL, 0, 0);
    for (at, &request) in trace.iter().enumerate() {
        if moves < MAX_MOVES && at >= streak {
            let unit = trace[at - 1];
            if unit != PINNED
                && unit != occupant
                && trace[at - streak..at].iter().all(|&u| u == unit)
            {
                occupant = unit;
                moves += 1;
                cost += price;
            }
        }
        cost += access_cost(request, occupant);
    }
    cost
}

fn best_fixed_slot(trace: &[char], price: u64) -> (char, u64) {
    MOVABLE_UNITS
        .iter()
        .map(|&unit| {
            let initial_move = if unit == INITIAL { 0 } else { price };
            let slow = trace
                .iter()
                .filter(|&&request| request != PINNED && request != unit)
                .count() as u64;
            (unit, initial_move + slow)
        })
        .min_by_key(|&(_, cost)| cost)
        .expect("movable units are non-empty")
}

#[derive(Debug)]
struct PriceReport {
    price: u64,
    oracle: u64,
    schedules: u64,
    stay: u64,
    reactive_last: u64,
    reactive_two: u64,
    fixed_unit: char,
    fixed_cost: u64,
    best_baseline: u64,
    headroom: u64,
    advances: bool,
}

fn price_report(trace: &[char], price: u64) -> PriceReport {
    let oracle = oracle_cost(trace, price);
    let enumerated = exhaustive_min(trace, price);
    assert_eq!(
        oracle, enumerated.best,
        "enumeration must confirm the DP for {trace:?} at price {price}"
    );
    assert_eq!(enumerated.schedules, expected_schedules(trace.len()));
    let stay = stay_cost(trace);
    let reactive_last = reactive(trace, price, 1);
    let reactive_two = reactive(trace, price, 2);
    let (fixed_unit, fixed_cost) = best_fixed_slot(trace, price);
    let best_baseline = stay.min(reactive_last).min(reactive_two).min(fixed_cost);
    assert!(
        oracle <= best_baseline,
        "baseline {best_baseline} beat optimum {oracle} for {trace:?} at {price}"
    );
    let headroom = best_baseline - oracle;
    PriceReport {
        price,
        oracle,
        schedules: enumerated.schedules,
        stay,
        reactive_last,
        reactive_two,
        fixed_unit,
        fixed_cost,
        best_baseline,
        headroom,
        advances: headroom > 0,
    }
}

fn emit(case: &str, trace: &[char], reports: &[PriceReport; 2]) {
    let prices = reports
        .iter()
        .map(|report| {
            json!({
                "move_price": report.price, "oracle_offline": report.oracle,
                "enumerated_schedules": report.schedules, "dp_equals_enumeration": true,
                "stay": report.stay, "reactive_last_access": report.reactive_last,
                "reactive_two_consecutive": report.reactive_two,
                "best_fixed": {"slot": report.fixed_unit.to_string(), "cost": report.fixed_cost},
                "best_baseline": report.best_baseline, "oracle_headroom": report.headroom,
                "advances": report.advances,
            })
        })
        .collect::<Vec<_>>();
    println!(
        "discovery-placement {}",
        json!({
            "case": case, "trace": trace.iter().collect::<String>(),
            "requests": trace.len(),
            "credit": {
                "decision_point": "one action before each request",
                "pinned_unit": PINNED.to_string(),
                "initial_fast_slots": [PINNED.to_string(), INITIAL.to_string()],
                "movable_units": MOVABLE_UNITS.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
                "max_moves": MAX_MOVES, "slow_access_cost": 1,
                "initial_move_charged": true, "free_warmup": false,
                "reactive_lookahead": false, "fixed_and_oracle_use_hindsight": true, "training": false,
            },
            "prices": prices, "advances": reports.iter().all(|r| r.advances),
        })
    );
}

/// Per price: oracle, stay, reactive last, reactive two, fixed slot, fixed
/// cost, headroom.
type Row = (u64, u64, u64, u64, char, u64, u64);

const SHAPES: &[(&str, &str, Row, Row)] = &[
    (
        "stable",
        "ABABABABABAB",
        (0, 0, 0, 0, 'B', 0, 0),
        (0, 0, 0, 0, 'B', 0, 0),
    ),
    (
        "phase",
        "BBBCCCCCDDDD",
        (2, 9, 4, 6, 'C', 8, 2),
        (8, 9, 10, 12, 'B', 9, 1),
    ),
    (
        "churn",
        "BCDB CDB CDBCD",
        (8, 8, 10, 8, 'B', 8, 0),
        (8, 8, 16, 8, 'B', 8, 0),
    ),
    (
        "bursts",
        "ABBACCCABBDD",
        (4, 5, 6, 8, 'B', 5, 1),
        (5, 5, 12, 14, 'B', 5, 0),
    ),
];

#[test]
fn frozen_shapes_match_expected_optimum_and_baselines() {
    for &(name, text, row1, row4) in SHAPES {
        let trace = parse_trace(text);
        assert_eq!(trace.len(), 12, "frozen shape {name} has 12 requests");
        let reports = [
            price_report(&trace, PRICES[0]),
            price_report(&trace, PRICES[1]),
        ];
        emit(name, &trace, &reports);
        for (report, row) in reports.iter().zip([row1, row4]) {
            let (oracle, stay, last, two, slot, fixed, headroom) = row;
            assert_eq!((report.oracle, report.stay), (oracle, stay), "{name}");
            assert_eq!(
                (report.reactive_last, report.reactive_two),
                (last, two),
                "{name}"
            );
            assert_eq!(
                (report.fixed_unit, report.fixed_cost),
                (slot, fixed),
                "{name}"
            );
            assert_eq!(
                (report.headroom, report.advances),
                (headroom, headroom > 0),
                "{name}"
            );
        }
        assert_eq!(
            reports.iter().all(|report| report.advances),
            row1.6 > 0 && row4.6 > 0
        );
    }
}

#[test]
fn churn_is_an_oracle_tie_at_both_prices() {
    let trace = parse_trace("BCDB CDB CDBCD");
    let reports = [price_report(&trace, 1), price_report(&trace, 4)];
    for report in &reports {
        assert_eq!(report.oracle, report.stay);
        assert_eq!(report.oracle, report.reactive_two);
        assert_eq!(report.oracle, report.fixed_cost);
        assert!(
            report.reactive_last > report.oracle,
            "reactive last pays stale commits"
        );
        assert_eq!((report.headroom, report.advances), (0, false));
    }
    assert_eq!(
        (reports[0].reactive_last, reports[1].reactive_last),
        (10, 16)
    );
    assert_eq!(reports[0].schedules, 289);
}

#[test]
fn phase_change_keeps_positive_headroom_at_both_prices() {
    let trace = parse_trace("BBBCCCCCDDDD");
    let reports = [price_report(&trace, 1), price_report(&trace, 4)];
    for report in &reports {
        assert!(report.headroom > 0 && report.advances);
        assert!(report.best_baseline > report.oracle);
    }
}

fn edge(text: &str) -> [PriceReport; 2] {
    let trace = parse_trace(text);
    PRICES.map(|price| price_report(&trace, price))
}

#[test]
fn edge_traces_charge_the_initial_move_and_stay_causal() {
    let empty = edge("");
    assert_eq!((empty[0].oracle, empty[0].schedules), (0, 1));
    let pinned = edge("AAA");
    assert_eq!((pinned[0].oracle, pinned[1].oracle), (0, 0));
    let resident = edge("BBBB");
    assert_eq!((resident[0].oracle, resident[0].reactive_two), (0, 0));
    let single = edge("C");
    assert_eq!(
        (single[0].oracle, single[1].oracle),
        (1, 1),
        "no free warmup"
    );
    assert_eq!(single[0].headroom, 0);
    let constant = edge("CCCC");
    assert_eq!((constant[0].oracle, constant[0].fixed_cost), (1, 1));
    assert_eq!(
        (constant[0].reactive_two, constant[1].reactive_two),
        (3, 6),
        "the trigger waits for two observed accesses"
    );
    assert!(constant[0].reactive_last > constant[0].oracle);
    assert_eq!(
        constant[0].headroom, 0,
        "fixed hindsight matches the oracle"
    );
    let streak = edge("CCCCCCCC");
    assert_eq!((streak[0].oracle, streak[1].oracle), (1, 4));
    assert_eq!((streak[1].stay, streak[1].headroom), (8, 0));
}

#[test]
fn exhaustive_small_traces_confirm_dp_and_schedule_count() {
    let (mut traces, mut comparisons) = (0u64, 0u64);
    for length in 0..=6 {
        for code in 0..4usize.pow(length as u32) {
            let mut trace = Vec::with_capacity(length);
            let mut remaining = code;
            for _ in 0..length {
                trace.push(UNITS[remaining % UNITS.len()]);
                remaining /= UNITS.len();
            }
            for price in PRICES {
                let oracle = oracle_cost(&trace, price);
                let enumerated = exhaustive_min(&trace, price);
                assert_eq!(oracle, enumerated.best, "{trace:?} at price {price}");
                assert_eq!(
                    enumerated.schedules,
                    expected_schedules(length),
                    "{trace:?}"
                );
                let baselines = [
                    stay_cost(&trace),
                    reactive(&trace, price, 1),
                    reactive(&trace, price, 2),
                    best_fixed_slot(&trace, price).1,
                ];
                for baseline in baselines {
                    assert!(
                        oracle <= baseline,
                        "{trace:?} at {price}: {baseline} < {oracle}"
                    );
                }
                comparisons += 1;
            }
            traces += 1;
        }
    }
    assert_eq!(traces, 5461, "all traces over A-D up to length six");
    println!(
        "discovery-placement {}",
        json!({
            "case": "exhaustive-small-traces",
            "alphabet": UNITS.iter().map(|u| u.to_string()).collect::<Vec<_>>(),
            "max_requests": 6, "traces": traces, "price_comparisons": comparisons,
            "max_moves": MAX_MOVES, "dp_equals_enumeration": true,
            "schedule_count_matches_binomial_bound": true,
            "optimum_not_beaten_by_baselines": true,
        })
    );
}
