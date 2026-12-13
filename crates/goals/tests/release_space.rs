use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::release_space::search;
use serde_json::{Value, json};
use std::process::Command;

fn plan() -> Value {
    json!({
        "schema":"qoredb-goals/release-space/v1",
        "task":{"task":"toy","failure_family":"width"},
        "recovery_positions":1,
        "payload_bytes_per_second":100000000,
        "useful_bytes_per_position":1000,
        "reserve_percent":20,
        "cycle_us":8,
        "layouts":[{"name":"quad","marks":4,"quorum":3,"losses":[1,2,4,8]}]
    })
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

#[test]
fn exhaustive_tables_have_a_simultaneous_pointwise_maximum() {
    // Independent enumeration of all assignments on the five eligible subsets.
    for losses in [
        vec![1usize, 2, 4, 8],
        vec![3, 4, 8],
        vec![3, 5, 9],
        vec![3, 12],
    ] {
        let mut input = plan();
        input["layouts"][0]["losses"] = json!(losses);
        let result = search(&bytes(&input)).unwrap();
        let exact = &result.layouts[0];
        let mut maxima = [0; 16];
        let mut matches = 0;
        for mut code in 0..4u32.pow(5) {
            let mut candidate = [0; 16];
            for i in [7, 11, 13, 14, 15] {
                candidate[i] = code % 4;
                code /= 4;
            }
            let legal = (0..16).all(|a| {
                (0..16).all(|b| {
                    let ordered = a & b != a || candidate[a] <= candidate[b];
                    let ambiguous = losses.iter().any(|l| (a ^ b) & !l == 0);
                    ordered && (!ambiguous || candidate[a].abs_diff(candidate[b]) <= 1)
                })
            });
            if legal {
                for (best, n) in maxima.iter_mut().zip(candidate) {
                    *best = (*best).max(n);
                }
                matches += u32::from(exact.release == candidate);
            }
        }
        assert_eq!(exact.release, maxima);
        assert_eq!(matches, 1);
        assert!(exact.count_only.iter().zip(maxima).all(|(a, b)| *a <= b));
    }
}

#[test]
fn survivors_are_not_expected_to_know_the_hidden_votes() {
    let mut p = plan();
    p["layouts"][0]["losses"] = json!([3, 4, 8]);
    let r = search(&bytes(&p)).unwrap();
    let a = &r.layouts[0];
    assert_eq!(a.bounds(12, 3), Some((0, 1)));
    assert_eq!(a.bounds(12, 1), Some((0, 1)));
    assert_eq!(a.bounds(12, 0), Some((0, 0)));
    assert_eq!(a.bounds(0, 5), None);
    assert_eq!(a.bounds(8, 8), None);
    assert_eq!(a.bounds(16, 0), None);
    assert_eq!(a.guaranteed, 0);
    assert!(!a.meets);
}

#[test]
fn bound_rounds_against_the_planner_and_binds_raw_bytes() {
    let mut p = plan();
    for (cycle, width, meets) in [(8, 1, true), (9, 2, false), (16, 2, false), (17, 3, false)] {
        p["cycle_us"] = json!(cycle);
        let mut data = bytes(&p);
        let r = search(&data).unwrap();
        assert_eq!(r.required_positions, width);
        assert_eq!(r.layouts[0].meets, meets);
        assert!(!r.qualification_evidence);
        assert_eq!(r.plan_sha256, sha256_hex(&data));
        data.push(b'\n');
        assert_ne!(search(&data).unwrap().plan_sha256, r.plan_sha256);
    }
}

#[test]
fn rejects_unpriced_witnesses_and_malformed_plans() {
    for losses in [
        json!([]),
        json!([0]),
        json!([16]),
        json!([1, 2, 4]),
        json!([1, 2, 4, 8, 1]),
        json!([3, 1, 4, 8]),
        json!([7, 8]),
    ] {
        let mut v = plan();
        v["layouts"][0]["losses"] = losses;
        assert!(search(&bytes(&v)).is_err());
    }
    for (k, v) in [
        ("marks", 0),
        ("marks", 13),
        ("marks", 64),
        ("quorum", 2),
        ("quorum", 5),
    ] {
        let mut p = plan();
        p["layouts"][0][k] = json!(v);
        assert!(search(&bytes(&p)).is_err());
    }
    for (key, value) in [
        ("task", json!(null)),
        ("schema", json!("foreign")),
        ("reserve_percent", json!(100)),
        ("cycle_us", json!(0)),
        ("recovery_positions", json!(0)),
        ("payload_bytes_per_second", json!(0)),
        ("useful_bytes_per_position", json!(0)),
        ("qualification_evidence", json!(true)),
        ("layouts", json!([])),
        (
            "layouts",
            json!([plan()["layouts"][0], plan()["layouts"][0]]),
        ),
    ] {
        let mut p = plan();
        p[key] = value;
        assert!(search(&bytes(&p)).is_err());
    }
    let mut p = plan();
    p["cycle_us"] = json!(u32::MAX);
    p["payload_bytes_per_second"] = json!(u64::MAX);
    p["useful_bytes_per_position"] = json!(1);
    assert!(search(&bytes(&p)).is_err());
}

#[test]
fn two_by_two_trade_rules_out_all_fixed_weight_thresholds() {
    let report = search(include_bytes!("../../../docs/research/origin-plan.json")).unwrap();
    let row = report
        .layouts
        .iter()
        .find(|l| l.name == "eleven-lines")
        .unwrap();
    assert_eq!((row.guaranteed, row.count_guaranteed), (16, 8));
    let trade = row.trade.as_ref().unwrap();
    for h in trade.high {
        assert!(row.losses.contains(&(2047 ^ h)));
        assert!(row.release[h] >= row.guaranteed);
    }
    for l in trade.low {
        assert!(row.release[l] < row.guaranteed);
    }
    for i in 0..row.marks {
        let count = |sets: [usize; 2]| sets.iter().filter(|&&s| s & (1 << i) != 0).count();
        assert_eq!(count(trade.high), count(trade.low));
    }
}

#[test]
fn isolated_cli_separates_invalid_impossible_and_possible() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("plan");
    for (cycle, status) in [(8, 0), (9, 3), (0, 1)] {
        let mut p = plan();
        p["cycle_us"] = json!(cycle);
        std::fs::write(&path, bytes(&p)).unwrap();
        let invoke = || {
            let mut c = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"));
            c.current_dir(temp.path())
                .args(["release-space", "--plan", "plan"]);
            c
        };
        let output = invoke().arg("--json").output().unwrap();
        assert_eq!(output.status.code(), Some(status));
        if status != 1 {
            let r: Value = serde_json::from_slice(&output.stdout).unwrap();
            assert_eq!(r["qualification_evidence"], false);
            assert_eq!(r["layouts"][0]["meets"], status == 0);
            let plain = invoke().output().unwrap();
            assert_eq!(plain.status, output.status);
            assert!(
                String::from_utf8(plain.stdout)
                    .unwrap()
                    .contains("not qualification")
            );
        }
        let denied = invoke().args(["--archive", "unexpected"]).output().unwrap();
        assert_eq!(denied.status.code(), Some(1));
        assert!(
            String::from_utf8(denied.stderr)
                .unwrap()
                .contains("unexpected flag --archive")
        );
        assert_eq!(std::fs::read_dir(temp.path()).unwrap().count(), 1);
    }
}
