//! One child owns the publisher and voters. Directory loss is a separate fault.

use super::{cluster, cluster::Cluster, workload};
use qoredb::quorum::{Batch, Boundary, Config, Failure, Leader, Mode, Transaction, live};
use qoredb_reference::checked;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::process::ExitStatusExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// Private staging is durable; the head and the feed never moved.
    Staged,
    /// A majority accepted the ordered run; no caller holds an outcome.
    Accepted,
    /// The caller holds the ACK; no deferred publication was flushed.
    Acked,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Staged => "staged",
            Self::Accepted => "accepted",
            Self::Acked => "acked",
        }
    }

    /// The head that a correct new term must recover.
    pub fn tip(self) -> u64 {
        match self {
            Self::Staged => workload::BASE,
            Self::Accepted | Self::Acked => workload::TIP,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Crash {
    Abort,
    Kill,
}

impl Crash {
    fn signal(self) -> i32 {
        match self {
            Self::Abort => 6,
            Self::Kill => 9,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Spec {
    db: PathBuf,
    config: Config,
    term: u64,
    phase: Phase,
    crash: Crash,
    marker: PathBuf,
}

fn write_marker(path: &Path, value: &Value) {
    let tmp = path.with_extension("tmp");
    let mut file = fs::File::create(&tmp).expect("create marker");
    file.write_all(value.to_string().as_bytes())
        .expect("write marker");
    file.sync_all().expect("sync marker");
    drop(file);
    fs::rename(&tmp, path).expect("publish marker");
}

/// Stop without unwinding, destructors or a publication flush.
fn stop(crash: Crash, marker: &Path, value: Value) -> ! {
    write_marker(marker, &value);
    match crash {
        Crash::Abort => std::process::abort(),
        Crash::Kill => loop {
            std::thread::park();
        },
    }
}

fn hook_for(spec: &Spec, armed: Arc<AtomicBool>, head: Arc<AtomicU64>) -> cluster::Hook {
    let marker = spec.marker.clone();
    let (phase, crash) = (spec.phase, spec.crash);
    Arc::new(move |seen: Boundary| {
        if seen != Boundary::Accepted || !armed.load(Ordering::Acquire) {
            return;
        }
        armed.store(false, Ordering::Release);
        let report = json!({
            "phase": phase,
            "head": head.load(Ordering::Acquire),
            "tip": workload::TIP,
        });
        stop(crash, &marker, report);
    })
}

fn child_run(spec: &Spec) -> Result<(), String> {
    let armed = Arc::new(AtomicBool::new(false));
    let head = Arc::new(AtomicU64::new(0));
    let hook =
        matches!(spec.phase, Phase::Accepted).then(|| hook_for(spec, armed.clone(), head.clone()));
    let cluster = Cluster::open(&spec.db, spec.config, None, hook)?;
    let mut leader = cluster.elect(spec.config, spec.term)?;
    if leader.head().slot != workload::BASE {
        return Err("the child did not open the installed prefix".into());
    }
    let (a, b) = workload::groups(&leader)?;
    let group_a = checked(leader.stage_intents(&a))?;
    let group_b = checked(leader.stage_intents(&b))?;
    workload::check_staged_view(&leader)?;
    if matches!(spec.phase, Phase::Staged) {
        let report = json!({
            "phase": spec.phase,
            "head": workload::BASE,
            "staged": [a.len(), b.len()],
        });
        stop(spec.crash, &spec.marker, report);
    }
    let receipt = workload::unrelated(&mut leader)?;
    if receipt.sequence != workload::UNRELATED {
        return Err("the unrelated writer missed its slot".into());
    }
    head.store(leader.head().slot, Ordering::Release);
    armed.store(true, Ordering::Release);
    let batch = checked(leader.order_intents(&[&group_a, &group_b]))?;
    armed.store(false, Ordering::Release);
    workload::check_batch(&batch, workload::TIP)?;
    workload::check_ordered_view(&leader)?;
    // The ACK is public while its proof is still only deferred.
    for state in cluster.closures()? {
        if (state.durable.slot, state.debt) != (workload::UNRELATED, 7) {
            return Err(format!("the ACKed run was already published: {state:?}"));
        }
    }
    let report = json!({
        "phase": spec.phase,
        "head": workload::UNRELATED,
        "tip": workload::TIP,
        "batch": batch,
    });
    stop(spec.crash, &spec.marker, report);
}

pub fn child(spec: &Path) {
    let spec: Spec =
        serde_json::from_str(&fs::read_to_string(spec).expect("read spec")).expect("parse spec");
    child_run(&spec).unwrap_or_else(|e| panic!("late-order child {}: {e}", spec.phase.name()));
    panic!(
        "late-order child {} reached no crash point",
        spec.phase.name()
    );
}

fn spawn(dir: &Path, spec: &Path) -> Result<Child, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let out = fs::File::create(dir.join("child.out")).map_err(|e| e.to_string())?;
    let err = fs::File::create(dir.join("child.err")).map_err(|e| e.to_string())?;
    Command::new(exe)
        .args([
            "--exact",
            "stage_crash_leaves_the_head_and_the_feed_unchanged",
            "--nocapture",
        ])
        .env("LATE_ORDER_CHILD", spec)
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .spawn()
        .map_err(|e| e.to_string())
}

fn log(dir: &Path) -> String {
    let err = fs::read_to_string(dir.join("child.err")).unwrap_or_default();
    let out = fs::read_to_string(dir.join("child.out")).unwrap_or_default();
    format!("stderr: {} stdout: {}", err.trim(), out.trim())
}

fn wait_marker(path: &Path, child: &mut Child, limit: Duration) -> Result<String, String> {
    let start = Instant::now();
    loop {
        if let Ok(text) = fs::read_to_string(path)
            && !text.trim().is_empty()
        {
            return Ok(text);
        }
        let exited = child.try_wait().map_err(|e| e.to_string())?;
        if let Some(status) = exited {
            if let Ok(text) = fs::read_to_string(path)
                && !text.trim().is_empty()
            {
                return Ok(text);
            }
            return Err(format!("the child exited at {status} without a marker"));
        }
        if start.elapsed() > limit {
            return Err(format!("the child reached no crash point within {limit:?}"));
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn finish(child: &mut Child, crash: Crash) -> Result<(), String> {
    if crash == Crash::Kill {
        let _ = child.kill();
    }
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if status.signal() != Some(crash.signal()) {
                return Err(format!(
                    "the child ended as {status}, expected signal {}",
                    crash.signal()
                ));
            }
            return Ok(());
        }
        if start.elapsed() > Duration::from_secs(30) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("the crashed child did not terminate".into());
        }
        std::thread::sleep(Duration::from_millis(4));
    }
}

fn recover(cluster: &Cluster, config: Config, phase: Phase) -> Result<Leader<&Cluster>, String> {
    let tip = phase.tip();
    if cluster.present() < 2 {
        return Err("fewer than two voter directories survived".into());
    }
    let mut held = 0;
    for snapshot in cluster.snapshots()? {
        if matches!(phase, Phase::Staged) {
            // A staged-only crash holds no ballot: the head never moved.
            if snapshot.head.slot != tip {
                return Err(format!(
                    "member {} moved to slot {} after private staging",
                    snapshot.member, snapshot.head.slot
                ));
            }
            if snapshot.pending.is_some() {
                return Err(format!(
                    "member {} holds an accepted ballot for unselected work",
                    snapshot.member
                ));
            }
            continue;
        }
        if snapshot.head.slot != workload::UNRELATED {
            return Err(format!(
                "member {} is durable at slot {} but the ordered run was not installed",
                snapshot.member, snapshot.head.slot
            ));
        }
        if let Some(pending) = snapshot.pending {
            // A surviving voter may hold the whole accepted run, never a prefix.
            if pending.slot != tip {
                return Err(format!(
                    "member {} durably accepted a run ending at slot {} instead of {tip}",
                    snapshot.member, pending.slot
                ));
            }
            held += 1;
        }
    }
    if !matches!(phase, Phase::Staged) && held == 0 {
        return Err("no surviving voter held the accepted ordered run".into());
    }
    cluster.elect(config, 3)
}

fn check_closure(cluster: &Cluster, head: u64, debt: Option<u64>) -> Result<(), String> {
    for state in cluster.closures()? {
        if state.durable.slot + state.debt != head {
            return Err(format!(
                "member closure {state:?} does not cover slot {head}"
            ));
        }
        if state.debt > 8 {
            return Err(format!(
                "member closure {state:?} exceeds eight deferred positions"
            ));
        }
        if let Some(want) = debt
            && state.debt != want
        {
            return Err(format!(
                "member closure {state:?} carries {want} deferred positions"
            ));
        }
        if state.policy != qoredb::quorum::Closure::Carry {
            return Err("a recovered voter abandoned the carried closure".into());
        }
    }
    Ok(())
}

fn verify(
    db: &Path,
    config: Config,
    phase: Phase,
    lost: Option<u8>,
    report: &Value,
    original: &[Transaction],
) -> Result<(), String> {
    let tip = phase.tip();
    let cluster = Cluster::open(db, config, lost, None)?;
    let mut leader = {
        let leader = recover(&cluster, config, phase)?;
        if leader.head().slot != tip {
            return Err(format!(
                "the new term recovered slot {} instead of {tip}",
                leader.head().slot
            ));
        }
        leader
    };
    // A staged-only crash leaves nothing deferred; an ordered run is still deferred.
    let debt = match phase {
        Phase::Staged => 0,
        Phase::Accepted | Phase::Acked => 7,
    };
    check_closure(&cluster, leader.head().slot, Some(debt))?;
    for snapshot in cluster.snapshots()? {
        if snapshot.head.slot != tip || snapshot.pending.is_some() {
            return Err(format!(
                "member {} did not adopt the recovered run in the new term: {snapshot:?}",
                snapshot.member
            ));
        }
    }
    if report["phase"] != json!(phase) {
        return Err(format!("the child reported another phase: {report}"));
    }
    match phase {
        Phase::Staged => {
            if report["staged"] != json!([4, 3]) {
                return Err(format!(
                    "the staged child did not report two complete groups: {report}"
                ));
            }
            workload::check_staged_view(&leader)?;
            workload::check_feed(&leader, workload::BASE, &workload::committed_staged())?;
            workload::absent_ids(&leader)?;
            let receipt = workload::unrelated(&mut leader)?;
            if receipt.sequence != workload::BASE + 1 {
                return Err("an unrelated writer could not follow the staged-only crash".into());
            }
        }
        Phase::Accepted | Phase::Acked => {
            workload::check_ordered_view(&leader)?;
            workload::check_feed(&leader, tip, &workload::committed_ordered())?;
            let mut recovered = Vec::new();
            for chunk in original.chunks(4) {
                let answers = checked(leader.certify(Mode::Ordered, chunk))?;
                if answers.reused != vec![true; chunk.len()] {
                    return Err("recovery allocated a second decision".into());
                }
                recovered.extend(answers.outcomes);
            }
            for (i, decision) in recovered.iter().enumerate() {
                if decision.verdict != workload::VERDICTS[i]
                    || decision.receipt.sequence != workload::UNRELATED + 1 + i as u64
                    || decision.receipt.events != workload::EVENTS[i]
                {
                    return Err("changed decision on retry after election".into());
                }
            }
            if matches!(phase, Phase::Acked) {
                let batch: Batch = serde_json::from_value(report["batch"].clone())
                    .map_err(|e| format!("the child did not report its ACKed batch: {e}"))?;
                workload::check_batch(&batch, tip)?;
                if report["tip"].as_u64() != Some(tip) || batch.outcomes != recovered {
                    return Err(format!("the ACKed batch reported another tip: {report}"));
                }
            } else {
                // The acceptance crash must land inside the ordered turn, not after its ACK.
                if report.get("batch").is_some() {
                    return Err(format!(
                        "the acceptance child held an ACK instead of crashing mid-turn: {report}"
                    ));
                }
                if report["head"].as_u64() != Some(workload::UNRELATED)
                    || report["tip"].as_u64() != Some(tip)
                {
                    return Err(format!(
                        "the accepted child reported another pre-order head: {report}"
                    ));
                }
            }
        }
    }
    cluster.flush()?;
    check_closure(&cluster, leader.head().slot, Some(0))?;
    workload::check_fresh(&mut leader, 700)?;
    cluster.isolate(if lost == Some(0) { 0b101 } else { 0b110 });
    match Leader::elect(config, 4, &cluster) {
        Err(Failure::NoQuorum) => {}
        Err(e) => return Err(format!("a missing majority did not fail closed: {e:?}")),
        Ok(_) => return Err("a single-copy election granted authority".into()),
    }
    Ok(())
}

/// One generated history, one crash point, one lost voter directory.
pub fn cell(dir: &Path, phase: Phase, crash: Crash, lost: Option<u8>) -> Result<(), String> {
    let label = format!(
        "{}-{}",
        phase.name(),
        lost.map_or("kept".to_string(), |m| m.to_string())
    );
    let dir = dir.join(&label);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let db = dir.join("db");
    let config = checked(live::bootstrap(&db, [1, 2, 3]))?;
    let original = {
        let cluster = Cluster::open(&db, config, None, None)?;
        let mut leader = cluster.elect(config, 1)?;
        workload::base(&mut leader)?;
        cluster.flush()?;
        let (mut a, b) = workload::groups(&leader)?;
        a.extend(b);
        a
    };
    let spec = Spec {
        db: db.clone(),
        config,
        term: 2,
        phase,
        crash,
        marker: dir.join("marker.json"),
    };
    fs::write(
        dir.join("spec.json"),
        serde_json::to_vec(&spec).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    let mut process = spawn(&dir, &dir.join("spec.json"))?;
    let report = match wait_marker(
        &dir.join("marker.json"),
        &mut process,
        Duration::from_secs(90),
    ) {
        Ok(text) => text,
        Err(e) => {
            let _ = process.kill();
            let _ = process.wait();
            return Err(format!("{label}: {e} ({})", log(&dir)));
        }
    };
    if let Err(e) = finish(&mut process, crash) {
        return Err(format!("{label}: {e}"));
    }
    let report: Value = serde_json::from_str(&report)
        .map_err(|e| format!("{label}: the marker is not JSON: {e}"))?;
    if let Some(member) = lost {
        fs::remove_dir_all(db.join(member.to_string()))
            .map_err(|e| format!("{label}: the lost voter directory: {e}"))?;
    }
    verify(&db, config, phase, lost, &report, &original).map_err(|e| format!("{label}: {e}"))
}
