use super::*;
use qoredb_goals::tournament::{CONTROLS, intervene};
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    tournament::Code,
};
use std::collections::BTreeSet;

#[test]
fn pause_the_current_state_service_after_freezing_the_shortlist() {
    let fixture: Value =
        serde_json::from_slice(include_bytes!("../fixtures/tournament-074.json")).unwrap();
    let programs: Vec<Code> = serde_json::from_value(fixture["programs"].clone()).unwrap();
    assert_eq!(programs.len(), 26);
    let mut book = shared().lock().unwrap();
    let parity = [[0, 0, 0, 1, 2, 2, 4, 4], [0, 0, 0, 1, 2, 2, 3, 3]];
    let rows = CONTROLS
        .into_iter()
        .chain(parity)
        .chain(programs)
        .map(|code| intervene(&mut book, code).unwrap())
        .collect::<Vec<_>>();
    let n = 6 * 81 * 24;
    for row in &rows {
        assert_eq!(row.independent + row.waits, n);
        assert_eq!(row.correlated_waits, n);
        assert_eq!(row.fully_covered, row.waits == 0);
    }
    let primary = rows[0].margin_ns;
    assert_eq!(rows[0].waits, n);
    let threshold = |other: i64| {
        let tie = primary - other;
        assert!(other >= 0 && tie >= 0);
        assert_eq!(primary - tie, other);
        assert!(primary - (tie + 1) < other);
        assert!(primary - (primary + 1) < 0);
        json!({"tie_ns":tie,"first_better_ns":tie+1,"last_affordable_backup_ns":other})
    };
    let best = rows[6..]
        .iter()
        .filter(|r| r.fully_covered)
        .max_by_key(|r| r.margin_ns)
        .unwrap();
    let control = rows[..6]
        .iter()
        .filter(|r| r.fully_covered)
        .max_by_key(|r| r.margin_ns)
        .unwrap();
    println!(
        "intervention {}",
        json!({"frozen":fixture["frozen_sha256"],"trials_per_code":n,
        "control":control.code,"control_boundary":threshold(control.margin_ns),
        "generated":best.code,"generated_boundary":threshold(best.margin_ns),
        "programs":rows,"qualification_evidence":false})
    );
}

#[derive(serde::Serialize)]
struct Frozen<'a> {
    method: &'a Value,
    seed: &'a Value,
    drafts: &'a Value,
    work: &'a Value,
    learning: &'a Value,
    training: &'a Value,
    frozen: &'a Value,
}

fn command(root: &std::path::Path, verb: &str) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"));
    cmd.args([
        verb,
        "--json",
        "--plan",
        "../../docs/research/tournament-plan.json",
        "--prices",
    ])
    .arg(root.join("prices"))
    .arg("--upstream")
    .arg(root.join("routes"));
    for (flag, file) in [
        ("owner", "owner-066"),
        ("layout", "layout-069"),
        ("lifecycle", "lifecycle-070"),
        ("native", "native-071"),
        ("causal", "causal-072"),
        ("address", "address-073"),
    ] {
        cmd.arg(format!("--{flag}"))
            .arg(format!("tests/fixtures/{file}.receipt.json"));
    }
    cmd
}

fn run(cmd: &mut Command) -> Value {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn frozen_programs_reproduce_the_exact_engine_shortlist() {
    let prior = inputs();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::write(root.join("prices"), &prior.priced).unwrap();
    fs::write(root.join("routes"), &prior.upstream).unwrap();
    let path = root.join("evidence.json");
    let receipt = run(command(root, "tournament").arg("--out").arg(&path));
    let fixture: Value =
        serde_json::from_slice(include_bytes!("../fixtures/tournament-074.json")).unwrap();
    let bytes = fs::read(&path).unwrap();
    assert_eq!(fixture["report_sha256"], sha256_hex(&bytes));
    let r: Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(receipt["verified"], false);
    assert_eq!(receipt["sha256"], fixture["report_sha256"]);
    let runs = r["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| Frozen {
            method: &run["method"],
            seed: &run["seed"],
            drafts: &run["drafts"],
            work: &run["work"],
            learning: &run["learning"],
            training: &run["training"],
            frozen: &run["frozen"],
        })
        .collect::<Vec<_>>();
    assert_eq!(
        digest_of(&runs).unwrap(),
        fixture["frozen_sha256"].as_str().unwrap()
    );
    assert_eq!(
        r["unverified_mandatory_checks"].as_array().unwrap().len(),
        49
    );
    assert_eq!(r["promotion"], false);
    assert_eq!(r["summary"]["implementation_admitted"], false);
    let mut expected = BTreeSet::new();
    for run in r["runs"].as_array().unwrap() {
        let mut seen = BTreeSet::new();
        for v in run["training"].as_array().unwrap() {
            assert!(seen.insert(serde_json::from_value::<Code>(v[0].clone()).unwrap()));
        }
        assert_eq!(seen.len(), 32);
        for c in serde_json::from_value::<Vec<Code>>(run["frozen"].clone()).unwrap() {
            assert!(seen.insert(c));
            expected.insert(c);
        }
        assert_eq!(seen.len(), 48);
        assert!(run["work"].as_u64().unwrap() <= 2_000_000);
    }
    let mut found = BTreeSet::new();
    for row in r["inventory"]["programs"].as_array().unwrap() {
        let p = &row["program"];
        let c: Code = serde_json::from_value(p["code"].clone()).unwrap();
        if !expected.remove(&c) {
            continue;
        }
        let quote = &r["inventory"]["quotes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|q| q["cost"] == p["cost"])
            .unwrap()["quote"];
        if ["development", "challenge"].iter().all(|phase| {
            let x = &p[*phase];
            x["trials"] == 40824
                && x["wrong"] == 0
                && x["unbound"] == 0
                && x["unavailable"] == 0
                && x["crashes"].as_array().is_some_and(|rows| {
                    rows.len() == 3
                        && rows.iter().all(|row| {
                            row["cuts"] == 180 && row["majorities"] == 108 && row["exposed"] == 36
                        })
                })
        }) && quote["fits"].as_u64().unwrap() > 0
        {
            found.insert(c);
        }
    }
    assert!(expected.is_empty());
    assert_eq!(json!(found), fixture["programs"]);
    let verify = command(root, "verify-tournament")
        .arg("--report")
        .arg(&path)
        .arg("--sha256")
        .arg("0".repeat(64))
        .output()
        .unwrap();
    assert_eq!(verify.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&verify.stderr).contains("digest changed"));
}
