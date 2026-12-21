use super::*;
use qoredb_goals::convergence::causal::portfolio::inventory;
use qoredb_goals::tournament::obligations::{FRESH, codes, explain};
use qoredb_goals::tournament::{Action, Task};
use std::collections::BTreeMap;

#[path = "obligations/oracle.rs"]
mod oracle;
use oracle::{Expected, oracle};

fn compare(
    task: &Task,
    code: [u8; 8],
    row: &inventory::Row,
    service: [u64; 7],
    lanes: u8,
    independent: bool,
    cache: &mut BTreeMap<(&'static str, usize), u64>,
) {
    let expected = oracle(task, code, row, service, lanes, independent, cache);
    let got = explain(*task, code, row, service, lanes, independent).unwrap();
    assert_eq!(
        got["elapsed_ns"].as_u64(),
        Some(expected.elapsed_ns),
        "elapsed task={} code={code:?} row={} lanes={lanes} independent={independent} service={service:?}",
        task.name,
        row.label
    );
    assert_eq!(
        got["cpu_ns"].as_u64(),
        Some(expected.cpu_ns),
        "cpu task={} code={code:?} row={} lanes={lanes} independent={independent} service={service:?}",
        task.name,
        row.label
    );
    assert_eq!(
        got["extra_wire"].as_u64(),
        Some(expected.extra_wire),
        "wire task={} code={code:?} row={}",
        task.name,
        row.label
    );
    assert_eq!(
        got["hot_bytes"].as_u64(),
        Some(expected.hot_bytes),
        "hot task={} code={code:?} row={}",
        task.name,
        row.label
    );
    assert_eq!(
        got["template_passes"].as_u64(),
        Some(expected.template_passes),
        "passes task={} code={code:?} row={}",
        task.name,
        row.label
    );
}

fn row_at(
    rows: &[inventory::Row],
    label: &str,
    g: u64,
    pending: bool,
    late: bool,
) -> inventory::Row {
    rows.iter()
        .find(|r| r.label == label && r.g == g && r.pending == pending && r.late == late)
        .unwrap_or_else(|| panic!("missing row {label} g={g} pending={pending} late={late}"))
        .clone()
}

fn diverse_rows(rows: &[inventory::Row]) -> Vec<inventory::Row> {
    vec![
        row_at(rows, "Open:0", 50, false, false),
        row_at(rows, "Reply:1", 50, true, false),
        row_at(rows, "steady:0:1000", 100, false, true),
    ]
}

fn services() -> [[u64; 7]; 2] {
    [
        [100, 500, 8, 300, 16_000, 1_000, 170],
        [200, 2_000, 32, 1_500, 646_641, 16_000, 260],
    ]
}

#[test]
fn all_codes_across_all_tasks_match_oracle() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let rows = diverse_rows(&rows);
    let codes = codes();
    assert_eq!(codes.len(), 442);
    let unique: std::collections::BTreeSet<_> = codes.iter().copied().collect();
    assert_eq!(unique.len(), codes.len());
    let services = services();
    let mut cache = BTreeMap::new();
    for (t, task) in FRESH.into_iter().enumerate() {
        for (i, &code) in codes.iter().enumerate() {
            let row = &rows[(t + i) % rows.len()];
            let service = services[(t + i) % services.len()];
            let lanes = if (t + i) % 2 == 0 { 1 } else { 2 };
            let independent = (t + i) % 3 == 0;
            compare(&task, code, row, service, lanes, independent, &mut cache);
        }
    }
}

#[test]
fn all_codes_cross_diverse_rows_services_and_modes() {
    let input = inputs();
    let rows = diverse_rows(&inventory::rows(&input.layout, &input.priced).unwrap());
    let services = services();
    let mut cache = BTreeMap::new();
    for (t, task) in FRESH.into_iter().enumerate() {
        for &code in &codes() {
            let row = &rows[(t + code[0] as usize + code[1] as usize) % rows.len()];
            let service = services[(t + code[4] as usize + code[6] as usize) % services.len()];
            for lanes in [1u8, 2] {
                for independent in [false, true] {
                    compare(&task, code, row, service, lanes, independent, &mut cache);
                }
            }
        }
    }
}

#[test]
fn adjacent_service_calibration_matches_direct_deltas() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let row = row_at(&rows, "steady:0:1000", 50, false, false);
    let task = FRESH[0];
    let base = [100u64, 500, 8, 300, 16_000, 1_000, 170];
    let code = [0, 0, 0, 1, 0, 0, 0, 0];
    let mut cache = BTreeMap::new();
    let e0 = oracle(&task, code, &row, base, 1, false, &mut cache);
    let g0 = explain(task, code, &row, base, 1, false).unwrap();
    assert_eq!(g0["elapsed_ns"].as_u64(), Some(e0.elapsed_ns));
    assert_eq!(g0["cpu_ns"].as_u64(), Some(e0.cpu_ns));
    let count = u128::from(row.count);
    let seals = count.div_ceil(3);
    let cases = [
        (0usize, u128::from(row.checks), 4 * u128::from(row.checks)),
        (1usize, 3, 12),
        (4usize, 1, 0),
        (5usize, count + seals, 2 * (count + seals)),
    ];
    for (index, elapsed_per_decision, cpu_per_decision) in cases {
        let mut next = base;
        next[index] += 1;
        let e1 = oracle(&task, code, &row, next, 1, false, &mut cache);
        let g1 = explain(task, code, &row, next, 1, false).unwrap();
        assert_eq!(g1["elapsed_ns"].as_u64(), Some(e1.elapsed_ns));
        assert_eq!(g1["cpu_ns"].as_u64(), Some(e1.cpu_ns));
        let expected_elapsed = if index == 5 {
            elapsed_per_decision
        } else {
            count * elapsed_per_decision
        };
        let expected_cpu = if index == 5 {
            cpu_per_decision
        } else {
            count * cpu_per_decision
        };
        assert_eq!(
            u128::from(e1.elapsed_ns - e0.elapsed_ns),
            expected_elapsed,
            "elapsed index={index}"
        );
        assert_eq!(
            u128::from(e1.cpu_ns - e0.cpu_ns),
            expected_cpu,
            "cpu index={index}"
        );
    }
    let mut predicate = base;
    predicate[6] += 1;
    let ep = oracle(&task, code, &row, predicate, 1, false, &mut cache);
    let gp = explain(task, code, &row, predicate, 1, false).unwrap();
    assert_eq!(gp["elapsed_ns"].as_u64(), Some(ep.elapsed_ns));
    assert_eq!(gp["cpu_ns"].as_u64(), Some(ep.cpu_ns));
    let mut selectors = 0u128;
    for side in 0..2 {
        let mut bits = 0u128;
        let mut latest = 0u8;
        let mut effective = 0u8;
        for a in task.actions {
            latest |= a.latest;
            effective |= a.effective;
            if a.insert {
                latest |= a.write.map_or(0, |k| 1u8 << k);
            }
        }
        for key in oracle::side_keys(code[1] as usize, side) {
            bits += u128::from(((latest >> key) & 1) + ((effective >> key) & 1));
        }
        selectors += 2 * bits;
    }
    let delta = count * 2 * (8 + selectors);
    assert_eq!(u128::from(ep.elapsed_ns - e0.elapsed_ns), delta);
    assert_eq!(u128::from(ep.cpu_ns - e0.cpu_ns), delta);
}

#[test]
fn dedup_and_shared_work_cost_tests() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let row = row_at(&rows, "steady:0:1000", 50, false, false);
    let service = [100u64, 500, 8, 300, 16_000, 1_000, 170];
    let code = [0, 0, 0, 1, 0, 0, 0, 0];
    let mut cache = BTreeMap::new();

    let repeated = Task {
        name: "repeated",
        actions: [
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
        ],
    };
    let single = Task {
        name: "single",
        actions: [
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
        ],
    };
    let er = oracle(&repeated, code, &row, service, 1, false, &mut cache);
    let es = oracle(&single, code, &row, service, 1, false, &mut cache);
    assert_eq!(er, es);
    let gr = explain(repeated, code, &row, service, 1, false).unwrap();
    let gs = explain(single, code, &row, service, 1, false).unwrap();
    for field in [
        "elapsed_ns",
        "cpu_ns",
        "extra_wire",
        "hot_bytes",
        "template_passes",
    ] {
        assert_eq!(gr[field], gs[field], "dedup {field}");
    }

    let insert = Task {
        name: "insert",
        actions: [
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: Some(3),
                insert: true,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
        ],
    };
    let plain = Task {
        name: "plain",
        actions: [
            Action {
                latest: 3,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: Some(3),
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
        ],
    };
    let ei = oracle(&insert, code, &row, service, 1, false, &mut cache);
    let ep = oracle(&plain, code, &row, service, 1, false, &mut cache);
    compare(&insert, code, &row, service, 1, false, &mut cache);
    compare(&plain, code, &row, service, 1, false, &mut cache);
    assert_eq!(
        u128::from(ei.cpu_ns - ep.cpu_ns),
        u128::from(row.count) * 4 * u128::from(service[6])
    );
    assert!(ei.elapsed_ns > ep.elapsed_ns);

    let both = Task {
        name: "both",
        actions: [
            Action {
                latest: 1,
                effective: 1,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
            Action {
                latest: 0,
                effective: 0,
                write: None,
                insert: false,
            },
        ],
    };
    let eb = oracle(&both, code, &row, service, 1, false, &mut cache);
    assert!(eb.cpu_ns >= ep.cpu_ns);
    compare(&both, code, &row, service, 1, false, &mut cache);

    let one_replay = [0, 0, 0, 1, 2, 0, 3, 0];
    let one_shadow = [0, 0, 0, 1, 2, 0, 4, 0];
    let both_replay = [0, 0, 0, 1, 2, 2, 3, 3];
    let replay = oracle(&single, one_replay, &row, service, 1, false, &mut cache);
    let shadow = oracle(&single, one_shadow, &row, service, 1, false, &mut cache);
    let both_r = oracle(&single, both_replay, &row, service, 1, false, &mut cache);
    assert_eq!(shadow.extra_wire, replay.extra_wire + 256);
    assert_eq!(shadow.hot_bytes, replay.hot_bytes + 256);
    assert_eq!(both_r.extra_wire, replay.extra_wire + 256);
    assert!(both_r.elapsed_ns > replay.elapsed_ns);
    compare(&single, one_replay, &row, service, 1, false, &mut cache);
    compare(&single, one_shadow, &row, service, 1, false, &mut cache);
    compare(&single, both_replay, &row, service, 1, false, &mut cache);

    let pull_one = [0, 0, 0, 1, 1, 0, 3, 0];
    let pull_both = [0, 0, 0, 1, 1, 1, 3, 3];
    let p1 = oracle(&single, pull_one, &row, service, 1, false, &mut cache);
    let p2 = oracle(&single, pull_both, &row, service, 1, false, &mut cache);
    assert_eq!(p2.extra_wire, p1.extra_wire + 256);
    assert!(p2.cpu_ns > p1.cpu_ns);
    compare(&single, pull_one, &row, service, 1, false, &mut cache);
    compare(&single, pull_both, &row, service, 1, false, &mut cache);
}

#[test]
fn fields_effects_and_concurrency_modes_match_oracle() {
    let input = inputs();
    let rows = inventory::rows(&input.layout, &input.priced).unwrap();
    let row = row_at(&rows, "Reply:1", 50, true, false);
    let service = [200u64, 2_000, 32, 1_500, 16_000, 16_000, 100_000];
    let task = FRESH[2];
    let mut cache = BTreeMap::new();
    for code in [
        [0, 1, 0, 1, 2, 2, 3, 3],
        [0, 1, 1, 1, 2, 2, 3, 3],
        [0, 0, 0, 1, 0, 0, 0, 0],
        [0, 0, 1, 1, 0, 0, 0, 0],
        [1, 0, 0, 1, 0, 0, 0, 0],
        [2, 0, 0, 0, 1, 1, 3, 3],
        [2, 0, 1, 0, 1, 1, 3, 3],
    ] {
        for lanes in [1u8, 2] {
            for independent in [false, true] {
                compare(&task, code, &row, service, lanes, independent, &mut cache);
            }
        }
    }
    let inputs = [1, 0, 0, 1, 0, 0, 0, 0];
    let block = oracle(&task, inputs, &row, service, 1, false, &mut cache);
    let par1 = oracle(&task, inputs, &row, service, 1, true, &mut cache);
    let par2 = oracle(&task, inputs, &row, service, 2, true, &mut cache);
    assert_eq!(block.cpu_ns, par1.cpu_ns);
    assert_eq!(par1.cpu_ns, par2.cpu_ns);
    assert!(block.elapsed_ns > par1.elapsed_ns);
    assert!(par1.elapsed_ns > par2.elapsed_ns);
    for (lanes, independent) in [(1, false), (1, true), (2, false), (2, true)] {
        compare(&task, inputs, &row, service, lanes, independent, &mut cache);
    }
    let effects = [2, 0, 0, 0, 1, 1, 3, 3];
    let effects_fields = [2, 0, 1, 0, 1, 1, 3, 3];
    for code in [effects, effects_fields] {
        for lanes in [1u8, 2] {
            compare(&task, code, &row, service, lanes, true, &mut cache);
        }
    }
    let expected: Expected = oracle(&task, effects, &row, service, 1, false, &mut cache);
    let got = explain(task, effects, &row, service, 1, false).unwrap();
    assert_eq!(got["cpu_ns"].as_u64(), Some(expected.cpu_ns));
    assert_eq!(got["elapsed_ns"].as_u64(), Some(expected.elapsed_ns));
}
