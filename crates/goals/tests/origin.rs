use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::process::Command;

const PLAN: &[u8] = include_bytes!("../../../docs/research/origin-plan.json");
const DEPTH: &str = env!("CARGO_BIN_EXE_origin-depth");
const RECOVERY: &str = env!("CARGO_BIN_EXE_origin-recovery");
const HISTORIES: &str = env!("CARGO_BIN_EXE_origin-histories");

fn run(c: &mut Command) -> Value {
    let out = c.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["qualification_evidence"], false);
    v
}

#[test]
fn the_study_rejects_drift_and_executes_both_fault_models() {
    let dir = tempfile::tempdir().unwrap();
    let plan = dir.path().join("plan");
    let report = dir.path().join("report");
    std::fs::write(&plan, PLAN).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
        .args(["release-space", "--json", "--plan"])
        .arg(&plan)
        .output()
        .unwrap();
    assert!(output.status.success());
    let mut table: Value = serde_json::from_slice(&output.stdout).unwrap();
    std::fs::write(&report, output.stdout).unwrap();
    let histories = run(Command::new(HISTORIES).arg(&report));
    let recovery = run(Command::new(RECOVERY).arg(&plan));
    for data in [&histories, &recovery] {
        assert_eq!(data["plan_sha256"], table["plan_sha256"]);
    }
    assert_eq!(histories["receipts"][2]["verdict"], "Conflict");
    assert_eq!(
        histories["controls"]["erasure"]["events"],
        json!(["Erased"])
    );
    let first = &recovery["layouts"][0]["full"];
    assert_eq!(first["worst_with_proof"], 8);
    assert_eq!(first["worst_without_proof"], 16);
    table["layouts"][0]["release"][7] = json!(24);
    std::fs::write(&report, serde_json::to_vec_pretty(&table).unwrap()).unwrap();
    assert!(
        !Command::new(HISTORIES)
            .arg(&report)
            .output()
            .unwrap()
            .status
            .success()
    );
    std::fs::write(&plan, b"{}").unwrap();
    assert!(
        !Command::new(RECOVERY)
            .arg(&plan)
            .output()
            .unwrap()
            .status
            .success()
    );
}

// Generate edge sets, then deduplicate closures, rather than growing ideals.
fn orders(n: usize) -> BTreeSet<[usize; 6]> {
    (0..1usize << (n * (n - 1) / 2))
        .map(|mut code| {
            let mut parents = [0; 6];
            for v in 1..n {
                for u in 0..v {
                    if code & 1 != 0 {
                        parents[v] |= parents[u] | (1 << u);
                    }
                    code >>= 1;
                }
            }
            parents
        })
        .collect()
}

#[test]
fn causal_graph_counts_match_independent_backward_paths() {
    let report = run(&mut Command::new(DEPTH));
    for n in 1..=6 {
        let level = &report["levels"][n - 1];
        let graphs = orders(n);
        assert_eq!(level["orders"], graphs.len());
        let full = (1usize << n) - 1;
        let mut ideals = 0;
        let mut counts = vec![vec![0u64; n + 1]; n + 1];
        for g in graphs {
            for mask in 0..=full {
                if (0..n).all(|i| mask & (1 << i) == 0 || g[i] & !mask == 0) {
                    ideals += full - 1;
                }
            }
            for a in 1..full {
                let mut lengths = [0, 0];
                for (side, start) in [a, full ^ a].into_iter().enumerate() {
                    let mut layer = start;
                    let mut opposite = full ^ start;
                    while layer != 0 {
                        lengths[side] += 1;
                        let mut prior = 0;
                        for (i, parents) in g.iter().enumerate() {
                            if layer & (1 << i) != 0 {
                                prior |= parents;
                            }
                        }
                        layer = prior & opposite;
                        opposite ^= full;
                    }
                }
                counts[lengths[0].max(lengths[1])][lengths[0].min(lengths[1])] += 1;
            }
        }
        assert_eq!(level["counts"], json!(counts));
        assert_eq!(level["ideals"], ideals);
    }
}
