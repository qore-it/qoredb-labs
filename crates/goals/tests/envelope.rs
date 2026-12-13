use qoredb_goals::TaskKey;
use qoredb_goals::canonical::sha256_hex;
use qoredb_goals::envelope::{Job, Plan, Report, search};
use serde_json::json;
use std::process::Command;

fn job(at: u64, ready: u64, due: u64) -> Job {
    Job {
        at_ns: at,
        ready_ns: ready,
        by_ns: due,
        serial_ns: 1,
        held_bytes: 2,
        after_other: 0,
        hot: false,
    }
}

fn plan(lanes: [Vec<Job>; 2]) -> Plan {
    Plan {
        schema: "qoredb-goals/envelope/v1".into(),
        task: TaskKey::new("toy", "mix"),
        width: 2,
        frame_ns: 10,
        reserve_percent: 0,
        hold_bytes: 10,
        probe_ns: 2,
        lanes,
    }
}

fn solve(p: &Plan) -> Report {
    let bytes = serde_json::to_vec(p).unwrap();
    let result = search(&bytes).unwrap();
    assert_eq!(result.plan_sha256, sha256_hex(&bytes));
    assert!(!result.qualification_evidence);
    result
}

// No dominance pruning: try each wait and every subset of up to four jobs.
fn brute(p: &Plan, step: u64, cap: u64, tickets: bool) -> bool {
    let mut input = vec![];
    for lane in [1, 0] {
        for &j in &p.lanes[lane] {
            input.push((lane, j));
        }
    }
    input.sort_by_key(|(_, j)| j.at_ns);
    let all = (1usize << input.len()) - 1;
    let mut queue = vec![(0u64, 0usize)];
    while let Some((clock, closed)) = queue.pop() {
        if closed == all {
            return true;
        }
        if clock >= p.frame_ns {
            continue;
        }
        let held: u64 = input
            .iter()
            .enumerate()
            .filter(|(i, (_, j))| closed & (1 << i) == 0 && j.at_ns <= clock)
            .map(|(_, (_, j))| j.held_bytes)
            .sum();
        if held > cap {
            continue;
        }
        queue.push((clock + 1, closed));
        for take in 1..=all {
            if take & closed != 0 || take.count_ones() > p.width {
                continue;
            }
            let mut blocked = false;
            let mut serial = 0;
            let mut hot = 0;
            let mut by = p.frame_ns;
            for (i, (side, j)) in input.iter().enumerate() {
                if take & (1 << i) == 0 {
                    continue;
                }
                let other = input
                    .iter()
                    .enumerate()
                    .filter(|(k, (s, _))| s != side && closed & (1 << k) != 0)
                    .count();
                let skipped = input[..i]
                    .iter()
                    .enumerate()
                    .any(|(k, (s, _))| (tickets || s == side) && (closed | take) & (1 << k) == 0);
                blocked |= skipped || clock < j.ready_ns || other < j.after_other as usize;
                hot += u32::from(j.hot);
                serial += j.serial_ns;
                by = by.min(j.by_ns);
            }
            if blocked || hot > 1 {
                continue;
            }
            let Some(end) = (clock + 1..=by).find(|t| {
                (t - clock) * u64::from(100 - p.reserve_percent) >= 100 * (serial + step)
            }) else {
                continue;
            };
            let extra: u64 = input
                .iter()
                .filter(|(_, j)| j.at_ns > clock && j.at_ns < end)
                .map(|(_, j)| j.held_bytes)
                .sum();
            if held + extra <= cap {
                queue.push((end, closed | take));
            }
        }
    }
    false
}

#[test]
fn exhaustive_waiting_and_subsets_confirm_both_boundaries() {
    for bits in 0..128 {
        let mut p = plan([
            vec![job(0, 0, 6), job(2, 3, 9)],
            vec![job(0, 0, 8), job(3, 4, 10)],
        ]);
        if bits & 1 != 0 {
            p.lanes[1][0].ready_ns = 5;
        }
        if bits & 2 != 0 {
            p.lanes[0][0].after_other = 1;
        }
        if bits & 4 != 0 {
            p.lanes[1][0].after_other = 1;
        }
        if bits & 8 != 0 {
            p.lanes[0][0].hot = true;
            p.lanes[0][1].hot = true;
        }
        if bits & 16 != 0 {
            p.hold_bytes = 6;
        }
        if bits & 32 != 0 {
            p.reserve_percent = 20;
        }
        if bits & 64 != 0 {
            p.lanes[0][1].serial_ns = 2;
            p.width = 3;
        }
        p.probe_ns = 1;
        let result = solve(&p);
        for locked in [false, true] {
            let seen = if locked {
                &result.ticket
            } else {
                &result.merge
            };
            let best = (0..=p.frame_ns)
                .rev()
                .find(|&t| brute(&p, t, p.hold_bytes, locked));
            assert_eq!(
                seen.as_ref().map(|s| s.step_ns),
                best,
                "{bits} locked={locked}"
            );
        }
        let least = (0..=8).find(|&cap| brute(&p, p.probe_ns, cap, false));
        assert_eq!(result.min_hold_bytes, least, "hold {bits}");
    }
}

#[test]
fn a_ready_independent_commit_may_overtake_but_a_joint_read_cannot() {
    let mut p = plan([vec![job(0, 0, 3)], vec![job(0, 5, 10)]]);
    let r = solve(&p);
    assert_eq!(r.merge.unwrap().step_ns, 2);
    assert!(r.ticket.is_none());
    p.lanes[0][0].after_other = 1;
    let r = solve(&p);
    assert!(r.merge.is_none() && r.ticket.is_none() && r.min_hold_bytes.is_none());
}

#[test]
fn completion_returns_credits_before_simultaneous_new_arrivals() {
    let mut p = plan([vec![job(0, 0, 3), job(3, 3, 9)], vec![]]);
    p.hold_bytes = 2;
    let r = solve(&p);
    assert_eq!(r.min_hold_bytes, Some(2));
    assert_eq!(r.merge.unwrap().peak_bytes, 2);
    p.lanes[0][1].at_ns = 2;
    assert_eq!(solve(&p).min_hold_bytes, Some(4));
    p.lanes[0][1].at_ns = 0;
    assert!(solve(&p).merge.is_none());
    assert!(p.dispatch(0).unwrap().is_none());
}

#[test]
fn late_arrivals_do_not_rewrite_an_online_choice() {
    let mut p = plan([vec![job(0, 0, 5)], vec![job(7, 7, 10)]]);
    let first = p.dispatch(0).unwrap().unwrap();
    p.lanes[1][0].at_ns = 6;
    assert_eq!(p.dispatch(0).unwrap().unwrap().waves[0], first.waves[0]);
    p.lanes[0][0].after_other = 1;
    assert!(p.dispatch(0).unwrap().is_none());
    p.lanes[1][0].after_other = 1;
    assert!(p.dispatch_limited(10).unwrap().is_none());
}

#[test]
fn validate_costs_shapes_and_overflow_before_allocation() {
    let mut p = plan([vec![job(1, 1, 5), job(2, 2, 7)], vec![]]);
    let check = |p: &Plan| search(&serde_json::to_vec(p).unwrap()).is_err();
    for (name, bad) in [
        ("schema", json!("future")),
        ("qualification_evidence", json!(true)),
        ("task", json!({})),
        ("width", json!(0)),
        ("width", json!(9)),
        ("frame_ns", json!(0)),
        ("probe_ns", json!(u64::MAX)),
        ("reserve_percent", json!(100)),
        ("hold_bytes", json!(0)),
        ("lanes", json!([[], []])),
    ] {
        let mut wrong = serde_json::to_value(&p).unwrap();
        wrong[name] = bad;
        assert!(
            search(&serde_json::to_vec(&wrong).unwrap()).is_err(),
            "{name}"
        );
    }
    for (name, bad) in [
        ("serial_ns", 0),
        ("held_bytes", 0),
        ("at_ns", 0),
        ("ready_ns", 1),
        ("held_bytes", u64::MAX),
        ("by_ns", 11),
        ("after_other", 1),
    ] {
        let mut wrong = serde_json::to_value(&p).unwrap();
        wrong["lanes"][0][1][name] = json!(bad);
        assert!(
            search(&serde_json::to_vec(&wrong).unwrap()).is_err(),
            "{name}"
        );
    }
    p.lanes = [vec![job(0, 0, 2); 256], vec![job(0, 0, 2); 256]];
    assert!(check(&p));
}

#[test]
fn command_respects_the_research_only_boundary() {
    let d = tempfile::tempdir().unwrap();
    let file = d.path().join("plan");
    let mut p = plan([vec![job(0, 0, 5)], vec![]]);
    for (ns, code) in [(4, 0), (5, 3)] {
        p.probe_ns = ns;
        std::fs::write(&file, serde_json::to_vec(&p).unwrap()).unwrap();
        let command = || {
            let mut c = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"));
            c.current_dir(d.path()).args(["envelope", "--plan", "plan"]);
            c
        };
        let output = command().arg("--json").output().unwrap();
        assert_eq!(output.status.code(), Some(code));
        let r: Report = serde_json::from_slice(&output.stdout).unwrap();
        assert!(!r.qualification_evidence);
        let plain = command().output().unwrap();
        assert_eq!(plain.status, output.status);
        assert!(
            String::from_utf8(plain.stdout)
                .unwrap()
                .contains("not qualification")
        );
        assert!(
            !command()
                .args(["--archive", "no"])
                .output()
                .unwrap()
                .status
                .success()
        );
        assert_eq!(std::fs::read_dir(d.path()).unwrap().count(), 1);
    }
}
