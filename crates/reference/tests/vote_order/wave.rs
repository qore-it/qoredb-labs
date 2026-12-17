//! Preinstalled wave sequence: real aborts at each release point and one lost voter.

mod fixture;
mod worker;

use super::{
    child::{crashed, launch},
    cluster::Cluster,
    workload,
};
use fixture::groups;
use qoredb::quorum::{
    Batch, Closure, Config, Decision, Failure, Leader, Mode, Network, Transaction, Verdict, live,
};
use qoredb_reference::checked;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

const BASE: u64 = workload::BASE;
const WIDTH: u64 = 8;
const LOST: u8 = 1;
const CHILD_TEST: &str = "vote_order::wave::preinstalled_waves_recover_across_every_crash_point";
const CHILD_ENV: &str = "VOTE_ORDER_WAVE_CHILD";

static G1_VERDICTS: [Verdict; 8] = [
    Verdict::Committed,
    Verdict::Committed,
    Verdict::Exists,
    Verdict::ReadOnly,
    Verdict::Conflict,
    Verdict::Exists,
    Verdict::Committed,
    Verdict::ReadOnly,
];
static G1_EVENTS: [u16; 8] = [1, 1, 0, 0, 0, 0, 1, 0];
static G2_VERDICTS: [Verdict; 8] = [
    Verdict::Conflict,
    Verdict::Exists,
    Verdict::ReadOnly,
    Verdict::Conflict,
    Verdict::Committed,
    Verdict::Exists,
    Verdict::Committed,
    Verdict::ReadOnly,
];
static G2_EVENTS: [u16; 8] = [0, 0, 0, 0, 1, 0, 1, 0];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum WavePhase {
    Prepare,
    AckOne,
    AcceptTwo,
    AckTwo,
    Flush,
}

impl WavePhase {
    fn name(self) -> &'static str {
        match self {
            Self::Prepare => "before releasing first prepared window",
            Self::AckOne => "after first ACK with second prepared",
            Self::AcceptTwo => "after second acceptance",
            Self::AckTwo => "after second ACK",
            Self::Flush => "after last proof flush",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Prepare => "prepare",
            Self::AckOne => "ack-one",
            Self::AcceptTwo => "accept-two",
            Self::AckTwo => "ack-two",
            Self::Flush => "flush",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct WaveSpec {
    db: PathBuf,
    config: Config,
    phase: WavePhase,
    term: u64,
    marker: PathBuf,
}

fn expected(group: usize) -> (&'static [Verdict], &'static [u16], u64) {
    match group {
        0 => (&G1_VERDICTS, &G1_EVENTS, 0),
        1 => (&G2_VERDICTS, &G2_EVENTS, WIDTH),
        _ => panic!("unknown group"),
    }
}

fn check_decision(decision: &Decision, group: usize, index: usize) -> Result<(), String> {
    let (verdicts, events, offset) = expected(group);
    let verdict = verdicts[index];
    let sequence = BASE + offset + 1 + index as u64;
    let count = events[index];
    if decision.verdict != verdict
        || decision.receipt.sequence != sequence
        || decision.receipt.events != count
    {
        return Err(format!(
            "group {group} decision {decision:?} is not {verdict:?} at slot {sequence} with {count} events"
        ));
    }
    Ok(())
}

fn check_batch(batch: &Batch, group: usize, reused: bool) -> Result<(), String> {
    if batch.reused != vec![reused; 8] {
        return Err(format!(
            "a {} batch has reused {:?}",
            if reused { "recovered" } else { "fresh" },
            batch.reused
        ));
    }
    if batch.outcomes.len() != 8 {
        return Err(format!(
            "group {group} returned {} outcomes instead of 8",
            batch.outcomes.len()
        ));
    }
    for (i, decision) in batch.outcomes.iter().enumerate() {
        check_decision(decision, group, i)?;
    }
    Ok(())
}

fn retry_group<N: Network>(
    leader: &mut Leader<N>,
    txs: &[Transaction],
    group: usize,
) -> Result<Vec<Decision>, String> {
    let mut recovered = Vec::with_capacity(txs.len());
    for (chunk_index, chunk) in txs.chunks(4).enumerate() {
        let batch = checked(leader.certify(Mode::Ordered, chunk))?;
        if batch.reused != vec![true; chunk.len()] {
            return Err(format!(
                "a group {group} retry allocated a second position: {batch:?}"
            ));
        }
        for (i, decision) in batch.outcomes.iter().enumerate() {
            check_decision(decision, group, chunk_index * 4 + i)?;
        }
        recovered.extend(batch.outcomes);
    }
    if recovered.len() != txs.len() {
        return Err(format!(
            "group {group} recovered {} decisions instead of {}",
            recovered.len(),
            txs.len()
        ));
    }
    Ok(recovered)
}

fn feed(groups: usize) -> workload::Expected {
    let mut expected = workload::committed_staged();
    if groups >= 1 {
        expected.push((BASE + 1, 100, vec![(10, 200, "w1-a".to_string())]));
        expected.push((BASE + 2, 101, vec![(11, 210, "w1-b".to_string())]));
        expected.push((BASE + 7, 106, vec![(12, 220, "w1-c".to_string())]));
    }
    if groups >= 2 {
        expected.push((BASE + 13, 114, vec![(14, 320, "w2-e".to_string())]));
        expected.push((BASE + 15, 116, vec![(15, 330, "w2-g".to_string())]));
    }
    expected
}

fn check_view<N: Network>(leader: &Leader<N>, groups: usize) -> Result<(), String> {
    let head = BASE + groups as u64 * WIDTH;
    workload::check_feed(leader, head, &feed(groups))?;
    let mut want = vec![
        (3, Some((1, 100, "base-three".to_string()))),
        (4, Some((2, 110, "base-four".to_string()))),
        (5, Some((3, 120, "base-five".to_string()))),
        (9, Some((4, 130, "base-nine".to_string()))),
    ];
    if groups >= 1 {
        want.extend([
            (10, Some((BASE + 1, 200, "w1-a".to_string()))),
            (11, Some((BASE + 2, 210, "w1-b".to_string()))),
            (12, Some((BASE + 7, 220, "w1-c".to_string()))),
        ]);
    } else {
        want.extend([(10, None), (11, None), (12, None)]);
    }
    if groups >= 2 {
        want.extend([
            (14, Some((BASE + 13, 320, "w2-e".to_string()))),
            (15, Some((BASE + 15, 330, "w2-g".to_string()))),
        ]);
    } else {
        want.extend([(14, None), (15, None)]);
    }
    for (key, expected) in want {
        let got = workload::point(leader, key)?;
        if got != expected {
            return Err(format!("key {key} shows {got:?}, expected {expected:?}"));
        }
    }
    Ok(())
}

fn check_closures(cluster: &Cluster, durable: u64, debt: u64) -> Result<(), String> {
    let states = cluster.closures()?;
    if states.len() < 2 {
        return Err(format!("only {} voter closures survived", states.len()));
    }
    for state in states {
        if state.policy != Closure::Carry || (state.durable.slot, state.debt) != (durable, debt) {
            return Err(format!(
                "closure {state:?} is not Carry durable {durable} debt {debt}"
            ));
        }
    }
    Ok(())
}

fn check_snapshots(cluster: &Cluster, head: u64, pending: Option<u64>) -> Result<(), String> {
    let snapshots = cluster.snapshots()?;
    if snapshots.len() < 2 {
        return Err(format!("only {} voter snapshots survived", snapshots.len()));
    }
    for snapshot in snapshots {
        let got = snapshot.pending.as_ref().map(|p| p.slot);
        if snapshot.head.slot != head || got != pending {
            return Err(format!(
                "member {} stopped at head {} pending {got:?}, expected head {head} pending {pending:?}",
                snapshot.member, snapshot.head.slot
            ));
        }
        if snapshot.work.replayed != 0 {
            return Err(format!(
                "member {} replayed {} catalog records",
                snapshot.member, snapshot.work.replayed
            ));
        }
    }
    Ok(())
}

fn check_report(phase: WavePhase, report: &Value) -> Result<Vec<Batch>, String> {
    if phase == WavePhase::AcceptTwo {
        if report["phase"] != json!("accept-two")
            || report.get("batch").is_some()
            || report.get("batches").is_some()
        {
            return Err(format!(
                "the acceptance crash was not mid-second-vote: {report}"
            ));
        }
        return Ok(Vec::new());
    }
    let (want_head, want_debt) = match phase {
        WavePhase::Prepare => (BASE, 0),
        WavePhase::AckOne => (BASE + WIDTH, WIDTH),
        WavePhase::AckTwo => (BASE + 2 * WIDTH, WIDTH),
        WavePhase::Flush => (BASE + 2 * WIDTH, 0),
        WavePhase::AcceptTwo => unreachable!(),
    };
    let want_pending: Value = json!(vec![None::<u64>; 3]);
    if report["phase"] != json!(phase.tag())
        || report["head"].as_u64() != Some(want_head)
        || report["debt"] != json!([want_debt, want_debt, want_debt])
        || report["pending"] != want_pending
        || report["replayed"] != json!([0, 0, 0])
    {
        return Err(format!(
            "the child stopped outside the expected wave state: {report}"
        ));
    }
    let batches = if phase == WavePhase::AckOne {
        let batch: Batch = serde_json::from_value(report["batch"].clone())
            .map_err(|e| format!("the child did not report its first batch: {e}"))?;
        vec![batch]
    } else if phase == WavePhase::AckTwo || phase == WavePhase::Flush {
        let batches: Vec<Batch> = serde_json::from_value(report["batches"].clone())
            .map_err(|e| format!("the child did not report both batches: {e}"))?;
        if batches.len() != 2 {
            return Err(format!(
                "the child reported {} batches instead of two",
                batches.len()
            ));
        }
        batches
    } else {
        if report.get("batch").is_some() || report.get("batches").is_some() {
            return Err(format!("a prepare-only crash reported an ACK: {report}"));
        }
        Vec::new()
    };
    for (group, batch) in batches.iter().enumerate() {
        check_batch(batch, group, false)?;
    }
    Ok(batches)
}

fn verify(
    spec: &WaveSpec,
    report: &Value,
    original: &(Vec<Transaction>, Vec<Transaction>),
) -> Result<(), String> {
    let phase = spec.phase;
    let config = spec.config;
    let batches = check_report(phase, report)?;
    let cluster = Cluster::open(&spec.db, config, Some(LOST), None)?;
    if cluster.present() < 2 {
        return Err("fewer than two voter directories survived".into());
    }
    let (before_head, before_pending) = match phase {
        WavePhase::Prepare => (BASE, None),
        WavePhase::AckOne => (BASE, Some(BASE + WIDTH)),
        WavePhase::AcceptTwo | WavePhase::AckTwo => (BASE + WIDTH, Some(BASE + 2 * WIDTH)),
        WavePhase::Flush => (BASE + 2 * WIDTH, None),
    };
    check_snapshots(&cluster, before_head, before_pending)?;
    check_closures(&cluster, before_head, 0)?;

    let mut leader = cluster.elect(config, 3)?;
    let (recovered, closure_durable, closure_debt, groups) = match phase {
        WavePhase::Prepare => (BASE, BASE, 0, 0usize),
        WavePhase::AckOne => (BASE + WIDTH, BASE, WIDTH, 1),
        WavePhase::AcceptTwo | WavePhase::AckTwo => (BASE + 2 * WIDTH, BASE + WIDTH, WIDTH, 2),
        WavePhase::Flush => (BASE + 2 * WIDTH, BASE + 2 * WIDTH, 0, 2),
    };
    if leader.head().slot != recovered {
        return Err(format!(
            "the new term recovered slot {} instead of {recovered}",
            leader.head().slot
        ));
    }
    check_snapshots(&cluster, recovered, None)?;
    check_closures(&cluster, closure_durable, closure_debt)?;
    check_view(&leader, groups)?;

    let mut recovered_outcomes = Vec::new();
    if groups >= 1 {
        recovered_outcomes.extend(retry_group(&mut leader, &original.0, 0)?);
    }
    if groups >= 2 {
        recovered_outcomes.extend(retry_group(&mut leader, &original.1, 1)?);
    }
    if leader.head().slot != recovered {
        return Err(format!(
            "an exact retry moved the head from {recovered} to {}",
            leader.head().slot
        ));
    }
    let acked: Vec<Decision> = batches.into_iter().flat_map(|b| b.outcomes).collect();
    if !acked.is_empty() && acked != recovered_outcomes {
        return Err("the ACKed wave batches differ from the recovered decisions".into());
    }

    cluster.flush()?;
    check_closures(&cluster, recovered, 0)?;
    check_snapshots(&cluster, recovered, None)?;
    check_view(&leader, groups)?;
    workload::check_fresh(&mut leader, 950)?;
    let fresh_head = recovered + 4;
    if leader.head().slot != fresh_head {
        return Err(format!(
            "fresh work ended at slot {} instead of {fresh_head}",
            leader.head().slot
        ));
    }
    drop(leader);
    drop(cluster);

    let reopened = Cluster::open(&spec.db, config, Some(LOST), None)?;
    let next = reopened.elect(config, 4)?;
    if next.head().slot != fresh_head {
        return Err(format!(
            "the reopened term recovered slot {} instead of {fresh_head}",
            next.head().slot
        ));
    }
    check_snapshots(&reopened, fresh_head, None)?;
    for (i, key) in (10u8..14).enumerate() {
        let want = Some((
            recovered + 1 + i as u64,
            900 + i as i64,
            format!("fresh-{key}"),
        ));
        let got = workload::point(&next, key)?;
        if got != want {
            return Err(format!("fresh key {key} shows {got:?}, expected {want:?}"));
        }
    }
    let keep = (0..3u8).find(|m| *m != LOST).ok_or("no surviving member")?;
    reopened.isolate(0b111 & !(1 << keep));
    match Leader::elect(config, 5, &reopened) {
        Err(Failure::NoQuorum) => Ok(()),
        Err(e) => Err(format!("a missing majority did not fail closed: {e:?}")),
        Ok(_) => Err("a second lost voter granted authority".into()),
    }
}

fn cell(dir: &Path, phase: WavePhase) -> Result<(), String> {
    let dir = dir.join(phase.tag());
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = dir.join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3]))?;
    let original = {
        let cluster = Cluster::open(&db, config, None, None)?;
        let mut leader = cluster.elect(config, 1)?;
        workload::base(&mut leader)?;
        cluster.flush()?;
        groups(&leader)?
    };
    let spec = WaveSpec {
        db: db.clone(),
        config,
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
    let text = crashed(&dir, &mut process)?;
    let report: Value =
        serde_json::from_str(&text).map_err(|e| format!("the marker is not JSON: {e}"))?;
    fs::remove_dir_all(db.join(LOST.to_string()))
        .map_err(|e| format!("the lost voter directory: {e}"))?;
    verify(&spec, &report, &original)
}

#[test]
fn preinstalled_waves_recover_across_every_crash_point() {
    if let Some(spec) = std::env::var_os(CHILD_ENV) {
        worker::run(Path::new(&spec));
    }
    let temp = tempfile::tempdir().unwrap();
    let mut failures = Vec::new();
    for phase in [
        WavePhase::Prepare,
        WavePhase::AckOne,
        WavePhase::AcceptTwo,
        WavePhase::AckTwo,
        WavePhase::Flush,
    ] {
        if let Err(e) = cell(temp.path(), phase) {
            failures.push(format!("{}: {e}", phase.name()));
        }
    }
    assert!(
        failures.is_empty(),
        "{} of 5 wave crash cells failed: {}",
        failures.len(),
        failures.join("; ")
    );
}
