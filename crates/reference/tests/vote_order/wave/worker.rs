//! Real child process: release preinstalled windows, then abort at the armed point.

use super::super::{child::write_marker, cluster::Cluster};
use super::fixture::groups;
use super::{WavePhase, WaveSpec, check_batch, check_closures, check_snapshots, check_view};
use qoredb::quorum::{Boundary, Leader};
use qoredb_reference::checked;
use serde_json::{Value, json};
use std::{
    fs,
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

fn report(spec: &WaveSpec, cluster: &Cluster, leader: &Leader<&Cluster>, mut value: Value) -> ! {
    let snapshots = cluster.snapshots().unwrap_or_else(|e| panic!("child: {e}"));
    let closures = cluster.closures().unwrap_or_else(|e| panic!("child: {e}"));
    value["head"] = json!(leader.head().slot);
    value["debt"] = json!(closures.iter().map(|s| s.debt).collect::<Vec<_>>());
    value["pending"] = json!(
        snapshots
            .iter()
            .map(|s| s.pending.as_ref().map(|p| p.slot))
            .collect::<Vec<_>>()
    );
    value["replayed"] = json!(
        snapshots
            .iter()
            .map(|s| s.work.replayed)
            .collect::<Vec<_>>()
    );
    write_marker(&spec.marker, &value.to_string());
    std::process::abort();
}

fn child_run(spec: &WaveSpec) -> ! {
    let armed = Arc::new(AtomicBool::new(false));
    let hook: Option<super::super::cluster::Hook> =
        (spec.phase == WavePhase::AcceptTwo).then(|| {
            let (marker, armed) = (spec.marker.clone(), armed.clone());
            Arc::new(move |seen: Boundary| {
                if seen != Boundary::Accepted || !armed.swap(false, Ordering::AcqRel) {
                    return;
                }
                write_marker(&marker, r#"{"phase":"accept-two"}"#);
                std::process::abort();
            }) as super::super::cluster::Hook
        });
    let cluster =
        Cluster::open(&spec.db, spec.config, None, hook).unwrap_or_else(|e| panic!("child: {e}"));
    let mut leader = cluster
        .elect(spec.config, spec.term)
        .unwrap_or_else(|e| panic!("child: {e}"));
    if leader.head().slot != super::BASE {
        panic!("child: the installed prefix is missing");
    }
    cluster.flush().unwrap_or_else(|e| panic!("child: {e}"));
    let (first, second) = groups(&leader).unwrap_or_else(|e| panic!("child: {e}"));
    let mut train =
        checked(leader.stage_waves(&[first, second])).unwrap_or_else(|e| panic!("child: {e}"));
    checked(leader.await_wave(&train)).unwrap_or_else(|e| panic!("child: {e}"));
    check_view(&leader, 0).unwrap_or_else(|e| panic!("child: {e}"));
    check_snapshots(&cluster, super::BASE, None).unwrap_or_else(|e| panic!("child: {e}"));
    if spec.phase == WavePhase::Prepare {
        report(spec, &cluster, &leader, json!({"phase":"prepare"}));
    }
    let b1 = checked(leader.publish_wave(&mut train)).unwrap_or_else(|e| panic!("child: {e}"));
    check_batch(&b1, 0, false).unwrap_or_else(|e| panic!("child: {e}"));
    check_view(&leader, 1).unwrap_or_else(|e| panic!("child: {e}"));
    check_snapshots(&cluster, super::BASE + super::WIDTH, None)
        .unwrap_or_else(|e| panic!("child: {e}"));
    check_closures(&cluster, super::BASE, super::WIDTH).unwrap_or_else(|e| panic!("child: {e}"));
    if spec.phase == WavePhase::AckOne {
        checked(leader.await_wave(&train)).unwrap_or_else(|e| panic!("child: {e}"));
        check_view(&leader, 1).unwrap_or_else(|e| panic!("child: {e}"));
        check_closures(&cluster, super::BASE, super::WIDTH)
            .unwrap_or_else(|e| panic!("child: {e}"));
        report(
            spec,
            &cluster,
            &leader,
            json!({"phase":"ack-one","batch":b1}),
        );
    }
    checked(leader.await_wave(&train)).unwrap_or_else(|e| panic!("child: {e}"));
    check_view(&leader, 1).unwrap_or_else(|e| panic!("child: {e}"));
    check_closures(&cluster, super::BASE, super::WIDTH).unwrap_or_else(|e| panic!("child: {e}"));
    if spec.phase == WavePhase::AcceptTwo {
        armed.store(true, Ordering::Release);
        let _ = leader.publish_wave(&mut train);
        panic!("child: the second wave returned without crashing at acceptance");
    }
    let b2 = checked(leader.publish_wave(&mut train)).unwrap_or_else(|e| panic!("child: {e}"));
    check_batch(&b2, 1, false).unwrap_or_else(|e| panic!("child: {e}"));
    check_view(&leader, 2).unwrap_or_else(|e| panic!("child: {e}"));
    check_snapshots(&cluster, super::BASE + 2 * super::WIDTH, None)
        .unwrap_or_else(|e| panic!("child: {e}"));
    check_closures(&cluster, super::BASE + super::WIDTH, super::WIDTH)
        .unwrap_or_else(|e| panic!("child: {e}"));
    if spec.phase == WavePhase::AckTwo {
        report(
            spec,
            &cluster,
            &leader,
            json!({"phase":"ack-two","batches":[b1,b2]}),
        );
    }
    cluster.flush().unwrap_or_else(|e| panic!("child: {e}"));
    check_closures(&cluster, super::BASE + 2 * super::WIDTH, 0)
        .unwrap_or_else(|e| panic!("child: {e}"));
    check_snapshots(&cluster, super::BASE + 2 * super::WIDTH, None)
        .unwrap_or_else(|e| panic!("child: {e}"));
    check_view(&leader, 2).unwrap_or_else(|e| panic!("child: {e}"));
    report(
        spec,
        &cluster,
        &leader,
        json!({"phase":"flush","batches":[b1,b2]}),
    );
}

pub(super) fn run(spec: &Path) -> ! {
    let parsed: WaveSpec =
        serde_json::from_str(&fs::read_to_string(spec).expect("read spec")).expect("parse spec");
    child_run(&parsed)
}
