use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    edge_space::{FIXED, Plan, Run, Space, View, search},
};
use std::{collections::BTreeSet, fs, process::Command};

fn view(at: u32) -> View {
    View {
        cohort: 1,
        windows: vec![vec![Run {
            source: 0,
            start: at,
            len: 4096,
        }]],
    }
}

fn plan() -> Plan {
    Plan {
        schema: "qoredb-goals/edge-space/v1".into(),
        task: TaskKey::new("example", "shift"),
        record_bytes: 4361,
        views: [1, 2, 0, 3].map(view).to_vec(),
    }
}

#[test]
fn first_fit_can_strand_two_compatible_endpoints() {
    let p = plan();
    let bytes = serde_json::to_vec(&p).unwrap();
    let r = search(&bytes).unwrap();
    assert_eq!(r.plan_sha256, sha256_hex(&bytes));
    assert!(!r.qualification_evidence);
    assert_eq!(r.first_fit.unwrap().masks, vec![3, 4, 8]);
    assert_eq!(r.best.unwrap().masks, vec![5, 10]);
    let thresholds = r
        .frontier
        .into_iter()
        .map(|x| x.unwrap().peak_bytes)
        .collect::<Vec<_>>();
    assert_eq!(thresholds, vec![4387, 4361, 4361, 4348]);
    let s = Space::build(&p.views).unwrap();
    assert!(s.best(4347).is_none());
    assert_eq!(s.best(4360).unwrap().masks.len(), 4);
}

#[test]
fn one_membership_must_work_across_every_window_and_grant() {
    let mut p = plan();
    for (i, v) in p.views.iter_mut().enumerate() {
        v.windows.push(vec![Run {
            source: (i % 2) as u32,
            start: 0,
            len: 4096,
        }]);
    }
    p.views[1].cohort = 2;
    let s = Space::build(&p.views).unwrap();
    assert!(s.frontier[0].is_none());
    assert_eq!(s.best(4361).unwrap().masks.len(), 3);
    assert_eq!(s.best(4359).unwrap().masks.len(), 4);
}

fn price(views: &[View], group: usize) -> Option<u32> {
    let mut cohorts = BTreeSet::new();
    let mut peak = 0;
    for page in 0..views[0].windows.len() {
        let mut symbols = BTreeSet::new();
        let mut recipe = 0;
        for (i, v) in views.iter().enumerate() {
            if group >> i & 1 == 0 {
                continue;
            }
            cohorts.insert(v.cohort);
            recipe += 8;
            for run in &v.windows[page] {
                recipe += 4;
                for offset in run.start..run.start + run.len {
                    symbols.insert((run.source, offset));
                }
            }
        }
        peak = peak.max((FIXED + recipe + symbols.len()) as u32);
    }
    (cohorts.len() == 1).then_some(peak)
}

fn brute(views: &[View], i: usize, bins: &mut Vec<usize>, result: &mut [Option<u32>]) {
    if i == views.len() {
        let Some(costs) = bins
            .iter()
            .map(|&m| price(views, m))
            .collect::<Option<Vec<_>>>()
        else {
            return;
        };
        let index = bins.len() - 1;
        let biggest = costs.into_iter().max().unwrap();
        result[index] = Some(biggest.min(result[index].unwrap_or(u32::MAX)));
        return;
    }
    for j in 0..bins.len() {
        bins[j] |= 1 << i;
        brute(views, i + 1, bins, result);
        bins[j] ^= 1 << i;
    }
    bins.push(1 << i);
    brute(views, i + 1, bins, result);
    bins.pop();
}

#[test]
fn every_small_partition_matches_literal_source_byte_sets() {
    let mut state = 33u32;
    let mut draw = |n| {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        (state >> 11) % n
    };
    for trial in 0..42 {
        let n = 1 + trial % 7;
        let views = (0..n)
            .map(|_| View {
                cohort: draw(1 + (trial % 3) as u32),
                windows: (0..3)
                    .map(|_| {
                        (0..=draw(2))
                            .map(|_| Run {
                                source: draw(2),
                                start: draw(12),
                                len: 1 + draw(6),
                            })
                            .collect()
                    })
                    .collect(),
            })
            .collect::<Vec<_>>();
        let mut expected = vec![None; n];
        brute(&views, 0, &mut vec![], &mut expected);
        let computed = Space::build(&views).unwrap();
        for (p, cost) in computed.frontier.iter().zip(expected) {
            assert_eq!(p.as_ref().map(|p| p.peak_bytes), cost);
            if let Some(p) = p {
                let mut seen = 0;
                for &m in &p.masks {
                    assert_eq!(seen & m, 0);
                    assert!(price(&views, m).unwrap() <= p.peak_bytes);
                    seen |= m;
                }
                assert_eq!(seen, (1 << n) - 1);
            }
        }
    }
}

#[test]
fn malformed_geometry_fails_before_publication() {
    for (start, len) in [(0, 0), (0, 4097), (u32::MAX, 1)] {
        let mut p = plan();
        p.views[0].windows[0][0] = Run {
            source: 3,
            start,
            len,
        };
        assert!(search(&serde_json::to_vec(&p).unwrap()).is_err());
    }
    let mut p = plan();
    p.views[1].windows.clear();
    assert!(Space::build(&p.views).is_err());
    assert!(Space::build(&vec![view(0); 13]).is_err());
}

#[test]
fn cli_distinguishes_blocked_from_malformed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("plan.json");
    for (width, status) in [(4361, 0), (4160, 3), (0, 1)] {
        let mut p = plan();
        p.record_bytes = width;
        fs::write(&path, serde_json::to_vec(&p).unwrap()).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .args(["edge-space", "--plan"])
            .arg(&path)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status));
        if status != 1 {
            let r: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
            assert_eq!(r["best"].is_null(), status == 3);
        }
    }
}
