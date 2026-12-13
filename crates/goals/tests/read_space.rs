use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    read_space::{Plan, Report, search},
};
use std::{fs, process::Command};

fn example() -> Plan {
    Plan {
        schema: "qoredb-goals/read-space/v1".into(),
        task: TaskKey::new("toy", "reads"),
        nodes: 4,
        packets: 1,
        checks: vec![vec![1, 1, 1, 0], vec![1, 2, 0, 1]],
        outages: (0..16).collect(),
    }
}

fn mul(mut a: u16, b: u8) -> u8 {
    let mut p = 0;
    for i in 0..8 {
        if b >> i & 1 == 1 {
            p ^= a;
        }
        a <<= 1;
        if a & 256 != 0 {
            a ^= 285;
        }
    }
    p as u8
}

#[test]
fn decode_all_scalar_losses_and_check_explicit_counterexamples() {
    let p = example();
    let bytes = serde_json::to_vec(&p).unwrap();
    let r = search(&bytes).unwrap();
    assert_eq!(r.plan_sha256, sha256_hex(&bytes));
    assert!(!r.qualification_evidence);
    assert_eq!((r.required, r.bases), (2, 6));
    for l in r.losses {
        let absent = l.missing.count_ones();
        assert_eq!(l.ambiguity.is_some(), absent > 2);
        if let Some(v) = l.ambiguity {
            assert!(v.iter().any(|&b| b != 0));
            assert!(
                v.iter()
                    .enumerate()
                    .all(|(i, &b)| b == 0 || l.missing & (1 << i) != 0)
            );
            assert_eq!(v[2], v[0] ^ v[1]);
            assert_eq!(v[3], v[0] ^ mul(2, v[1]));
        }
        for (i, sym) in l.reads.into_iter().enumerate() {
            let lost = l.missing & (1 << i) != 0;
            assert_eq!(sym.is_none(), absent > 2 && lost);
            if let Some(recipe) = sym {
                assert!(recipe.exact());
                assert_eq!(recipe.lower, if lost { 2 } else { 1 });
                for (x, y) in [(255, 9), (1, 0), (0, 1)] {
                    let word = [x, y, x ^ y, x ^ mul(2, y)];
                    let mut actual = 0;
                    for &(col, c) in &recipe.terms {
                        assert_eq!(l.missing & (1 << col), 0);
                        actual ^= mul(u16::from(c), word[usize::from(col)]);
                    }
                    assert_eq!(word[i], actual);
                }
            }
        }
    }
}

#[test]
fn exact_when_only_one_basis_survives_even_if_rows_mix() {
    let mut p = example();
    p.nodes = 3;
    p.packets = 2;
    p.checks = vec![vec![1, 0, 1, 1, 1, 0], vec![0, 1, 0, 1, 0, 1]];
    p.outages = vec![1];
    let r = search(&serde_json::to_vec(&p).unwrap()).unwrap();
    let x = r.losses[0].reads[0].as_ref().unwrap();
    assert!(x.exact());
    assert_eq!(x.terms, [(2, 1), (3, 1), (4, 1)]);
}

#[test]
fn do_not_claim_a_minimum_for_an_unresolved_support() {
    let mut p = example();
    p.packets = 2;
    p.outages = vec![1];
    p.checks = vec![
        vec![1, 0, 1, 1, 1, 1, 0, 0],
        vec![0, 1, 0, 1, 1, 2, 0, 0],
        vec![1, 0, 2, 2, 0, 0, 1, 1],
        vec![0, 1, 0, 2, 0, 0, 1, 2],
    ];
    let r = search(&serde_json::to_vec(&p).unwrap()).unwrap();
    let x = r.losses[0].reads[0].as_ref().unwrap();
    assert_eq!((x.lower, x.terms.len()), (3, 4));
    assert!(!x.exact());
}

#[test]
fn reject_singular_geometry_or_invalid_outage() {
    let bad = |p: &Plan| assert!(search(&serde_json::to_vec(p).unwrap()).is_err());
    let mut p = example();
    p.outages.push(3);
    bad(&p);
    p.outages = vec![16];
    bad(&p);
    p.outages = vec![0];
    p.checks[1][1] = 1;
    bad(&p);
    p.checks[1].pop();
    bad(&p);
    p.packets = 0;
    bad(&p);
    p.nodes = 255;
    bad(&p);
}

#[test]
fn cli_distinguishes_missing_and_invalid() {
    let tmp = tempfile::tempdir().unwrap();
    let file = tmp.path().join("plan");
    let run = |p: &Plan| {
        fs::write(&file, serde_json::to_vec(p).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .args(["read-space", "--plan"])
            .arg(&file)
            .arg("--json")
            .output()
            .unwrap()
    };
    let mut p = example();
    let failed = run(&p);
    assert_eq!(failed.status.code(), Some(3));
    let report: Report = serde_json::from_slice(&failed.stdout).unwrap();
    assert_eq!(report.losses.len(), 16);
    p.outages = vec![3, 4];
    assert!(run(&p).status.success());
    p.checks.clear();
    assert_eq!(run(&p).status.code(), Some(1));
}
