//! Crash the publisher and voters, lose one directory, then elect a new term.

pub(super) use super::spec::expected;
use super::{
    cluster,
    cluster::Cluster,
    recheck,
    spec::{Check, Phase, Shape},
    workload,
};
use qoredb::quorum::{
    Batch, Boundary, Closure, Config, Failure, Leader, Mode, Network, Transaction, ValidationWork,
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

const WINDOW_CHILD: &str = "vote_order::a_crashed_window_recovers_in_every_new_mode";
const RECHECK_CHILD: &str = "vote_order::recheck::prechecked_windows_recover_across_recheck_modes";

#[derive(Serialize, Deserialize)]
struct Spec {
    db: PathBuf,
    config: Config,
    #[serde(default)]
    mode: String,
    #[serde(default)]
    recheck: Option<Check>,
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

pub(super) fn write_marker(path: &Path, text: &str) {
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
    let txs = if spec.recheck.is_some() {
        recheck::window(&leader).unwrap_or_else(|e| panic!("child: {e}"))
    } else {
        fresh(&leader)
    };

    if spec.phase == Phase::Prechecked {
        let check = spec
            .recheck
            .unwrap_or_else(|| panic!("child: a precheck crash needs a recheck mode"));
        if check == Check::Full {
            panic!("child: Full revalidates at the vote, so it has no precheck to stop after");
        }
        let work = checked(leader.precheck_window(&txs)).unwrap_or_else(|e| panic!("child: {e}"));
        report(
            spec,
            &cluster,
            &leader,
            serde_json::json!({"phase": "prechecked", "work": work}),
        );
    }

    let batch = match spec.recheck {
        Some(check) => {
            if check != Check::Full {
                checked(leader.precheck_window(&txs)).unwrap_or_else(|e| panic!("child: {e}"));
            }
            checked(leader.certify_prechecked(check, &txs))
        }
        None => checked(leader.certify_window_with(named(&spec.mode), &txs)),
    }
    .unwrap_or_else(|e| panic!("child: {e}"));
    report(
        spec,
        &cluster,
        &leader,
        serde_json::json!({"phase": "acked", "batch": batch}),
    );
}

fn report(
    spec: &Spec,
    cluster: &Cluster,
    leader: &Leader<&Cluster>,
    mut report: serde_json::Value,
) -> ! {
    let debt: Vec<u64> = cluster
        .closures()
        .unwrap_or_else(|e| panic!("child: {e}"))
        .iter()
        .map(|s| s.debt)
        .collect();
    let votes: Vec<u64> = cluster
        .snapshots()
        .unwrap_or_else(|e| panic!("child: {e}"))
        .iter()
        .map(|s| s.work.votes)
        .collect();
    report["head"] = serde_json::json!(leader.head().slot);
    report["debt"] = serde_json::json!(debt);
    report["votes"] = serde_json::json!(votes);
    write_marker(&spec.marker, &report.to_string());
    std::process::abort();
}

pub fn run(spec: &Path) -> ! {
    let spec: Spec =
        serde_json::from_str(&fs::read_to_string(spec).expect("read spec")).expect("parse spec");
    child_run(&spec)
}

fn spawn(dir: &Path, spec: &Path, check: Option<Check>) -> Result<Child, String> {
    let (entry, key) = match check {
        Some(_) => (RECHECK_CHILD, "VOTE_PRECHECK_CHILD"),
        None => (WINDOW_CHILD, "VOTE_ORDER_CHILD"),
    };
    launch(dir, spec, entry, key)
}

pub(super) fn launch(dir: &Path, spec: &Path, entry: &str, key: &str) -> Result<Child, String> {
    let out = fs::File::create(dir.join("child.out")).map_err(|e| e.to_string())?;
    let err = fs::File::create(dir.join("child.err")).map_err(|e| e.to_string())?;
    Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["--exact", entry, "--nocapture"])
        .env(key, spec)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| e.to_string())
}

pub(super) fn crashed(dir: &Path, child: &mut Child) -> Result<String, String> {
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

/// One generated history, one window mode, one crash point, one lost voter directory.
pub fn cell(dir: &Path, mode: &WindowMode, phase: Phase) -> Result<(), String> {
    run_cell(dir, phase, Some(*mode), None)
}

/// One generated history, one incremental recheck mode, one crash point, one lost directory.
pub fn cell_recheck(dir: &Path, check: Check, phase: Phase) -> Result<(), String> {
    run_cell(dir, phase, None, Some(check))
}

fn run_cell(
    dir: &Path,
    phase: Phase,
    mode: Option<WindowMode>,
    check: Option<Check>,
) -> Result<(), String> {
    const LOST: u8 = 1;
    if phase == Phase::Prechecked && !matches!(check, Some(Check::Probe | Check::Delta)) {
        return Err("expected a precheck before the vote".into());
    }
    let name = match (mode, check) {
        (Some(mode), None) => format!("{}-{}", mode_name(&mode), phase.tag()),
        (None, Some(check)) => format!("recheck-{check:?}-{}", phase.tag()),
        _ => return Err("a crash cell names one window or recheck mode".into()),
    };
    let dir = dir.join(name);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = dir.join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3]))?;
    // The parent's originals are content-identical to the inputs the child rebuilds.
    let (original, shape) = {
        let cluster = Cluster::open(&db, config, None, None)?;
        let mut leader = cluster.elect(config, 1)?;
        workload::base(&mut leader)?;
        cluster.flush()?;
        match check {
            Some(_) => (recheck::window(&leader)?, recheck::shape()),
            None => (fresh(&leader), Shape::puts()),
        }
    };
    let spec = Spec {
        db: db.clone(),
        config,
        mode: mode.map(|m| mode_name(&m).to_string()).unwrap_or_default(),
        recheck: check,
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
    let mut process = spawn(&dir, &spec_path, check)?;
    let report = crashed(&dir, &mut process)?;
    let report: serde_json::Value =
        serde_json::from_str(&report).map_err(|e| format!("the marker is not JSON: {e}"))?;
    fs::remove_dir_all(db.join(LOST.to_string()))
        .map_err(|e| format!("the lost voter directory: {e}"))?;
    verify(&spec, LOST, &report, &original, &shape)
}

fn verify(
    spec: &Spec,
    lost: u8,
    report: &serde_json::Value,
    original: &[Transaction],
    shape: &Shape,
) -> Result<(), String> {
    let (config, phase) = (spec.config, spec.phase);
    let cluster = Cluster::open(&spec.db, config, Some(lost), None)?;
    if cluster.present() < 2 {
        return Err("fewer than two voter directories survived".into());
    }
    let tip = shape.tip();
    let width = shape.len() as u64;
    for snapshot in cluster.snapshots()? {
        let pending = phase.durable().then_some(tip);
        if snapshot.head.slot != workload::BASE
            || snapshot.pending.as_ref().map(|p| p.slot) != pending
        {
            return Err(format!(
                "member {} did not stop mid-window: {snapshot:?}",
                snapshot.member
            ));
        }
    }
    let mut leader = cluster.elect(config, 3)?;
    let recovered = if phase.durable() { tip } else { workload::BASE };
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
    // The crash landed before any projection flush, so a durable run is still carried.
    let carried = if phase.durable() {
        (workload::BASE, width)
    } else {
        (workload::BASE, 0)
    };
    for state in cluster.closures()? {
        if state.policy != Closure::Carry || (state.durable.slot, state.debt) != carried {
            return Err(format!(
                "a voter closure {state:?} is not the expected {:?} state",
                phase.name()
            ));
        }
    }
    if !phase.durable() {
        // A precheck decided nothing: the feed still holds only the installed prefix.
        workload::check_feed(&leader, workload::BASE, &workload::committed_staged())?;
    }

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
                || report["debt"] != serde_json::json!([width, width, width])
                || report["votes"] != serde_json::json!([width, width, width])
            {
                return Err(format!(
                    "the ACKed run was flushed before the crash: {report}"
                ));
            }
            Some(batch)
        }
        Phase::Prechecked => {
            let work: ValidationWork = serde_json::from_value(report["work"].clone())
                .map_err(|e| format!("the child did not report its precheck: {e}"))?;
            if report["phase"] != serde_json::json!("prechecked")
                || report["head"].as_u64() != Some(workload::BASE)
                || report["debt"] != serde_json::json!([0, 0, 0])
                || report["votes"] != serde_json::json!([0, 0, 0])
                || report.get("batch").is_some()
                || work.probes == 0
            {
                return Err(format!(
                    "the precheck was not a plain read-only stop: {report}"
                ));
            }
            None
        }
    };

    let expect_reused = phase.durable();
    let mut decided = Vec::new();
    for chunk in original.chunks(4) {
        let batch = match (phase.durable(), spec.recheck) {
            (true, _) => checked(leader.certify(Mode::Ordered, chunk))?,
            (false, Some(check)) => {
                checked(leader.precheck_window(chunk))?;
                checked(leader.certify_prechecked(check, chunk))?
            }
            (false, None) => return Err("a precheck crash without a recheck mode".into()),
        };
        if batch.reused != vec![expect_reused; chunk.len()] {
            return Err(format!(
                "{} decided twice: {batch:?}",
                if expect_reused {
                    "recovery"
                } else {
                    "an unreserved input"
                }
            ));
        }
        decided.extend(batch.outcomes);
    }
    if decided.len() != shape.len() {
        return Err(format!(
            "the recovery returned {} decisions instead of {}",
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
                "the recovery decided {decision:?} instead of {verdict:?} at slot {sequence}"
            ));
        }
    }
    if acked.is_some_and(|batch| batch.outcomes != decided) {
        return Err("the ACKed batch differs from the recovered decisions".into());
    }
    workload::check_feed(&leader, tip, &shape.feed)?;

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
