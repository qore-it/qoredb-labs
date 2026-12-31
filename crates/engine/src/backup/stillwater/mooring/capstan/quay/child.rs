use super::super::super::archive::Overlay;
use super::super::super::{BAD, CACHE, Reply, ensure};
use super::super::Arm;
use super::{
    CHILD_EXIT, IPC_PREFIX, LAST, Mode, SELECT_DIR, check_private_root, encode_reply,
    init_selection, retain_selection,
};
use crate::{Error, Result, STORE_FILE, Store};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const CHILD_TEST: &str = "backup::stillwater::mooring::capstan::quay::tests::child_publisher";
const ENV_ROOT: &str = "QOREDB_QUAY_ROOT";
const ENV_MODE: &str = "QOREDB_QUAY_MODE";
const ENV_TARGET: &str = "QOREDB_QUAY_TARGET";
const ENV_BASE: &str = "QOREDB_QUAY_BASE";
const ENV_HEAD: &str = "QOREDB_QUAY_HEAD";

struct ChildGuard {
    child: Option<Child>,
}

impl ChildGuard {
    fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for ChildGuard {
    fn drop(&mut self) {
        self.kill();
    }
}

pub(super) struct ChildRun {
    pub old: Vec<String>,
    pub code: i32,
}

pub(super) fn run_case(
    root: &Path,
    mode: Mode,
    target: u64,
    base: &str,
    head: u64,
) -> Result<ChildRun> {
    let mut child = Command::new(std::env::current_exe().map_err(|_| BAD)?)
        .env(ENV_ROOT, root)
        .env(ENV_MODE, mode.as_str())
        .env(ENV_TARGET, target.to_string())
        .env(ENV_BASE, base)
        .env(ENV_HEAD, head.to_string())
        .args([
            "--exact",
            CHILD_TEST,
            "--ignored",
            "--test-threads=1",
            "--nocapture",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let stdout = child.stdout.take().ok_or(BAD)?;
    let mut guard = ChildGuard { child: Some(child) };
    let (tx, rx) = mpsc::channel();
    let reader = thread::spawn(move || -> Result<()> {
        let mut lines = Vec::new();
        for entry in BufReader::new(stdout).lines() {
            let line = entry?;
            if let Some(at) = line.find(IPC_PREFIX) {
                let rest = &line[at + IPC_PREFIX.len()..];
                super::WireReply::decode(rest)?;
                lines.push(rest.to_owned());
            }
        }
        tx.send(lines).map_err(|_| BAD)
    });
    // The publisher keeps stdout open through its deliberate exit.
    let received = rx.recv_timeout(Duration::from_secs(120));
    if received.is_err() {
        guard.kill();
    }
    reader.join().map_err(|_| BAD)??;
    let old = received.map_err(|_| Error::Invalid("quay publisher failed or timed out"))?;
    let status = guard.child.as_mut().ok_or(BAD)?.wait()?;
    guard.child = None;
    let code = status.code().ok_or(BAD)?;
    ensure(code == CHILD_EXIT, BAD)?;
    Ok(ChildRun { old, code })
}

fn emit_reply(reply: &Reply) -> Result<()> {
    let line = encode_reply(reply)?;
    let mut out = std::io::stdout().lock();
    writeln!(out, "{IPC_PREFIX}{line}")?;
    out.flush()?;
    Ok(())
}

pub(super) fn publish() -> Result<()> {
    let root = PathBuf::from(std::env::var(ENV_ROOT).map_err(|_| BAD)?);
    check_private_root(&root)?;
    let mode = Mode::parse(&std::env::var(ENV_MODE).map_err(|_| BAD)?)?;
    let target: u64 = std::env::var(ENV_TARGET)
        .map_err(|_| BAD)?
        .parse()
        .map_err(|_| BAD)?;
    let base = std::env::var(ENV_BASE).map_err(|_| BAD)?;
    let head: u64 = std::env::var(ENV_HEAD)
        .map_err(|_| BAD)?
        .parse()
        .map_err(|_| BAD)?;
    ensure((19..=LAST).contains(&target), BAD)?;
    let source = root.join("source");
    ensure(
        source.join(STORE_FILE).is_file()
            && root
                .join("protected")
                .join(crate::backup::MANIFEST_FILE)
                .is_file()
            && !root.join(SELECT_DIR).exists(),
        BAD,
    )?;
    let mut db = Store::open(&source, CACHE)?;
    ensure(db.info()?.head == head, BAD)?;
    let old = db.pin(Some(head.checked_sub(1).ok_or(BAD)?))?;
    let (mut gate, pair) = Arm::Slots.init(&root, &base)?;
    let pair = pair.ok_or(BAD)?;
    let mut index = Overlay::new(&root, gate.tip.clone())?;
    init_selection(&root, &gate.tip)?;
    for n in 1..=target {
        if n == target && mode == Mode::BeforeCommit {
            std::process::exit(CHILD_EXIT);
        }
        let previous = gate.tip.clone();
        let at = n == target;
        gate.measured(
            &mut db,
            old,
            LAST,
            index.cursor.n,
            |_gate, tip, body, marker, phases| {
                if at {
                    match mode {
                        Mode::BeforeCommit => unreachable!(),
                        Mode::AfterCommit => std::process::exit(CHILD_EXIT),
                        Mode::BodyOnly => {
                            pair.body.store(tip.n, body)?;
                            std::process::exit(CHILD_EXIT);
                        }
                        Mode::WitnessOnly => {
                            pair.marker.store(tip.n, marker)?;
                            std::process::exit(CHILD_EXIT);
                        }
                        Mode::BothUnselected => {
                            pair.persist(tip, body, marker, phases)?;
                            std::process::exit(CHILD_EXIT);
                        }
                        Mode::SelectedNoReply => {
                            pair.persist(tip, body, marker, phases)?;
                            retain_selection(&root, tip, phases)?;
                            std::process::exit(CHILD_EXIT);
                        }
                        Mode::AfterReply => {
                            pair.persist(tip, body, marker, phases)?;
                            retain_selection(&root, tip, phases)?;
                            Ok(())
                        }
                    }
                } else {
                    pair.persist(tip, body, marker, phases)?;
                    retain_selection(&root, tip, phases)?;
                    Ok(())
                }
            },
        )?;
        let reply = gate.replies.last().ok_or(BAD)?;
        emit_reply(reply)?;
        if at && mode == Mode::AfterReply {
            std::process::exit(CHILD_EXIT);
        }
        if previous.n > 0 {
            let raw = pair.fetch(&previous)?;
            index.apply_image(&raw, &previous, false)?;
        }
    }
    Err(Error::Corrupt("quay publisher completed without exit"))
}
