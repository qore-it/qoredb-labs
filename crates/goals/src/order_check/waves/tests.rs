use super::*;
use wave::{File, Mark, Step, Totals};

#[test]
fn schedules_never_stage_inputs_that_require_a_reply() {
    let cases = wave::schedule();
    assert_eq!(cases.len(), 200);
    for c in cases {
        if c.shape == Shape::Reply {
            assert!(!c.advance());
        }
        if c.shape == Shape::Abandon {
            assert_eq!(c.releases(), 1);
            assert_eq!(c.builds() == 3, c.advance());
        }
    }
}

fn abandonment() -> (Expected, Sample) {
    let h = expected([7; 16], Shape::Abandon).unwrap();
    let case = Case {
        path: Schedule::AheadDrain,
        shape: Shape::Abandon,
        repeat: 0,
    };
    let name = |id: usize, g: usize| format!("{:032x}", id * 3 + g);
    let mut copies = vec![];
    for id in 0..2 {
        for g in 0..3 {
            let base = 10 + 20 * g as u64;
            copies.push(Image {
                member: id as u8,
                catalog: name(id, g),
                pin: h.pins[(g + 1) * WIDTH].clone(),
                fork: [base, base + 2],
                build: [base + 5, base + 7],
                install: [base + 7, base + 14],
                verify: [base + 14, base + 16],
                ready: base + 24,
                file_bytes: 8192,
                installed_file_bytes: 8192,
                reflink: true,
                validated: 8,
                staged_positions: 8,
                owner_commits: 2,
                catalog_commits: 1,
                peak_bytes: 150_000,
                abandoned: g > 0,
            });
        }
    }
    let decisions = &h.runs[0].plan["outcomes"];
    let retry = json!([decisions]);
    let tip = h.runs[0].tip["digest"].as_str().unwrap().to_owned();
    let s = Sample {
        case,
        wire_sha256: "a".repeat(64),
        start_ns: 1,
        steps: vec![Step {
            inputs_ns: 1,
            launched_ns: 13,
            release_ns: 35,
            ack_ns: 50,
            read_ns: 55,
            flushed_ns: 55,
            end_ns: 56,
            tip: tip.clone(),
            decisions: decisions.clone(),
            delivered: h.delivered[0].clone(),
            members: std::array::from_fn(|i| Mark {
                member: i as u8,
                ledger_sequence: 4,
                vote_bytes: 16000,
                installed: 8,
                pending: 0,
                proof_through: 0,
                carried: 8,
                folds: 0,
                seals: 0,
                open_handles: 1,
                retired: 0,
                retire_ns: 0,
            }),
        }],
        abandoned_ns: 75,
        drained_ns: 110,
        reopen_ns: 4,
        totals: std::array::from_fn(|i| Totals {
            member: i as u8,
            ledger_end: 5,
            ledger_bytes: 25000,
            ledger_growth: 17000,
            projection_growth: 120000,
            catalog_commits: 1,
            owner_commits: 2,
            installed: 8,
            proof_through: 8,
            folds: 0,
            seals: 1,
            active_files: std::iter::once("view".to_string())
                .chain((0..3).map(|g| format!("view-{}", name(i, g))))
                .map(|dir| File {
                    dir,
                    bytes: 8192,
                    blocks: 16,
                })
                .collect(),
            retired: 1,
            retire_ns: 5,
        }),
        copies,
        cuts: h.cuts[..=8].to_vec(),
        recovered: h.cuts[..=8].to_vec(),
        views_sha256: h.views_sha256.clone(),
        reopened_views_sha256: h.views_sha256.clone(),
        live_retries_sha256: qoredb_goals::canonical::digest_of(&retry).unwrap(),
        retry,
        reopened_head: tip,
    };
    (h, s)
}

#[test]
fn unused_worker_time_is_paid_once_per_voter_and_never_counts_as_useful_overlap() {
    let (h, s) = abandonment();
    checked(&s, &h).unwrap();
    let mut b = Bill::default();
    storage::check(&s, &h, &mut b).unwrap();
    assert_eq!(
        (b.abandoned, b.unused_ns, b.preparing, b.install),
        (4, 26, 39, 21)
    );
    assert_eq!((b.concurrent, b.overlap), (0, 0));
    assert_eq!((b.retires, b.retire_ns, b.witness_bytes), (2, 5, 32000));
    assert_eq!(b.catalog_bytes, 8 * 8192);
}

#[test]
fn an_unpublished_tip_cannot_supply_a_cut_or_shortcut_the_drain() {
    let (h, mut s) = abandonment();
    s.reopened_head = h.runs[2].tip["digest"].as_str().unwrap().into();
    assert!(checked(&s, &h).is_err());
    s.reopened_head = s.steps[0].tip.clone();
    s.abandoned_ns = 60;
    let audit = |s: &Sample| storage::check(s, &h, &mut Bill::default());
    assert!(audit(&s).is_err());
    s.abandoned_ns = 75;
    s.copies[1].fork = [22, 24];
    assert!(audit(&s).is_err());
    s.copies[1].fork = [30, 32];
    s.steps[0].members[0].proof_through = 8;
    assert!(audit(&s).is_err());
    s.steps[0].members[0].proof_through = 0;
    s.totals[1].active_files.pop();
    assert!(audit(&s).is_err());
}
