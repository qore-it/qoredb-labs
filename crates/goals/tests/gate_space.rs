use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    gate_space::{Action, Plan, Report, search},
};
use std::{fs, process::Command};

fn job(name: &str, ns: u64, flights: u32, paths: Vec<Vec<usize>>) -> Action {
    Action {
        name: name.to_owned(),
        ns,
        flights,
        paths,
    }
}

fn example() -> Plan {
    Plan {
        schema: "qoredb-goals/gate-space/v1".into(),
        task: TaskKey::new("test", "guard"),
        limit_ns: 14,
        probe_ns: 3,
        required: vec![0, 1],
        disabled: vec![],
        nodes: vec![
            job("A", 5, 1, vec![]),
            job("B", 3, 2, vec![]),
            job("checked", 5, 0, vec![vec![0, 1]]),
            job("fallback", 12, 0, vec![vec![0, 1]]),
            job("publish", 0, 0, vec![vec![2], vec![3]]),
        ],
    }
}
fn solve(p: &Plan) -> Report {
    let bytes = serde_json::to_vec(p).unwrap();
    let r = search(&bytes).unwrap();
    assert_eq!(r.plan_sha256, sha256_hex(&bytes));
    assert!(!r.qualification_evidence);
    r
}

#[test]
fn slower_bypass_is_still_unsafe_even_if_currently_down() {
    let mut p = example();
    let r = solve(&p);
    assert!(r.admits());
    let best = r.best.unwrap();
    assert_eq!(best.end_ns, 14);
    assert_eq!(best.critical, [1, 2, 4]);
    assert_eq!(best.propagation_ns, 3);
    assert_eq!(r.miss.unwrap().end_ns, 16);
    p.nodes[3].paths = vec![vec![0]];
    p.disabled = vec![3];
    let bad = solve(&p);
    assert!(!bad.admits());
    let bypass = bad.bypass.unwrap();
    assert_eq!(bypass.omitted, 1);
    assert_eq!(bypass.path.end_ns, 17);
    assert_eq!(bypass.path.critical, [0, 3, 4]);
}

#[test]
fn distinguish_unreachable_infeasible_and_unbounded() {
    let mut p = example();
    p.disabled = vec![1];
    let unavailable = solve(&p);
    assert!(
        unavailable.probe.is_none() && unavailable.best.is_none() && unavailable.miss.is_none()
    );
    p.disabled.clear();
    p.limit_ns = 2;
    let expensive = solve(&p);
    assert_eq!(expensive.miss.unwrap().propagation_ns, 0);
    p.limit_ns = 14;
    p.nodes[0].flights = 0;
    p.nodes[1].flights = 0;
    let unlimited = solve(&p);
    assert!(unlimited.admits() && unlimited.unbounded);
    assert_eq!(unlimited.best.unwrap().end_ns, 10);
}

fn enumerate(p: &Plan, delay: u64, disabled: &[usize]) -> Option<u64> {
    let n = p.nodes.len();
    let mut best = None;
    for pick in 0..1usize << n {
        let mut end = vec![None; n];
        for (i, node) in p.nodes.iter().enumerate() {
            if disabled.contains(&i) {
                continue;
            }
            let mut ready = 0u64;
            if !node.paths.is_empty() {
                let Some(path) = node.paths.get((pick >> i) & 1) else {
                    continue;
                };
                if path.iter().any(|&j| end[j].is_none()) {
                    continue;
                }
                for &j in path {
                    ready = ready.max(end[j].unwrap());
                }
            }
            end[i] = Some(ready + node.ns + u64::from(node.flights) * delay);
        }
        if let Some(x) = end[n - 1] {
            best = Some(best.map_or(x, |v: u64| v.min(x)));
        }
    }
    best
}

#[test]
fn exhaustive_choices_check_shared_subgraphs_and_switching_paths() {
    let mut state = 7u64;
    let mut draw = |n| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 25) as usize % n
    };
    for t in 0..80 {
        let mut p = example();
        p.nodes.clear();
        p.limit_ns = 10;
        p.required = vec![0, 1];
        p.disabled = if t % 3 == 0 { vec![draw(6)] } else { vec![] };
        for i in 0..7 {
            let mut paths = vec![];
            if i > 1 {
                for _ in 0..=draw(2) {
                    let mut set = vec![draw(i), draw(i)];
                    set.dedup();
                    paths.push(set);
                }
            }
            p.nodes.push(job(
                &format!("job-{i}"),
                draw(5) as u64,
                draw(3) as u32,
                paths,
            ));
        }
        let r = solve(&p);
        let possible: Vec<_> = (0..=11).map(|i| enumerate(&p, i, &p.disabled)).collect();
        let fits = possible.iter().rposition(|x| x.is_some_and(|v| v <= 10));
        assert_eq!(r.best.as_ref().map(|b| b.propagation_ns as usize), fits);
        assert_eq!(r.unbounded, fits == Some(11));
        assert_eq!(r.probe.map(|v| v.end_ns), possible[3]);
        let omitted = p
            .required
            .iter()
            .find(|&&idx| enumerate(&p, 0, &[idx]).is_some());
        assert_eq!(r.bypass.map(|b| b.omitted), omitted.copied());
    }
}

#[test]
fn reject_an_empty_alternative_forward_reference_or_vacuous_guard() {
    let mut p = example();
    for invalid in [vec![], vec![0, 0], vec![2], vec![100]] {
        p.nodes[2].paths = vec![invalid];
        assert!(p.at(0).is_err());
    }
    let mut p = example();
    p.required = vec![4];
    assert!(p.at(0).is_err());
    p.required = vec![0];
    p.nodes[1].name = "A".into();
    assert!(p.at(0).is_err());
}

#[test]
fn cli_blocks_on_misses_and_unsafe_plans() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("gates.json");
    let run = |p: &Plan| {
        fs::write(&path, serde_json::to_vec(p).unwrap()).unwrap();
        Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .args(["gate-space", "--plan"])
            .arg(&path)
            .arg("--json")
            .output()
            .unwrap()
    };
    let mut p = example();
    assert!(run(&p).status.success());
    p.probe_ns = 4;
    assert_eq!(run(&p).status.code(), Some(3));
    p.probe_ns = 0;
    p.nodes[4].paths.push(vec![0]);
    let out = run(&p);
    assert_eq!(out.status.code(), Some(3));
    assert!(
        serde_json::from_slice::<Report>(&out.stdout)
            .unwrap()
            .bypass
            .is_some()
    );
    p.nodes.clear();
    assert_eq!(run(&p).status.code(), Some(1));
}
