//! Standalone correctness and work screen; no product engine or candidate timing.
use qoredb_goals::{
    canonical::{digest_of, sha256_hex},
    synthesis::verdict::{Clause, Conflict, Decision, Request, compare, solve},
};
use serde_json::{Value, json};

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/verdict-protocol.md");
const CHALLENGE: &[u8] = include_bytes!("../../../docs/research/verdict-challenge.md");
use qoredb_goals::synthesis::verdict::{check_proposal, ordered};

fn clause(prior: u64, failed: bool) -> Clause {
    Clause { prior, failed }
}

fn writer(prior: u64, failed: bool) -> Request {
    Request {
        reads: vec![clause(prior, failed)],
        writes: vec![clause(0, false)],
    }
}

// Consume only the earlier decisions that actually wrote. Do not use the
// graph, an impact mask, a table, or the candidate's position calculation.
fn oracle(rows: &[Request], mut head: u64) -> Vec<Decision> {
    let mut published = Vec::<usize>::new();
    let mut results = Vec::new();
    for (slot, r) in rows.iter().enumerate() {
        let fails = |c: &Clause| c.failed || published.iter().any(|j| c.prior & (1u64 << j) != 0);
        let conflict = r
            .reads
            .iter()
            .position(fails)
            .map(Conflict::Condition)
            .or_else(|| r.writes.iter().position(fails).map(Conflict::Write));
        let checked_through = head;
        let sequence = if conflict.is_none() && !r.writes.is_empty() {
            published.push(slot);
            head += 1;
            Some(head)
        } else {
            None
        };
        results.push(Decision {
            conflict,
            checked_through,
            sequence,
        });
    }
    results
}

#[test]
fn every_forward_graph_and_initial_veto_set_through_five_slots() {
    let mut cases = 0;
    for n in 1..=5 {
        for graph in 0..1u64 << (n * (n - 1) / 2) {
            for initial in 0..1u64 << n {
                let mut bits = graph;
                let rows: Vec<_> = (0..n)
                    .map(|slot| {
                        let parents = bits & ((1 << slot) - 1);
                        bits >>= slot;
                        writer(parents, initial & (1 << slot) != 0)
                    })
                    .collect();
                let result = compare(&rows, 17).unwrap();
                assert_eq!(
                    result.candidate.decisions,
                    oracle(&rows, 17),
                    "{n}:{graph}:{initial}"
                );
                assert!(!result.candidate.fallback);
                cases += 1;
            }
        }
    }
    assert_eq!(cases, 33_866);
}

#[test]
fn identical_blocked_slots_still_require_different_failure_reasons() {
    for rejected in 0..2 {
        let rows = [
            writer(0, rejected == 0),
            writer(0, rejected == 1),
            Request {
                reads: vec![clause(1, false), clause(2, false)],
                writes: vec![clause(3, false)],
            },
            Request {
                reads: vec![clause(4, false)],
                writes: vec![],
            },
            Request {
                reads: vec![],
                writes: vec![clause(4, false), clause(3, false)],
            },
        ];
        let out = solve(&rows, 9).unwrap();
        assert_eq!(out.decisions, oracle(&rows, 9));
        assert_eq!(
            out.decisions[2].conflict,
            Some(Conflict::Condition(1 - rejected))
        );
        assert_eq!(
            out.decisions[3],
            Decision {
                checked_through: 10,
                sequence: None,
                conflict: None
            }
        );
        assert_eq!(out.decisions[4].conflict, Some(Conflict::Write(1)));
    }
}

#[test]
fn deny_invalid_evidence_and_check_real_position_exhaustion() {
    let valid = writer(0, false);
    let read = Request {
        reads: vec![clause(0, false)],
        writes: vec![],
    };
    let mut empty = read.clone();
    empty.reads.clear();
    assert!(solve(&[], 0).is_err());
    assert!(solve(&[empty], 0).is_err());
    assert!(solve(&vec![valid.clone(); 65], 0).is_err());
    for i in [0, 1, 63] {
        assert!(solve(&[writer(1 << i, false), valid.clone()], 0).is_err());
    }
    assert!(solve(&[read.clone(), writer(1, false)], 0).is_err());
    let mut oversized = valid.clone();
    oversized.reads = vec![clause(0, false); 257];
    assert!(solve(&[oversized], 0).is_err());
    assert!(solve(&[valid.clone(), valid.clone()], u64::MAX - 1).is_err());
    let last = solve(&[valid, read, writer(1, false)], u64::MAX - 1).unwrap();
    assert_eq!(last.decisions[0].sequence, Some(u64::MAX));
    assert_eq!(last.decisions[2].checked_through, u64::MAX);
    assert_eq!(last.decisions[2].sequence, None);
}

#[test]
fn crossing_fallback_keeps_every_decision_and_charges_failed_work() {
    for wires in [6usize, 7, 16, 32] {
        let rows: Vec<_> = (0..64)
            .map(|i| {
                let prior = if (32..32 + wires).contains(&i) {
                    1u64 << (i - 32)
                } else {
                    0
                };
                writer(prior, i % 7 == 2)
            })
            .collect();
        let report = solve(&rows, 0).unwrap();
        assert_eq!(report.decisions, oracle(&rows, 0));
        assert_eq!(report.fallback, wires > 6);
        assert_eq!(report.work.max_signatures, if wires == 6 { 64 } else { 65 });
        assert!(report.work.rows > 0);
        assert_eq!(
            report.work.evaluations,
            report.work.rows + if wires > 6 { 64 } else { 0 }
        );
    }
}

const FAMILIES: [&str; 6] = [
    "independent",
    "hot",
    "path",
    "sliding",
    "nested",
    "crossing",
];

fn shape(family: &str, n: usize, veto: bool) -> Vec<Request> {
    (0..n)
        .map(|i| {
            let failed = veto && i % 7 == 2;
            let mask = match family {
                "independent" => 0,
                "hot" => (1u64 << i) - 1,
                "path" => {
                    if i == 0 {
                        0
                    } else {
                        1 << (i - 1)
                    }
                }
                "sliding" if i % 2 == 1 => 1 << (i - 1),
                "sliding" => (i / 2..i)
                    .filter(|j| j % 2 == 1)
                    .fold(0, |m, j| m | (1 << j)),
                "nested" if i >= n / 2 => (1u64 << (i - n / 2 + 1)) - 1,
                "crossing" if i >= n / 2 => 1 << (i - n / 2),
                "nested" | "crossing" => 0,
                _ => unreachable!(),
            };
            if family == "hot" {
                Request {
                    reads: vec![clause(0, failed)],
                    writes: vec![clause(mask, false)],
                }
            } else {
                writer(mask, failed)
            }
        })
        .collect()
}

fn screen(family: &str, n: usize, veto: bool) -> Value {
    let rows = shape(family, n, veto);
    let result = compare(&rows, 100).unwrap();
    let report = &result.candidate;
    let expected = oracle(&rows, 100);
    assert_eq!(report.decisions, expected);
    let accepted = expected.iter().filter(|d| d.sequence.is_some()).count();
    assert_eq!(report.accepted.count_ones() as usize, accepted);
    assert_eq!(report.work.logical_table_bytes, 24 * report.work.rows);
    assert_eq!(report.fallback, family == "crossing" && n >= 16);
    if family == "nested" {
        assert_eq!(report.work.max_signatures, n / 2 + 1);
    }
    if family == "path" {
        assert!(!result.separated);
    }
    json!({"family":family,"slots":n,"veto":veto,"accepted":accepted,
        "decisions_sha256":digest_of(&expected).unwrap(),"edges":report.edges,
        "fallback":report.fallback,"tree_depth":result.tree_depth,"tree":report.work,
        "controls":result.controls,"best_control":result.best_control,"separated":result.separated})
}

#[test]
fn structural_screen() {
    let mut cases = Vec::new();
    for n in [8, 16, 32, 64] {
        for family in FAMILIES {
            for veto in [false, true] {
                cases.push(screen(family, n, veto));
            }
        }
    }
    assert_eq!(cases.len(), 48);
    let report = json!({"schema":"qoredb-goals/verdict-window/v1",
        "protocol_sha256":sha256_hex(PROTOCOL),
        "synthetic":true,"qualification_evidence":false,"promotion":false,
        "deployment_authorized":false,"cases":cases});
    println!("\nQOREDB_VERDICT {report}");
}

#[test]
fn only_one_guess_can_pass_for_a_complete_forward_graph() {
    let mut attempts = 0;
    let mut matches = 0;
    for n in 1..=5 {
        for graph in 0..1u64 << (n * (n - 1) / 2) {
            for initial in 0..1u64 << n {
                let mut bits = graph;
                let rows: Vec<_> = (0..n)
                    .map(|i| {
                        let mut r = writer(bits & ((1 << i) - 1), initial & (1 << i) != 0);
                        bits >>= i;
                        if i == n - 1 {
                            r.writes.clear();
                        }
                        r
                    })
                    .collect();
                let expected = oracle(&rows, 17);
                let mut found = 0;
                for guess in 0..1 << n {
                    attempts += 1;
                    if let Some(result) = check_proposal(&rows, 17, guess).unwrap() {
                        assert_eq!(result, expected);
                        found += 1;
                    }
                }
                assert_eq!(found, 1);
                matches += found;
            }
        }
    }
    assert_eq!(matches, 33_866);
    assert_eq!(attempts, 4 + 32 + 512 + 16_384 + 1_048_576);
}

#[test]
fn consistent_guesses_are_not_coverage_proofs() {
    let complete = [writer(0, false), writer(1, false)];
    let missing = [writer(0, false), writer(0, false)];
    assert!(check_proposal(&complete, 0, 2).unwrap().is_none()); // maximal but wrong order
    assert!(check_proposal(&complete, 0, 3).unwrap().is_none());
    assert!(check_proposal(&complete, 0, 5).unwrap().is_none()); // out-of-window bit
    let false_agreement = check_proposal(&missing, 0, 3).unwrap().unwrap();
    assert_ne!(false_agreement, oracle(&complete, 0));
    assert!(check_proposal(&[writer(1, false)], 0, 1).is_err());
    assert!(check_proposal(&complete, u64::MAX, 1).is_err());
}

#[test]
fn challenge_screen() {
    let mut cases = Vec::new();
    for n in [8, 16, 32, 64] {
        for family in FAMILIES {
            for veto in [false, true] {
                let rows = shape(family, n, veto);
                let eligible = rows
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| !r.reads.iter().chain(&r.writes).any(|c| c.failed))
                    .fold(0u64, |m, (i, _)| m | (1 << i));
                let expected = oracle(&rows, 100);
                let proposals = [eligible, eligible & 0x5555_5555_5555_5555];
                let hits = proposals.map(|guess| {
                    let answer = check_proposal(&rows, 100, guess).unwrap();
                    if let Some(result) = answer {
                        assert_eq!(result, expected);
                        true
                    } else {
                        false
                    }
                });
                let fallback = !hits.contains(&true);
                if fallback {
                    assert_eq!(ordered(&rows, 100).unwrap(), expected);
                }
                cases.push(json!({"family":family,"slots":n,"veto":veto,
                    "hits":hits,"fallback":fallback,"charged_checks":2*n,
                    "ordered_after_miss":if fallback{n}else{0},
                    "decisions_sha256":digest_of(&expected).unwrap()}));
            }
        }
    }
    let report = json!({"schema":"qoredb-goals/verdict-guess/v1","synthetic":true,
        "protocol_sha256":sha256_hex(PROTOCOL),"challenge_sha256":sha256_hex(CHALLENGE),
        "qualification_evidence":false,"promotion":false,"deployment_authorized":false,"cases":cases});
    println!("\nQOREDB_GUESS {report}");
}
