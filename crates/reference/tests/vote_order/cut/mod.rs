//! Real aborts after cut prepare, acceptance and ACK, plus one lost voter
//! directory, for every opt-in quorum cut mode.

mod child;

use super::{
    child::{crashed, launch, write_marker},
    cluster::{self, Cluster},
    recheck,
    spec::Shape,
    workload,
};
use qoredb::quorum::{
    Batch, Closure, Config, CutMode, Decision, Failure, Leader, Mode, Network, Transaction, live,
};
use qoredb_reference::checked;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const CHILD_TEST: &str = "vote_order::cut::cut_crashes_recover_across_every_mode";
const CHILD_ENV: &str = "VOTE_ORDER_CUT_CHILD";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum CutPhase {
    Prepared,
    Accepted,
    Acked,
}

impl CutPhase {
    fn name(self) -> &'static str {
        match self {
            Self::Prepared => "after prepare",
            Self::Accepted => "after acceptance",
            Self::Acked => "after ACK",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Prepared => "prepared",
            Self::Accepted => "accepted",
            Self::Acked => "acked",
        }
    }

    fn durable(self) -> bool {
        self != Self::Prepared
    }
}

#[derive(Serialize, Deserialize)]
struct CutSpec {
    db: PathBuf,
    config: Config,
    mode: CutMode,
    phase: CutPhase,
    term: u64,
    marker: PathBuf,
}

fn all_modes() -> [CutMode; 4] {
    [
        CutMode::Inline,
        CutMode::InlineSeal,
        CutMode::Reference,
        CutMode::ReferenceSeal,
    ]
}

fn mode_name(mode: CutMode) -> &'static str {
    match mode {
        CutMode::Inline => "inline",
        CutMode::InlineSeal => "inline-seal",
        CutMode::Reference => "reference",
        CutMode::ReferenceSeal => "reference-seal",
    }
}

fn reference(mode: CutMode) -> bool {
    matches!(mode, CutMode::Reference | CutMode::ReferenceSeal)
}

#[test]
fn cut_crashes_recover_across_every_mode() {
    if let Some(spec) = std::env::var_os(CHILD_ENV) {
        child::run(Path::new(&spec));
    }
    let temp = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for mode in all_modes() {
        for phase in [CutPhase::Prepared, CutPhase::Accepted, CutPhase::Acked] {
            if let Err(e) = cell(temp.path(), mode, phase) {
                failures.push(format!("{} {}: {e}", mode_name(mode), phase.name()));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "{} of 12 cut cells failed: {}",
        failures.len(),
        failures.join("; ")
    );
}

fn cell(dir: &Path, mode: CutMode, phase: CutPhase) -> Result<(), String> {
    const LOST: u8 = 1;
    let label = format!("{}-{}", mode_name(mode), phase.tag());
    let dir = dir.join(&label);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = dir.join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3]))?;
    // Content-identical to the completed window the child rebuilds at the same cut.
    let original = {
        let cluster = Cluster::open(&db, config, None, None)?;
        let mut leader = cluster.elect(config, 1)?;
        workload::base(&mut leader)?;
        cluster.flush()?;
        recheck::window(&leader)?
    };
    let spec = CutSpec {
        db: db.clone(),
        config,
        mode,
        phase,
        term: 2,
        marker: dir.join("marker.json"),
    };
    let spec_path = dir.join("spec.json");
    fs::write(
        &spec_path,
        serde_json::to_vec(&spec).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut process = launch(&dir, &spec_path, CHILD_TEST, CHILD_ENV)?;
    let report = crashed(&dir, &mut process)?;
    let report: Value =
        serde_json::from_str(&report).map_err(|e| format!("the marker is not JSON: {e}"))?;
    fs::remove_dir_all(db.join(LOST.to_string()))
        .map_err(|e| format!("the lost voter directory: {e}"))?;
    verify(&spec, LOST, &report, &original).map_err(|e| format!("{label}: {e}"))
}

fn verify(
    spec: &CutSpec,
    lost: u8,
    report: &Value,
    original: &[Transaction],
) -> Result<(), String> {
    let (config, phase, mode) = (spec.config, spec.phase, spec.mode);
    let shape = recheck::shape();
    let tip = shape.tip();
    let width = shape.len() as u64;
    let cluster = Cluster::open(&spec.db, config, Some(lost), None)?;
    if cluster.present() < 2 {
        return Err("fewer than two voter directories survived".into());
    }
    let carried = phase.durable();
    for snapshot in cluster.snapshots()? {
        let want_pending = carried.then_some(tip);
        if snapshot.head.slot != workload::BASE
            || snapshot.pending.as_ref().map(|p| p.slot) != want_pending
        {
            return Err(format!(
                "member {} did not stop mid-cut at {}: {snapshot:?}",
                snapshot.member,
                phase.name()
            ));
        }
    }
    for state in cluster.closures()? {
        if state.policy != Closure::Carry || (state.durable.slot, state.debt) != (workload::BASE, 0)
        {
            return Err(format!(
                "a reopened voter closure {state:?} is not the old carried cut"
            ));
        }
    }

    let acked = match phase {
        CutPhase::Prepared => {
            check_prepared_report(report, mode, &cluster)?;
            None
        }
        CutPhase::Accepted => {
            if report["phase"] != json!("accepted") || report.get("batch").is_some() {
                return Err(format!(
                    "the accepted child did not stop mid-vote: {report}"
                ));
            }
            None
        }
        CutPhase::Acked => {
            let batch: Batch = serde_json::from_value(report["batch"].clone())
                .map_err(|e| format!("the child did not report its ACKed batch: {e}"))?;
            check_fresh_batch(&batch, &shape)?;
            if report["phase"] != json!("acked")
                || report["head"].as_u64() != Some(tip)
                || report["debt"] != json!([width, width, width])
                || report["votes"] != json!([width, width, width])
                || report["pending"] != json!([false, false, false])
            {
                return Err(format!(
                    "the ACKed cut was flushed before the crash: {report}"
                ));
            }
            Some(batch)
        }
    };

    let mut leader = cluster.elect(config, 3)?;
    let recovered = if carried { tip } else { workload::BASE };
    if leader.head().slot != recovered {
        return Err(format!(
            "the new term recovered slot {} instead of {recovered}",
            leader.head().slot
        ));
    }
    for snapshot in cluster.snapshots()? {
        if snapshot.head.slot != recovered || snapshot.pending.is_some() {
            return Err(format!(
                "member {} did not adopt the recovered cut: {snapshot:?}",
                snapshot.member
            ));
        }
    }
    let expect_debt = if carried { width } else { 0 };
    for state in cluster.closures()? {
        if state.policy != Closure::Carry
            || (state.durable.slot, state.debt) != (workload::BASE, expect_debt)
        {
            return Err(format!(
                "an elected voter closure {state:?} does not carry {expect_debt} positions"
            ));
        }
    }

    let expected = if !carried {
        workload::check_staged_view(&leader)?;
        workload::check_feed(&leader, workload::BASE, &workload::committed_staged())?;
        let prepared = checked(leader.prepare_cut(mode, original))?;
        let batch = checked(leader.publish_cut(prepared))?;
        check_fresh_batch(&batch, &shape)?;
        if leader.head().slot != tip {
            return Err(format!(
                "the recovered cut ended at slot {} instead of {tip}",
                leader.head().slot
            ));
        }
        Some(batch)
    } else {
        acked
    };
    let recovered_decisions = retry_decisions(&mut leader, original, &shape)?;
    if expected.is_some_and(|batch| batch.outcomes != recovered_decisions) {
        return Err("the ACKed batch differs from the recovered decisions".into());
    }
    workload::check_feed(&leader, tip, &shape.feed)?;
    check_window_view(&leader)?;
    for state in cluster.closures()? {
        if state.policy != Closure::Carry
            || (state.durable.slot, state.debt) != (workload::BASE, width)
        {
            return Err(format!(
                "a recovered voter closure {state:?} does not carry the cut"
            ));
        }
    }

    cluster.flush()?;
    for state in cluster.closures()? {
        if state.policy != Closure::Carry || (state.durable.slot, state.debt) != (tip, 0) {
            return Err(format!(
                "the flush left closure {state:?} instead of the tip {tip}"
            ));
        }
    }
    workload::check_fresh(&mut leader, 950)?;

    // A second loss on top of the removed directory leaves no quorum.
    let keep = (0..3u8).find(|m| *m != lost).ok_or("no surviving member")?;
    cluster.isolate(0b111 & !(1 << keep));
    match Leader::elect(config, 4, &cluster) {
        Err(Failure::NoQuorum) => Ok(()),
        Err(e) => Err(format!("a missing majority did not fail closed: {e:?}")),
        Ok(_) => Err("an election without a majority granted authority".into()),
    }
}

fn check_prepared_report(report: &Value, mode: CutMode, cluster: &Cluster) -> Result<(), String> {
    if report["phase"] != json!("prepared") || report.get("batch").is_some() {
        return Err(format!(
            "the prepared child did not stop after prepare: {report}"
        ));
    }
    if report["head"].as_u64() != Some(workload::BASE)
        || report["debt"] != json!([0, 0, 0])
        || report["votes"] != json!([0, 0, 0])
        || report["pending"] != json!([false, false, false])
    {
        return Err(format!(
            "prepare reserved a vote, position or publication: {report}"
        ));
    }
    let numbers = |key: &str| -> Result<Vec<u64>, String> {
        let values = report[key]
            .as_array()
            .ok_or_else(|| format!("missing {key}: {report}"))?;
        if values.len() != 3 {
            return Err(format!("{key} did not name three voters: {report}"));
        }
        values
            .iter()
            .map(|v| {
                v.as_u64()
                    .ok_or_else(|| format!("{key} is not numeric: {report}"))
            })
            .collect()
    };
    let before = numbers("before")?;
    let ledger = numbers("ledger")?;
    let staged = numbers("staged")?;
    for i in 0..3 {
        let expected = if reference(mode) {
            recheck::shape().len() as u64
        } else {
            0
        };
        if (ledger[i] > before[i]) != reference(mode)
            || ledger[i] < before[i]
            || staged[i] != expected
        {
            return Err(format!("wrong private deposit on voter {i}: {report}"));
        }
    }
    for snapshot in cluster.snapshots()? {
        let i = usize::from(snapshot.member);
        if snapshot.ledger != ledger[i] {
            return Err(format!(
                "member {} changed its private ledger on reopen: {} != {}",
                snapshot.member, snapshot.ledger, ledger[i]
            ));
        }
    }
    Ok(())
}

fn check_fresh_batch(batch: &Batch, shape: &Shape) -> Result<(), String> {
    if batch.reused != vec![false; shape.len()] {
        return Err(format!("a fresh cut reused {batch:?}"));
    }
    if batch.outcomes.len() != shape.len() {
        return Err(format!(
            "the cut returned {} outcomes instead of {}",
            batch.outcomes.len(),
            shape.len()
        ));
    }
    for (decision, (verdict, sequence, events)) in batch.outcomes.iter().zip(shape.decisions()) {
        if decision.verdict != verdict
            || decision.receipt.sequence != sequence
            || decision.receipt.events != events
        {
            return Err(format!(
                "cut outcome {decision:?} is {verdict:?} at slot {sequence} with {events} events"
            ));
        }
    }
    Ok(())
}

fn retry_decisions<N: Network>(
    leader: &mut Leader<N>,
    original: &[Transaction],
    shape: &Shape,
) -> Result<Vec<Decision>, String> {
    let mut decided = Vec::new();
    for chunk in original.chunks(4) {
        let retry = checked(leader.certify(Mode::Ordered, chunk))?;
        if retry.reused != vec![true; chunk.len()] {
            return Err(format!(
                "an exact retry allocated a second position: {retry:?}"
            ));
        }
        decided.extend(retry.outcomes);
    }
    if decided.len() != shape.len() {
        return Err(format!(
            "recovery returned {} decisions instead of {}",
            decided.len(),
            shape.len()
        ));
    }
    for (decision, (verdict, sequence, events)) in decided.iter().zip(shape.decisions()) {
        if decision.verdict != verdict
            || decision.receipt.sequence != sequence
            || decision.receipt.events != events
        {
            return Err(format!(
                "recovery decided {decision:?} instead of {verdict:?} at slot {sequence}"
            ));
        }
    }
    Ok(decided)
}

fn check_window_view<N: Network>(leader: &Leader<N>) -> Result<(), String> {
    let expected = [
        (1, Some((workload::BASE + 1, 200, "alpha".to_string()))),
        (3, Some((1, 100, "base-three".to_string()))),
        (4, Some((2, 110, "base-four".to_string()))),
        (5, Some((3, 120, "base-five".to_string()))),
    ];
    for (key, want) in expected {
        let seen = workload::point(leader, key)?;
        if seen != want {
            return Err(format!("key {key} shows {seen:?}, expected {want:?}"));
        }
    }
    Ok(())
}
