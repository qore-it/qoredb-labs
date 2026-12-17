//! Compare current and historical answers across vote and process failures.

mod child;
mod cut;
mod gate;
mod recheck;
mod spec;
mod wave;

use super::{cluster, workload};
use cluster::Cluster;
use qoredb::{
    handoff::branches::{Delivery, Select, View},
    quorum::{Answer, Closure, Failure, Leader, Mode, Network, Read, Verdict, WindowMode, live},
};
use qoredb_reference::{checked, view};
use spec::Phase;
use workload::{ACTOR, BASE, BRANCH, TIP, UNRELATED};

fn all_modes() -> [WindowMode; 4] {
    [
        WindowMode::Direct,
        WindowMode::Ballot,
        WindowMode::DirectDraft,
        WindowMode::BallotDraft,
    ]
}

fn at<T>(name: &str, result: Result<T, String>) -> T {
    result.unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn deliveries<N: Network>(leader: &Leader<N>, view: &View) -> Result<Vec<Delivery>, String> {
    let mut cursor = None;
    let mut items = Vec::new();
    loop {
        let Answer::Feed(page) = checked(leader.read(ACTOR, Read::Feed(view.clone(), cursor, 32)))?
        else {
            return Err("a feed returned another answer".into());
        };
        items.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => return Ok(items),
        }
    }
}

type Seen = Option<(u64, i64, String)>;

fn seen<N: Network>(leader: &Leader<N>, view: &View, key: u8) -> Result<Seen, String> {
    let Answer::Point(point) =
        checked(leader.read(ACTOR, Read::Point(view.clone(), key, Select::Latest)))?
    else {
        return Err("a point read returned another answer".into());
    };
    Ok(point.document.map(|d| {
        (
            d.id.transaction,
            d.time,
            d.edit.text().unwrap_or("<none>").into(),
        )
    }))
}

#[test]
fn every_window_mode_matches_the_ordered_outcomes() {
    for mode in all_modes() {
        let name = child::mode_name(&mode);
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
        let cluster = Cluster::open(&db, config, None, None).unwrap();
        let mut leader = cluster.elect(config, 1).unwrap();
        workload::base(&mut leader).unwrap();
        cluster.flush().unwrap();

        let (first, second) = workload::groups(&leader).unwrap();
        assert_eq!(
            workload::unrelated(&mut leader).unwrap().sequence,
            UNRELATED,
            "{name}"
        );
        cluster.flush().unwrap();
        let mut group = first;
        group.extend(second);

        let batch = at(name, checked(leader.certify_window_with(mode, &group)));
        at(name, workload::check_batch(&batch, TIP));
        at(
            name,
            workload::check_feed(&leader, TIP, &workload::committed_ordered()),
        );

        for state in cluster.closures().unwrap() {
            assert_eq!(state.policy, Closure::Carry, "{name}: {state:?}");
            assert_eq!(
                (state.durable.slot, state.debt),
                (UNRELATED, 7),
                "{name}: {state:?}"
            );
        }

        for chunk in group.chunks(4) {
            let retry = at(name, checked(leader.certify(Mode::Ordered, chunk)));
            assert_eq!(retry.reused, vec![true; chunk.len()], "{name}");
        }
        assert_eq!(leader.head().slot, TIP, "{name}");

        cluster.flush().unwrap();
        for state in cluster.closures().unwrap() {
            assert_eq!(state.debt, 0, "{name}: {state:?}");
        }
        at(name, workload::check_fresh(&mut leader, 950));
    }
}

#[test]
fn a_delayed_caller_reads_its_stale_outcome_and_old_view() {
    for mode in all_modes() {
        let name = child::mode_name(&mode);
        let tip = UNRELATED + 1;
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
        let (old, batch, t) = {
            let cluster = Cluster::open(&db, config, None, None).unwrap();
            let mut leader = cluster.elect(config, 1).unwrap();
            workload::base(&mut leader).unwrap();
            cluster.flush().unwrap();
            let old = view(&leader, ACTOR, BRANCH, Some(BASE)).unwrap();
            assert_eq!(deliveries(&leader, &old).unwrap().len(), 4, "{name}");

            // The caller reads before the competing write and writes only after it.
            let mut t = leader.begin(ACTOR, BRANCH, 501).unwrap();
            assert!(
                leader
                    .point(&mut t, 5, Select::Latest)
                    .unwrap()
                    .document
                    .is_some(),
                "{name}"
            );
            assert_eq!(
                workload::unrelated(&mut leader).unwrap().sequence,
                UNRELATED,
                "{name}"
            );
            cluster.flush().unwrap();
            t.put(5, 610, "late-five").unwrap();
            let batch = at(
                name,
                checked(leader.certify_window_with(mode, std::slice::from_ref(&t))),
            );
            (old, batch, t)
        };

        assert_eq!(batch.outcomes.len(), 1, "{name}");
        assert_eq!(batch.outcomes[0].verdict, Verdict::Conflict, "{name}");
        assert_eq!(batch.outcomes[0].receipt.sequence, tip, "{name}");
        assert_eq!(batch.outcomes[0].receipt.events, 0, "{name}");
        let mut ordered = workload::committed_staged();
        ordered.push((UNRELATED, 500, vec![(5, 500, "moved".to_string())]));

        let cluster = Cluster::open(&db, config, None, None).unwrap();
        let mut leader = cluster.elect(config, 2).unwrap();
        assert_eq!(leader.head().slot, tip, "{name}");
        at(name, workload::check_feed(&leader, tip, &ordered));
        let old_positions: Vec<_> = deliveries(&leader, &old)
            .unwrap()
            .iter()
            .map(|d| (d.position, d.request))
            .collect();
        assert_eq!(
            old_positions,
            vec![(1, 1), (2, 2), (3, 3), (4, 4)],
            "{name}: the lagging view changed across update and reopen"
        );
        assert_eq!(
            seen(&leader, &old, 5).unwrap(),
            Some((3, 120, "base-five".to_string())),
            "{name}: the lagging subscriber reads a newer version"
        );
        at(name, current_point(&leader));

        let retry = at(
            name,
            checked(leader.certify(Mode::Ordered, std::slice::from_ref(&t))),
        );
        assert_eq!(retry.reused, vec![true], "{name}");
        assert_eq!(retry.outcomes.as_slice(), &batch.outcomes[..], "{name}");
        assert_eq!(leader.head().slot, tip, "{name}");
    }
}

/// The current view shows the competing write, not the rejected one.
fn current_point<N: Network>(leader: &Leader<N>) -> Result<(), String> {
    let current = view(leader, ACTOR, BRANCH, None)?;
    let got = seen(leader, &current, 5)?;
    let want = Some((UNRELATED, 500, "moved".to_string()));
    if got != want {
        return Err(format!(
            "the current view shows {got:?} instead of {want:?}"
        ));
    }
    Ok(())
}

#[test]
fn an_uncertain_vote_fails_closed_and_a_new_term_recovers() {
    for mode in all_modes() {
        let name = child::mode_name(&mode);
        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("db");
        let config = checked(live::bootstrap(&db, [1, 2, 3])).unwrap();
        let cluster = Cluster::open(&db, config, None, None).unwrap();
        let txs = {
            let mut leader = cluster.elect(config, 1).unwrap();
            workload::base(&mut leader).unwrap();
            cluster.flush().unwrap();
            workload::fresh(&leader, 900).unwrap()
        };

        // Votes are sent, then learning loses its quorum.
        let mut leader = Leader::elect(config, 2, gate::Gate::new(&cluster)).unwrap();
        assert_eq!(
            leader.certify_window_with(mode, &txs),
            Err(Failure::Unknown),
            "{name}: an unknown vote outcome must fail closed"
        );
        assert!(
            matches!(
                leader.read(ACTOR, Read::View(BRANCH, None)),
                Err(Failure::Unknown)
            ),
            "{name}: an uncertain leader served a private draft"
        );
        assert!(
            matches!(
                leader.certify(Mode::Ordered, &txs[..4]),
                Err(Failure::Unknown)
            ),
            "{name}: an uncertain leader retried its own vote"
        );
        assert_eq!(leader.head().slot, BASE, "{name}");

        // A new term adopts the same run; ordinary exact retries find it.
        let mut next = cluster.elect(config, 3).unwrap();
        assert_eq!(next.head().slot, BASE + 4, "{name}");
        for chunk in txs.chunks(4) {
            let retry = at(name, checked(next.certify(Mode::Ordered, chunk)));
            assert_eq!(retry.reused, vec![true; chunk.len()], "{name}");
            assert!(
                retry
                    .outcomes
                    .iter()
                    .all(|d| d.verdict == Verdict::Committed),
                "{name}: a recovered decision changed"
            );
        }
        at(
            name,
            workload::check_feed(&next, BASE + 4, &child::expected(4)),
        );
    }
}

#[test]
fn a_crashed_window_recovers_in_every_new_mode() {
    if let Some(spec) = std::env::var_os("VOTE_ORDER_CHILD") {
        child::run(std::path::Path::new(&spec));
    }
    let temp = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for mode in all_modes() {
        for phase in [Phase::Accepted, Phase::Acked] {
            if let Err(e) = child::cell(temp.path(), &mode, phase) {
                failures.push(format!("{} {}: {e}", child::mode_name(&mode), phase.name()));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of 8 cells failed: {}",
        failures.len(),
        failures.join("; ")
    );
}
