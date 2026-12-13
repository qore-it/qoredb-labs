use Mode::*;
use qoredb_goals::{
    TaskKey,
    canonical::sha256_hex,
    envelope::{Job, Plan as Calendar},
    prefix_space::{self, MODES, Mode, Plan},
};
use std::{fs, process::Command};

fn job(ready: u64, by: u64, cost: u64, hot: bool) -> Job {
    Job {
        at_ns: 0,
        ready_ns: ready,
        by_ns: by,
        serial_ns: cost,
        held_bytes: 1,
        hot,
        after_other: 0,
    }
}

fn plan(mode: Mode, lanes: [Vec<Job>; 2]) -> Plan {
    Plan {
        schema: "qoredb-goals/prefix-space/v1".into(),
        reply_ns: 8,
        turn_ns: 0,
        mixed_stride: 2,
        mode,
        calendar: Calendar {
            schema: "qoredb-goals/envelope/v1".into(),
            task: TaskKey::new("tiny", "dependency"),
            frame_ns: 20,
            probe_ns: 4,
            hold_bytes: 10,
            width: 2,
            reserve_percent: 0,
            lanes,
        },
    }
}

#[test]
fn tied_publication_can_fit_the_newly_released_head() {
    let mut next = job(0, 20, 1, false);
    next.after_other = 1;
    let mut p = plan(
        Pipeline,
        [vec![job(0, 20, 1, false), next], vec![job(0, 20, 1, false)]],
    );
    p.calendar.width = 3;
    let lead = p.lead().unwrap().unwrap();
    let fill = p.fill().unwrap().unwrap();
    assert_eq!(lead.waves[1].order, "s");
    assert_eq!(fill.waves[1].order, "ss");
    assert_eq!(fill.waves[1].publish_ns, 6);
    assert_eq!(fill.end_ns, 10);
    assert_eq!(lead.end_ns, 13);
    assert!(p.at_probe().unwrap().is_some());
}

#[test]
fn a_later_close_can_make_the_next_client_input_available_earlier() {
    let p = plan(
        Client,
        [
            vec![job(0, 9, 1, true), job(0, 18, 1, true)],
            vec![job(0, 9, 2, false)],
        ],
    );
    let (best, probe) = p.solve().unwrap();
    assert_eq!(best, probe);
    let s = probe.unwrap();
    assert_eq!(s.step_ns, 4);
    assert_eq!(
        s.waves
            .iter()
            .map(|w| (w.order.as_str(), w.end_ns))
            .collect::<Vec<_>>(),
        [("s", 5), ("b", 9), ("s", 18)]
    );
    assert_eq!(s.overlap_ns, 2);
}

#[test]
fn known_hot_commands_are_not_unknown_client_inputs() {
    let mut p = plan(Pipeline, [vec![job(0, 7, 1, true); 2], vec![]]);
    assert_eq!(p.solve().unwrap().1.unwrap().waves[0].order, "ss");
    p.mode = Public;
    assert!(p.solve().unwrap().1.is_none());
    p.mode = Client;
    assert!(p.solve().unwrap().0.is_none());
    p.mode = Mixed;
    assert!(p.solve().unwrap().1.is_some());
    p.calendar.lanes[0].push(job(0, 14, 1, true));
    assert!(p.solve().unwrap().1.is_none());
}

#[test]
fn cross_lane_observation_never_uses_an_unreleased_bulk_job() {
    let mut j = job(0, 9, 1, false);
    j.after_other = 1;
    for mode in MODES {
        let p = plan(mode, [vec![j], vec![job(0, 9, 1, false)]]);
        let fits = p.solve().unwrap().1.is_some();
        assert_eq!(fits, mode == Free);
    }
}

#[derive(Clone, Copy, Default)]
struct State {
    cut: [usize; 2],
    previous: u64,
    closed: u64,
    hot: Option<u64>,
    bulk: Option<u64>,
}

// Explore every FIFO word, preparation start, publication time and grouping.
fn exhaustive(p: &Plan, s: u64, t: State) -> bool {
    let c = &p.calendar;
    if t.cut == c.lanes.each_ref().map(Vec::len) {
        return true;
    }
    let width = if p.mode == Solo { 1 } else { c.width };
    for count in 1..=width {
        for bits in 0..1usize << count {
            let mut after = t.cut;
            let mut gates = vec![];
            let mut deadline = c.frame_ns;
            let mut hot = false;
            let mut ordinal = c.lanes[0][..t.cut[0]].iter().filter(|j| j.hot).count();
            for k in 0..count {
                let side = (bits >> k) & 1;
                let Some(j) = c.lanes[side].get(after[side]) else {
                    break;
                };
                let mut lo = j.ready_ns;
                if j.after_other > 0 {
                    let Some(at) = t.bulk else { break };
                    lo = lo.max(at);
                }
                if j.hot {
                    let gap = match p.mode {
                        Cut | Public => Some(0),
                        Client => Some(p.reply_ns),
                        Turn => Some(p.reply_ns + p.turn_ns),
                        Mixed if ordinal % p.mixed_stride as usize == 0 => {
                            Some(p.reply_ns + p.turn_ns)
                        }
                        _ => None,
                    };
                    if let Some(gap) = gap
                        && ordinal > 0
                    {
                        if hot {
                            break;
                        }
                        lo = lo.max(t.hot.unwrap() + gap);
                    }
                    hot = true;
                    ordinal += 1;
                }
                deadline = deadline.min(j.by_ns);
                after[side] += 1;
                gates.push((lo, if p.mode == Free { 0 } else { j.serial_ns }));
            }
            if gates.len() != count as usize {
                continue;
            }
            let from = match p.mode {
                Cut | Fold | Free => t.closed.max(gates.iter().map(|e| e.0).max().unwrap()),
                Stream => t.closed,
                _ => t.previous,
            };
            let mut times = vec![from];
            for (gate, work) in gates {
                let mut possible = vec![];
                for &start in &times {
                    for finish in start.max(gate) + work..=deadline {
                        if !possible.contains(&finish) {
                            possible.push(finish);
                        }
                    }
                }
                times = possible;
            }
            for prepared in times {
                for end in prepared.max(t.closed) + s..=deadline {
                    let pending = (0..2)
                        .flat_map(|i| &c.lanes[i][t.cut[i]..])
                        .filter(|j| j.at_ns < end)
                        .map(|j| j.held_bytes)
                        .sum::<u64>();
                    if pending > c.hold_bytes {
                        continue;
                    }
                    let state = State {
                        cut: after,
                        previous: end - s,
                        closed: end,
                        hot: if hot { Some(end) } else { t.hot },
                        bulk: t.bulk.or_else(|| (after[1] > 0).then_some(end)),
                    };
                    if exhaustive(p, s, state) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[test]
fn all_modes_match_small_exhaustive_calendars() {
    let mut seed = 94u64;
    let mut next = |n| {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 12) % n
    };
    for trial in 0..48 {
        let mut left = vec![];
        for i in 0..3 {
            let mut j = job(i + next(3), 4 + i + next(3), 1 + next(2), next(4) != 0);
            j.at_ns = i;
            j.after_other = u32::from(i == 1 && next(2) == 0);
            left.push(j);
        }
        let mut p = plan(
            Cut,
            [left, vec![job(next(5), 6 + next(3), 1 + next(2), false)]],
        );
        p.reply_ns = 1;
        p.turn_ns = 1;
        p.calendar.width = 2 + next(2) as u32;
        p.calendar.frame_ns = 8;
        p.calendar.probe_ns = next(4);
        p.calendar.hold_bytes = 2 + next(3);
        for mode in MODES {
            p.mode = mode;
            let (max, probe) = p.solve().unwrap();
            let exact = (0..=8).rev().find(|&s| exhaustive(&p, s, State::default()));
            assert_eq!(max.map(|s| s.step_ns), exact, "{trial}: {p:?}");
            assert_eq!(
                probe.is_some(),
                exact.is_some_and(|s| s >= p.calendar.probe_ns)
            );
            if matches!(mode, Pipeline | Turn) {
                for timer in [0, 2] {
                    if p.dispatch(timer).unwrap().is_some() {
                        assert!(probe.is_some());
                    }
                }
            }
        }
    }
}

#[test]
fn malformed_or_cyclic_input_is_not_a_release_license() {
    let mut p = plan(Solo, [vec![], vec![job(0, 6, 1, true)]]);
    assert!(p.solve().is_err());
    p.calendar.lanes[1][0].hot = false;
    p.calendar.lanes[1][0].after_other = 1;
    assert!(p.solve().is_err());
    p.calendar.lanes[1][0].after_other = 0;
    p.mixed_stride = 0;
    assert!(p.solve().is_err());
    p.mixed_stride = 2;
    p.turn_ns = u64::MAX;
    assert!(p.solve().is_err());
    p.turn_ns = 0;
    p.calendar.lanes[1][0].held_bytes = u64::MAX;
    assert!(p.solve().unwrap().0.is_none());
    assert!(p.dispatch(0).is_err());
}

#[test]
fn cli_returns_price_and_binds_exact_input() {
    let mut p = plan(Pipeline, [vec![job(0, 7, 1, true); 2], vec![]]);
    let temp = tempfile::tempdir().unwrap();
    let file = temp.path().join("job.json");
    for (mode, code) in [(Pipeline, 0), (Client, 3)] {
        p.mode = mode;
        let bytes = serde_json::to_vec_pretty(&p).unwrap();
        fs::write(&file, &bytes).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_qoredb-goals"))
            .args(["prefix-space", "--plan"])
            .arg(&file)
            .arg("--json")
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(code));
        let report: prefix_space::Report = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report.mode, mode);
        assert_eq!(report.plan_sha256, sha256_hex(&bytes));
        assert!(!report.qualification_evidence);
    }
}
