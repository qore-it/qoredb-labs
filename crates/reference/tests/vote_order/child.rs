//! Crash the publisher and voters, lose one directory, then elect a new term.

use super::{cluster, cluster::Cluster, workload};
use qoredb::quorum::{
    Batch, Boundary, Closure, Config, Failure, Leader, Mode, Network, Transaction, Verdict,
    WindowMode, live,
};
use qoredb_reference::checked;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// Votes are durable; no caller holds an outcome.
    Accepted,
    /// The caller holds the ACK; nothing was flushed.
    Acked,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Accepted => "after acceptance",
            Self::Acked => "after ACK",
        }
    }

    fn tag(self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Acked => "acked",
        }
    }
}

#[derive(Serialize, Deserialize)]
struct Spec {
    db: PathBuf,
    config: Config,
    mode: String,
    phase: Phase,
    term: u64,
    marker: PathBuf,
}

pub fn mode_name(mode: &WindowMode) -> &'static str {
    match mode {
        WindowMode::Direct => "direct",
        WindowMode::Ballot => "ballot",
        WindowMode::DirectDraft => "direct-draft",
        WindowMode::BallotDraft => "ballot-draft",
    }
}

fn named(name: &str) -> WindowMode {
    match name {
        "direct" => WindowMode::Direct,
        "ballot" => WindowMode::Ballot,
        "direct-draft" => WindowMode::DirectDraft,
        "ballot-draft" => WindowMode::BallotDraft,
        _ => panic!("unknown window mode {name}"),
    }
}

fn write_marker(path: &Path, text: &str) {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, text).expect("write marker");
    fs::File::open(&tmp)
        .and_then(|f| f.sync_all())
        .expect("sync marker");
    fs::rename(&tmp, path).expect("publish marker");
}

/// Eight fresh completed inputs at the installed cut.
pub fn fresh<N: Network>(leader: &Leader<N>) -> Vec<Transaction> {
    let mut txs = workload::fresh(leader, 900).expect("first fresh group");
    txs.extend(workload::fresh(leader, 904).expect("second fresh group"));
    txs
}

fn child_run(spec: &Spec) -> ! {
    let armed = Arc::new(AtomicBool::new(true));
    let hook: Option<cluster::Hook> = (spec.phase == Phase::Accepted).then(|| {
        let (marker, armed) = (spec.marker.clone(), armed.clone());
        Arc::new(move |seen: Boundary| {
            if seen != Boundary::Accepted || !armed.swap(false, Ordering::AcqRel) {
                return;
            }
            write_marker(&marker, r#"{"phase":"accepted"}"#);
            std::process::abort();
        }) as cluster::Hook
    });
    let cluster =
        Cluster::open(&spec.db, spec.config, None, hook).unwrap_or_else(|e| panic!("child: {e}"));
    let mut leader = cluster
        .elect(spec.config, spec.term)
        .unwrap_or_else(|e| panic!("child: {e}"));
    if leader.head().slot != workload::BASE {
        panic!("child: the installed prefix is missing");
    }
    cluster.flush().unwrap_or_else(|e| panic!("child: {e}"));
    let txs = fresh(&leader);
    let batch = checked(leader.certify_window_with(named(&spec.mode), &txs))
        .unwrap_or_else(|e| panic!("child: {e}"));
    let debt: Vec<u64> = cluster
        .closures()
        .unwrap_or_else(|e| panic!("child: {e}"))
        .iter()
        .map(|s| s.debt)
        .collect();
    let report = serde_json::json!({
        "phase": "acked",
        "head": leader.head().slot,
        "debt": debt,
        "batch": batch,
    });
    write_marker(&spec.marker, &report.to_string());
    std::process::abort();
}

pub fn run(spec: &Path) -> ! {
    let spec: Spec =
        serde_json::from_str(&fs::read_to_string(spec).expect("read spec")).expect("parse spec");
    child_run(&spec)
}

fn spawn(dir: &Path, spec: &Path) -> Result<Child, String> {
    let out = fs::File::create(dir.join("child.out")).map_err(|e| e.to_string())?;
    let err = fs::File::create(dir.join("child.err")).map_err(|e| e.to_string())?;
    Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args([
            "--exact",
            "vote_order::a_crashed_window_recovers_in_every_new_mode",
            "--nocapture",
        ])
        .env("VOTE_ORDER_CHILD", spec)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| e.to_string())
}

fn crashed(dir: &Path, child: &mut Child) -> Result<String, String> {
    let marker = dir.join("marker.json");
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.signal() != Some(6) {
                let err = fs::read_to_string(dir.join("child.err")).unwrap_or_default();
                return Err(format!("expected SIGABRT, got {status}: {}", err.trim()));
            }
            return fs::read_to_string(&marker).map_err(|e| format!("missing crash point: {e}"));
        }
        if start.elapsed() > Duration::from_secs(120) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the crashed child did not terminate".into());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

/// One generated history, one mode, one crash point, one lost voter directory.
pub fn cell(dir: &Path, mode: &WindowMode, phase: Phase) -> Result<(), String> {
    const LOST: u8 = 1;
    let dir = dir.join(format!("{}-{}", mode_name(mode), phase.tag()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = dir.join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3]))?;
    // The parent's originals are content-identical to the inputs the child rebuilds.
    let original = {
        let cluster = Cluster::open(&db, config, None, None)?;
        let mut leader = cluster.elect(config, 1)?;
        workload::base(&mut leader)?;
        cluster.flush()?;
        fresh(&leader)
    };
    let spec = Spec {
        db: db.clone(),
        config,
        mode: mode_name(mode).into(),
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
    let mut process = spawn(&dir, &spec_path)?;
    let report = crashed(&dir, &mut process)?;
    let report: serde_json::Value =
        serde_json::from_str(&report).map_err(|e| format!("the marker is not JSON: {e}"))?;
    fs::remove_dir_all(db.join(LOST.to_string()))
        .map_err(|e| format!("the lost voter directory: {e}"))?;
    verify(&db, config, phase, LOST, &report, &original)
}

/// The committed positions the crashed window accepted, in order.
pub fn expected(n: usize) -> workload::Expected {
    let mut expected = workload::committed_staged();
    for i in 0..n {
        let key = 10 + (i % 4) as u8;
        expected.push((
            workload::BASE + i as u64 + 1,
            900 + i as u64,
            vec![(key, 900 + (i % 4) as i64, format!("fresh-{key}"))],
        ));
    }
    expected
}

fn verify(
    db: &Path,
    config: Config,
    phase: Phase,
    lost: u8,
    report: &serde_json::Value,
    original: &[Transaction],
) -> Result<(), String> {
    let cluster = Cluster::open(db, config, Some(lost), None)?;
    if cluster.present() < 2 {
        return Err("fewer than two voter directories survived".into());
    }
    for snapshot in cluster.snapshots()? {
        if snapshot.head.slot != workload::BASE
            || snapshot.pending.as_ref().map(|p| p.slot) != Some(workload::BASE + 8)
        {
            return Err("expected a complete durable vote, not a learned prefix".into());
        }
    }
    let mut leader = cluster.elect(config, 3)?;
    let tip = workload::BASE + 8;
    if leader.head().slot != tip {
        return Err(format!(
            "the new term recovered slot {} instead of {tip}",
            leader.head().slot
        ));
    }
    for snapshot in cluster.snapshots()? {
        if snapshot.head.slot != tip || snapshot.pending.is_some() {
            return Err(format!(
                "member {} did not adopt the recovered run: {snapshot:?}",
                snapshot.member
            ));
        }
    }
    // The crash landed before any projection flush, so the run is still carried.
    for state in cluster.closures()? {
        if state.policy != Closure::Carry || (state.durable.slot, state.debt) != (workload::BASE, 8)
        {
            return Err(format!("a voter closure {state:?} lost the run"));
        }
    }
    workload::check_feed(&leader, tip, &expected(8))?;

    let acked: Option<Batch> = match phase {
        Phase::Accepted => {
            if report["phase"] != serde_json::json!("accepted") || report.get("batch").is_some() {
                return Err(format!(
                    "the child held an ACK instead of mid-vote: {report}"
                ));
            }
            None
        }
        Phase::Acked => {
            let batch: Batch = serde_json::from_value(report["batch"].clone())
                .map_err(|e| format!("the child did not report its ACKed batch: {e}"))?;
            if report["phase"] != serde_json::json!("acked")
                || report["head"].as_u64() != Some(tip)
                || report["debt"] != serde_json::json!([8, 8, 8])
            {
                return Err(format!(
                    "the ACKed run was flushed before the crash: {report}"
                ));
            }
            Some(batch)
        }
    };

    // Exact retries after the election claim no new position.
    let mut recovered = Vec::new();
    for chunk in original.chunks(4) {
        let retry = checked(leader.certify(Mode::Ordered, chunk))?;
        if retry.reused != vec![true; chunk.len()] {
            return Err("recovery allocated a second decision".into());
        }
        recovered.extend(retry.outcomes);
    }
    for (i, decision) in recovered.iter().enumerate() {
        if decision.verdict != Verdict::Committed
            || decision.receipt.sequence != workload::BASE + 1 + i as u64
            || decision.receipt.events != 1
        {
            return Err(format!("changed decision on retry: {decision:?}"));
        }
    }
    if acked.is_some_and(|batch| batch.outcomes != recovered) {
        return Err("the ACKed batch differs from the recovered decisions".into());
    }

    cluster.flush()?;
    let owed: Vec<_> = cluster
        .closures()?
        .into_iter()
        .filter(|s| s.debt != 0)
        .collect();
    if !owed.is_empty() {
        return Err(format!("the flush left debt behind: {owed:?}"));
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
