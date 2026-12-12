use std::fs;
use std::process::Command;

use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::synthesis::{SearchReport, synthesize};
use serde_json::{Value, json};

fn target(loss: usize) -> Value {
    json!({
        "schema":"qoredb-goals/target/v1",
        "task":{"task":"test","failure_family":"missing"},
        "loss_budget":loss,
        "worlds":[
            {"id":"one","context":"common","required":10},
            {"id":"two","context":"common","required":20},
            {"id":"three","context":"common","required":30}
        ]
    })
}

fn bytes(v: &Value) -> Vec<u8> {
    serde_json::to_vec(v).unwrap()
}

fn inventory(t: &Value) -> Value {
    json!({
        "schema":"qoredb-goals/channels/v1",
        "target_sha256":sha256_hex(&bytes(t)),
        "channels":["journal","first","second"],
        "controls":[
            {"name":"direct","channels":["journal"]},
            {"name":"partial","channels":["first"]}
        ],
        "readings":[
            {"id":"one","values":[1,0,0]},
            {"id":"two","values":[3,0,1]},
            {"id":"three","values":[2,1,0]}
        ]
    })
}

fn solve(t: &Value, inv: &Value) -> SearchReport {
    synthesize(&bytes(t), &bytes(inv)).unwrap()
}

#[test]
fn finds_non_nominated_compositions_and_concrete_falsifiers() {
    let t = target(0);
    let inv = inventory(&t);
    let report = solve(&t, &inv);
    assert_eq!(report.subsets, 8);
    assert_eq!(report.separating_subsets, 5);
    assert_eq!(
        report.minimal_sets,
        [vec!["journal"], vec!["first", "second"]]
    );
    assert!(report.controls[0].counterexample.is_none());
    let bad = report.controls[1].counterexample.as_ref().unwrap();
    assert_eq!(bad.worlds, ["one", "two"]);
    assert_eq!(bad.required, [10, 20]);
    assert!(bad.lost.is_empty());
    assert!(!report.qualification_evidence);
    let t = target(1);
    let robust = solve(&t, &inventory(&t));
    assert_eq!(robust.minimal_sets, [vec!["journal", "first", "second"]]);
    assert_eq!(
        robust.controls[0].counterexample.as_ref().unwrap().lost,
        ["journal"]
    );
}

#[test]
fn missing_is_not_absence_and_public_inputs_are_not_secret_evidence() {
    let mut t = target(0);
    t["worlds"][2]["context"] = json!("different");
    let mut inv = inventory(&t);
    inv["readings"][0]["values"] = json!([null, 0, null]);
    let report = solve(&t, &inv);
    assert_eq!(report.pairs_requiring_separation, 1);
    assert_eq!(report.impossible.unwrap().worlds, ["one", "two"]);
    assert_eq!(report.separating_subsets, 0);
    inv["readings"][0]["values"][0] = json!(0);
    assert_eq!(solve(&t, &inv).minimal_sets, [vec!["journal"]]);

    t["worlds"][1]["required"] = json!(10);
    assert!(synthesize(&bytes(&t), &bytes(&inventory(&t))).is_err());
    t["worlds"][2]["context"] = json!("common");
    assert_eq!(solve(&t, &inventory(&t)).pairs_requiring_separation, 2);
}

#[test]
fn rejects_drift_misalignment_ambiguous_labels_and_candidate_verdicts() {
    let t = target(0);
    let good = inventory(&t);
    let bad = |inv: Value| assert!(synthesize(&bytes(&t), &bytes(&inv)).is_err());
    assert!(synthesize(&bytes(&target(1)), &bytes(&good)).is_err());
    let mut mismatched = good.clone();
    mismatched["readings"].as_array_mut().unwrap().swap(0, 1);
    bad(mismatched);
    for (key, replacement) in [
        ("promoted", json!(true)),
        ("controls", json!([])),
        ("controls", json!([{"name":"test","channels":["other"]}])),
        (
            "controls",
            json!([{"name":"test","channels":["first","first"]}]),
        ),
        ("channels", json!(["a", "a", "b"])),
        ("channels", json!(["", "a", "b"])),
        (
            "channels",
            json!((0..13).map(|i| i.to_string()).collect::<Vec<_>>()),
        ),
        ("readings", json!([])),
        ("schema", json!("typo")),
    ] {
        let mut inv = good.clone();
        inv[key] = replacement;
        bad(inv);
    }
    let mut inv = good.clone();
    inv["readings"][0]["values"] = json!([1, 2]);
    bad(inv);
    let mut duplicate = target(0);
    duplicate["worlds"][1]["id"] = json!("one");
    let mut inv = inventory(&duplicate);
    inv["readings"][1]["id"] = json!("one");
    assert!(synthesize(&bytes(&duplicate), &bytes(&inv)).is_err());
}

#[test]
fn agrees_with_explicit_loss_and_tuple_grouping_for_every_three_by_three_binary_table() {
    for table in 0..512u32 {
        let codes = [table & 7, (table >> 3) & 7, table >> 6];
        for loss in 0..=2 {
            let t = target(loss);
            let mut inv = inventory(&t);
            for (i, code) in codes.iter().enumerate() {
                inv["readings"][i]["values"] = json!([code & 1, (code >> 1) & 1, code >> 2]);
            }
            let valid: Vec<_> = (0..8u32)
                .filter(|&set| {
                    (0..8u32)
                        .filter(|lost| lost.count_ones() <= loss as u32)
                        .all(|lost| {
                            let observed = codes.map(|c| c & set & !lost);
                            observed[0] != observed[1]
                                && observed[0] != observed[2]
                                && observed[1] != observed[2]
                        })
                })
                .collect();
            let minimal: Vec<_> = valid
                .iter()
                .copied()
                .filter(|x| !valid.iter().any(|y| x != y && x & y == *y))
                .collect();
            let result = solve(&t, &inv);
            assert_eq!(result.separating_subsets, valid.len());
            let reported: Vec<_> = result
                .minimal_sets
                .iter()
                .map(|names| {
                    names
                        .iter()
                        .map(|s| match s.as_str() {
                            "journal" => 1,
                            "first" => 2,
                            "second" => 4,
                            _ => unreachable!(),
                        })
                        .sum::<u32>()
                })
                .collect();
            assert_eq!(reported, minimal, "table {table}, loss {loss}");
        }
    }
}

#[test]
fn cli_separates_no_solution_from_invalid_input_without_publishing() {
    let dir = tempfile::tempdir().unwrap();
    for loss in 0..=2 {
        let t = target(loss);
        fs::write(dir.path().join("target"), bytes(&t)).unwrap();
        let mut inv = inventory(&t);
        if loss == 1 {
            inv["promoted"] = json!(true);
        }
        fs::write(dir.path().join("inventory"), bytes(&inv)).unwrap();
        let run = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .current_dir(dir.path())
            .args([
                "synthesize",
                "--target",
                "target",
                "--channels",
                "inventory",
                "--json",
            ])
            .output()
            .unwrap();
        assert_eq!(run.status.code(), Some([0, 1, 3][loss]));
        if loss != 1 {
            let report: Value = serde_json::from_slice(&run.stdout).unwrap();
            assert_eq!(report["qualification_evidence"], false);
            assert_eq!(report["impossible"].is_null(), loss == 0);
            let plain = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
                .current_dir(dir.path())
                .args([
                    "synthesize",
                    "--target",
                    "target",
                    "--channels",
                    "inventory",
                ])
                .output()
                .unwrap();
            assert_eq!(plain.status, run.status);
            let text = String::from_utf8(plain.stdout).unwrap();
            assert!(text.contains("not qualification"));
            if loss == 0 {
                assert!(
                    text.contains("cannot distinguish one from two without any additional loss")
                );
                assert!(text.contains("minimal: first, second"));
            } else {
                assert!(text.contains("no solution:"));
                assert!(text.contains("after losing journal"));
            }
        }
    }
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
}
