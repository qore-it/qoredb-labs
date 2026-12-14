use qoredb_goals::frontier_space::{self, Architecture, Design, Placement, Plan, Row, Terms};
use serde_json::{Value, json};
use std::{fs, process::Command};

const SPEC: &[u8] = include_bytes!("../../../docs/research/frontier-plan.json");

fn example() -> Plan {
    let mut p = Plan::parse(SPEC).unwrap();
    p.mix_small = vec![200];
    p.sizes_pb = vec![10];
    p
}

fn pick(p: &Plan, design: Design) -> Row {
    let mut got = None;
    frontier_space::study(&serde_json::to_vec(p).unwrap(), |r| {
        if r.scenario.small == 0
            && r.scenario.placement == Placement::Array8
            && r.scenario.helper_pct == 25
            && r.design == design
        {
            got = Some(serde_json::from_slice(&serde_json::to_vec(r).unwrap()).unwrap());
        }
        Ok(())
    })
    .unwrap();
    got.unwrap()
}

#[test]
fn one_protected_order_does_not_pay_for_a_second_body_stream() {
    let p = example();
    let run = Design {
        architecture: Architecture::Run,
        terms: Terms::Borrow,
        indexed: 8,
    };
    let single = pick(&p, run);
    let side = pick(
        &p,
        Design {
            architecture: Architecture::Side,
            ..run
        },
    );
    let dual = pick(
        &p,
        Design {
            architecture: Architecture::Twin,
            ..run
        },
    );
    let literal = pick(
        &p,
        Design {
            terms: Terms::Literal,
            ..run
        },
    );
    assert_eq!(single.card.flow.positions, 52967);
    assert_eq!(single.card.flow.versions, 211868);
    assert_eq!(single.card.flow.base, 115254528);
    assert_eq!(
        single.card.indexed,
        ((9214u128 * 12 + 1839 * 16) * 100000000).div_ceil(724992)
    );
    assert_eq!(side.card.stored, single.card.stored);
    assert_eq!(dual.card.stream - single.card.stream, p.payload_bps);
    assert_eq!(side.bill.pool - single.bill.pool, p.payload_bps);
    assert_eq!(side.design.clock(), Terms::None);
    assert_eq!(single.design.clock(), Terms::Borrow);
    assert!(literal.card.stored > single.card.stored);
    assert!(literal.card.ranked < single.card.ranked);
    assert_eq!(single.cold[4].search, single.card.scan * p.search_qps);
    assert_eq!(single.cold[0], single.cold[3]);
    assert_eq!(single.card.space, single.card.rotating_space);
}

#[test]
fn rotating_a_perfect_choice_is_not_free() {
    let p = example();
    let cost = pick(
        &p,
        Design {
            architecture: Architecture::Run,
            terms: Terms::Borrow,
            indexed: 1,
        },
    );
    assert_eq!(cost.cold.map(|f| f.covered), [7, 49, 1, 49, 0]);
    assert!(cost.card.space < cost.card.rotating_space);
    let [uniform, known, miss, rotate, ..] = cost.cold;
    assert!(known.pool < uniform.pool && uniform.pool < miss.pool);
    assert_eq!(
        rotate.pool - known.pool,
        cost.card.rotate_read + cost.card.rotate_write
    );
    assert!(known.fits() && !rotate.fits());
    assert_eq!(rotate.max_qps, None);
    assert_eq!(rotate.failed & 1, 1);
}

#[test]
fn the_rate_is_a_closed_integer_boundary_and_demand_is_not_collapsed() {
    let mut p = example();
    let d = Design {
        architecture: Architecture::Run,
        terms: Terms::Borrow,
        indexed: 8,
    };
    let outside = pick(&p, d);
    let q = outside.cold[0].max_qps.unwrap();
    p.search_qps = q;
    let exact = pick(&p, d);
    p.search_qps += 1;
    let next = pick(&p, d);
    assert!(exact.cold[0].fits() && !next.cold[0].fits());
    assert!(exact.cold[0].min_ppm <= 1_000_000 && next.cold[0].min_ppm > 1_000_000);
    p.resident_bytes = u128::from(u64::MAX) / 100;
    let warm = pick(&p, d);
    assert_eq!(warm.card.misses, 0);
    assert!(warm.cached[0].fits() && !warm.cold[0].fits());
}

#[test]
fn even_zero_cost_indexes_cannot_fix_the_three_copy_floor() {
    let mut samples = 0;
    let summary = frontier_space::study(SPEC, |row| {
        if row.scenario.placement == Placement::Three {
            assert!(row.raw_floor > row.limits.pool);
            assert!(row.cold.iter().all(|f| !f.fits() && f.max_qps.is_none()));
        }
        if row.scenario.small == 1800 {
            assert_eq!(row.card.flow.rejected, 45_000_000);
            assert_eq!(row.card.flow.positions, 180100);
        }
        for f in row.cold.iter().chain(&row.cached) {
            assert_eq!(f.fits(), f.max_qps.is_some_and(|q| q >= 100));
            assert_eq!(f.fits(), f.min_ppm <= 1_000_000);
        }
        samples += 1;
        Ok(())
    })
    .unwrap();
    assert_eq!(samples, 15 * 3 * 3 * 2 * 49);
    assert_eq!(summary.rows, samples);
    assert_eq!(summary.hardware.len(), 63);
    assert_eq!(summary.single_lane_ns, 120832);
    assert!(!summary.paired_eight.eligible);
}

#[test]
fn invalid_contracts_do_not_create_successes() {
    for (key, bad) in [
        ("width", json!(9)),
        ("qualification_evidence", json!(true)),
        ("workload", json!({})),
        ("sizes_pb", json!([2, 2])),
        ("mix_small", json!([100])),
        ("seal_ns", json!([])),
        ("repair_seconds", json!(0)),
        ("reserve_pct", json!(0)),
        ("unknown", json!(1)),
        ("point_bps", json!(u64::MAX)),
        ("previous_sha256", json!("not a pin")),
    ] {
        let mut p: Value = serde_json::from_slice(SPEC).unwrap();
        p[key] = bad;
        assert!(
            frontier_space::study(&serde_json::to_vec(&p).unwrap(), |_| Ok(())).is_err(),
            "{key}"
        );
    }
}

#[test]
fn cli_binds_the_plan_and_refuses_overwriting_a_ledger() {
    let temp = tempfile::tempdir().unwrap();
    let bytes = serde_json::to_vec(&example()).unwrap();
    fs::write(temp.path().join("plan"), &bytes).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .current_dir(temp.path())
            .args([
                "frontier-space",
                "--plan",
                "plan",
                "--out",
                "bills",
                "--json",
            ])
            .output()
            .unwrap()
    };
    let first = run();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    let report: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(
        report["plan_sha256"],
        qoredb_goals::canonical::sha256_hex(&bytes)
    );
    let ledger = fs::read_to_string(temp.path().join("bills")).unwrap();
    assert_eq!(ledger.lines().count(), 882);
    assert_eq!(run().status.code(), Some(1));
    assert_eq!(
        fs::read_to_string(temp.path().join("bills")).unwrap(),
        ledger
    );
}
