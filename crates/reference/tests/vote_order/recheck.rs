//! Incremental recheck modes: a real process crash and one lost voter directory at
//! each crash point, plus a write that lands between precheck and the vote.

use super::{
    child,
    cluster::Cluster,
    spec::{Check, Phase, Shape},
    workload,
};
use qoredb::{
    handoff::branches::Select,
    quorum::{Leader, Mode, Network, Transaction, Verdict, live},
};
use qoredb_reference::checked;
use std::path::Path;

static VERDICTS: [Verdict; 4] = [
    Verdict::Committed,
    Verdict::ReadOnly,
    Verdict::Exists,
    Verdict::ReadOnly,
];
static EVENTS: [u16; 4] = [1, 0, 0, 0];
const MODES: [Check; 3] = [Check::Full, Check::Probe, Check::Delta];

/// Four completed inputs at one private cut: a write, a create and two old reads.
pub(super) fn window<N: Network>(leader: &Leader<N>) -> Result<Vec<Transaction>, String> {
    let mut group = Vec::new();

    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 700))?;
    checked(t.put(1, 200, "alpha"))?;
    group.push(t);

    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 701))?;
    checked(leader.point(&mut t, 3, Select::Latest))?;
    group.push(t);

    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 702))?;
    checked(t.insert(4, 220, "beta-four"))?;
    group.push(t);

    let mut t = checked(leader.begin(workload::ACTOR, workload::BRANCH, 703))?;
    checked(leader.point(&mut t, 5, Select::Latest))?;
    group.push(t);

    Ok(group)
}

pub(super) fn shape() -> Shape {
    let mut feed = workload::committed_staged();
    feed.push((workload::BASE + 1, 700, vec![(1, 200, "alpha".to_string())]));
    Shape::new(&VERDICTS, &EVENTS, feed)
}

/// The feed after the unrelated writer and then the window.
fn competed() -> workload::Expected {
    let mut feed = workload::committed_staged();
    feed.push((
        workload::UNRELATED,
        500,
        vec![(5, 500, "moved".to_string())],
    ));
    feed.push((workload::BASE + 2, 700, vec![(1, 200, "alpha".to_string())]));
    feed
}

/// Every recheck mode must recover from both crash points and one lost directory.
#[test]
fn prechecked_windows_recover_across_recheck_modes() {
    if let Some(spec) = std::env::var_os("VOTE_PRECHECK_CHILD") {
        child::run(Path::new(&spec));
    }
    let mut cells = Vec::new();
    for check in MODES {
        for phase in [Phase::Accepted, Phase::Acked] {
            cells.push((check, phase));
        }
    }
    for check in [Check::Probe, Check::Delta] {
        cells.push((check, Phase::Prechecked));
    }

    let temp = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for &(check, phase) in &cells {
        if let Err(e) = child::cell_recheck(temp.path(), check, phase) {
            failures.push(format!("{check:?} {}: {e}", phase.name()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of {} recheck cells failed: {}",
        failures.len(),
        cells.len(),
        failures.join("; ")
    );
}

/// A write between precheck and the vote changes no mode's decision.
#[test]
fn an_intervening_writer_decides_alike_in_every_recheck_mode() {
    let mut control: Option<Vec<(Verdict, u64)>> = None;
    let want = [
        (Verdict::Committed, workload::BASE + 2),
        (Verdict::ReadOnly, workload::BASE + 3),
        (Verdict::Exists, workload::BASE + 4),
        (Verdict::Conflict, workload::BASE + 5),
    ];
    for check in MODES {
        let name = format!("{check:?}");
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
        let cluster = Cluster::open(&db, config, None, None).unwrap();
        let mut leader = cluster.elect(config, 1).unwrap();
        workload::base(&mut leader).unwrap();
        cluster.flush().unwrap();

        let group = window(&leader).unwrap();
        if check != Check::Full {
            checked(leader.precheck_window(&group)).unwrap();
            // A precheck exposes no work of its own.
            workload::check_staged_view(&leader).unwrap();
            for state in cluster.closures().unwrap() {
                assert_eq!(
                    (state.durable.slot, state.debt),
                    (workload::BASE, 0),
                    "{name}: {state:?}"
                );
            }
        }

        // Another writer commits before the window is voted.
        assert_eq!(
            workload::unrelated(&mut leader).unwrap().sequence,
            workload::UNRELATED,
            "{name}"
        );
        cluster.flush().unwrap();

        let batch = checked(leader.certify_prechecked(check, &group)).unwrap();
        assert_eq!(batch.reused, vec![false; group.len()], "{name}");
        let decided: Vec<(Verdict, u64)> = batch
            .outcomes
            .iter()
            .map(|d| (d.verdict, d.receipt.sequence))
            .collect();
        assert_eq!(decided, want, "{name}: the stale read was not refused");
        if let Some(prior) = control.clone() {
            assert_eq!(
                decided, prior,
                "{name}: a recheck mode changed the decision"
            );
        } else {
            control = Some(decided);
        }
        assert_eq!(leader.head().slot, workload::BASE + 5, "{name}");
        workload::check_feed(&leader, workload::BASE + 5, &competed()).unwrap();

        // Ordinary exact retries claim no second position in any mode.
        let retry = checked(leader.certify(Mode::Ordered, &group)).unwrap();
        assert_eq!(retry.reused, vec![true; group.len()], "{name}");
        assert_eq!(retry.outcomes, batch.outcomes, "{name}");
        assert_eq!(leader.head().slot, workload::BASE + 5, "{name}");

        cluster.flush().unwrap();
        for state in cluster.closures().unwrap() {
            assert_eq!(state.debt, 0, "{name}: {state:?}");
        }
        workload::check_fresh(&mut leader, 950).unwrap();
    }
    assert_eq!(control.map(|c| c.len()), Some(want.len()));
}
