//! Abort a real child at one cut boundary, after writing its crash marker.

use super::{CutPhase, CutSpec, cluster, recheck, workload, write_marker};
use cluster::Cluster;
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

pub(super) fn run(spec: &Path) -> ! {
    let spec: CutSpec =
        serde_json::from_str(&fs::read_to_string(spec).expect("read spec")).expect("parse spec");
    child_run(&spec)
}

fn child_run(spec: &CutSpec) -> ! {
    let armed = Arc::new(AtomicBool::new(false));
    let hook: Option<cluster::Hook> = match spec.phase {
        CutPhase::Accepted => {
            let (marker, armed) = (spec.marker.clone(), armed.clone());
            Some(Arc::new(move |seen: Boundary| {
                if seen != Boundary::Accepted || !armed.swap(false, Ordering::AcqRel) {
                    return;
                }
                write_marker(&marker, r#"{"phase":"accepted"}"#);
                std::process::abort();
            }))
        }
        _ => None,
    };
    let cluster =
        Cluster::open(&spec.db, spec.config, None, hook).unwrap_or_else(|e| panic!("child: {e}"));
    let mut leader = cluster
        .elect(spec.config, spec.term)
        .unwrap_or_else(|e| panic!("child: {e}"));
    if leader.head().slot != workload::BASE {
        panic!("child: the installed prefix is missing");
    }
    cluster.flush().unwrap_or_else(|e| panic!("child: {e}"));
    let before: Vec<u64> = cluster
        .snapshots()
        .unwrap_or_else(|e| panic!("child: {e}"))
        .iter()
        .map(|s| s.ledger)
        .collect();
    let txs = recheck::window(&leader).unwrap_or_else(|e| panic!("child: {e}"));
    let prepared =
        checked(leader.prepare_cut(spec.mode, &txs)).unwrap_or_else(|e| panic!("child: {e}"));
    if spec.phase == CutPhase::Prepared {
        report(
            spec,
            &cluster,
            &leader,
            json!({"phase": "prepared", "before": before}),
        );
    }
    armed.store(true, Ordering::Release);
    let batch = checked(leader.publish_cut(prepared)).unwrap_or_else(|e| panic!("child: {e}"));
    armed.store(false, Ordering::Release);
    match spec.phase {
        CutPhase::Acked => report(
            spec,
            &cluster,
            &leader,
            json!({"phase": "acked", "batch": batch}),
        ),
        CutPhase::Accepted => panic!("child: the ACK returned without crashing at acceptance"),
        CutPhase::Prepared => unreachable!(),
    }
}

fn report(spec: &CutSpec, cluster: &Cluster, leader: &Leader<&Cluster>, mut value: Value) -> ! {
    let snapshots = cluster.snapshots().unwrap_or_else(|e| panic!("child: {e}"));
    let debt: Vec<u64> = cluster
        .closures()
        .unwrap_or_else(|e| panic!("child: {e}"))
        .iter()
        .map(|s| s.debt)
        .collect();
    value["head"] = json!(leader.head().slot);
    value["debt"] = json!(debt);
    value["votes"] = json!(snapshots.iter().map(|s| s.work.votes).collect::<Vec<_>>());
    value["staged"] = json!(snapshots.iter().map(|s| s.work.staged).collect::<Vec<_>>());
    value["pending"] = json!(
        snapshots
            .iter()
            .map(|s| s.pending.is_some())
            .collect::<Vec<_>>()
    );
    value["ledger"] = json!(snapshots.iter().map(|s| s.ledger).collect::<Vec<_>>());
    write_marker(&spec.marker, &value.to_string());
    std::process::abort();
}
