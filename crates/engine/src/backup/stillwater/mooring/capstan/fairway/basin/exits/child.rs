use super::setup::{FOLDS, GROUPS, group_index};
use super::*;
use crate::backup::stillwater::mooring::capstan::quay::{WireReply, encode_reply};
use crate::{Error, Store};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const CHILD_TEST: &str =
    "backup::stillwater::mooring::capstan::fairway::basin::exits::tests::child_publisher";
const ENV_ROOT: &str = "QOREDB_BASIN_EXIT_ROOT";
const ENV_MODE: &str = "QOREDB_BASIN_EXIT_MODE";
const ENV_TARGET: &str = "QOREDB_BASIN_EXIT_TARGET";
const ENV_BASE: &str = "QOREDB_BASIN_EXIT_BASE";
const ENV_HEAD: &str = "QOREDB_BASIN_EXIT_HEAD";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Stage {
    BeforeRename,
    AfterRename,
    AfterChecked,
    AfterReply,
}

impl Stage {
    pub(super) fn as_str(self) -> &'static str {
        match self {
            Self::BeforeRename => "before_rename",
            Self::AfterRename => "after_rename",
            Self::AfterChecked => "after_checked",
            Self::AfterReply => "after_reply",
        }
    }

    pub(super) fn parse(text: &str) -> Result<Self> {
        match text {
            "before_rename" => Ok(Self::BeforeRename),
            "after_rename" => Ok(Self::AfterRename),
            "after_checked" => Ok(Self::AfterChecked),
            "after_reply" => Ok(Self::AfterReply),
            _ => Err(BAD),
        }
    }
}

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
    stage: Stage,
    target: u64,
    base: &str,
    head: u64,
) -> Result<ChildRun> {
    let mut child = Command::new(std::env::current_exe().map_err(|_| BAD)?)
        .env(ENV_ROOT, root)
        .env(ENV_MODE, stage.as_str())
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
                WireReply::decode(rest)?;
                lines.push(rest.to_owned());
            }
        }
        tx.send(lines).map_err(|_| BAD)
    });
    let received = rx.recv_timeout(Duration::from_secs(120));
    if received.is_err() {
        guard.kill();
    }
    reader.join().map_err(|_| BAD)??;
    let old = received.map_err(|_| Error::Invalid("basin exit publisher failed or timed out"))?;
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

fn advance(index: &mut Overlay, pub_dir: &Path, next_fold: u64) -> Result<()> {
    let window = Window::read(pub_dir)?;
    for img in &window.images {
        if img.tip.n > next_fold {
            break;
        }
        ensure(index.cursor.n + 1 == img.tip.n, BAD)?;
        index.apply_image(&img.body, &img.tip, false)?;
    }
    ensure(index.cursor.n == next_fold, BAD)
}

pub(super) fn publish() -> Result<()> {
    let root = std::path::PathBuf::from(std::env::var(ENV_ROOT).map_err(|_| BAD)?);
    check_private_root(&root)?;
    let stage = Stage::parse(&std::env::var(ENV_MODE).map_err(|_| BAD)?)?;
    let target: u64 = std::env::var(ENV_TARGET)
        .map_err(|_| BAD)?
        .parse()
        .map_err(|_| BAD)?;
    let base = std::env::var(ENV_BASE).map_err(|_| BAD)?;
    let head: u64 = std::env::var(ENV_HEAD)
        .map_err(|_| BAD)?
        .parse()
        .map_err(|_| BAD)?;
    let target_group = group_index(target)?;
    ensure(head > 0, BAD)?;
    let pub_dir = root.join("basin");
    let index_dir = root.join("index");
    std::fs::DirBuilder::new().mode(0o700).create(&pub_dir)?;
    std::fs::DirBuilder::new().mode(0o700).create(&index_dir)?;
    let first = Tip {
        base: base.clone(),
        n: 0,
        hash: base.clone(),
    };
    let mut db = Store::open(root.join("source"), CACHE)?;
    ensure(db.info()?.head == head, BAD)?;
    let old = db.pin(Some(head - 1))?;
    let mut publisher = Publisher::create(&pub_dir, first.clone())?;
    let mut index = Overlay::new(&index_dir, first.clone())?;
    let mut replies: Vec<Reply> = Vec::new();
    let mut prior = first;
    let mut bill = Phases::default();
    for (gi, group) in GROUPS.iter().enumerate().take(target_group + 1) {
        let fold = FOLDS[gi];
        ensure(index.cursor.n == fold, BAD)?;
        let mut images = Vec::with_capacity(group.len());
        let mut pending = Vec::with_capacity(group.len());
        let mut chain = prior.clone();
        for &n in *group {
            ensure(n == chain.n + 1, BAD)?;
            let (image, reply, _) = prepare(&mut db, old, LAST, &chain, &replies)?;
            ensure(image.tip.n == n && image.tip.base == base, BAD)?;
            chain = image.tip.clone();
            images.push(image);
            pending.push(reply);
        }
        let at = gi == target_group;
        let trigger = if at {
            match stage {
                Stage::BeforeRename => Some(Boundary::Synced),
                Stage::AfterRename => Some(Boundary::Renamed),
                Stage::AfterChecked => Some(Boundary::Checked),
                Stage::AfterReply => None,
            }
        } else {
            None
        };
        let expected = [
            Boundary::Written,
            Boundary::Synced,
            Boundary::Renamed,
            Boundary::Durable,
            Boundary::Checked,
        ];
        let mut seen = 0usize;
        let bytes = publisher.publish(fold, &images, None, &mut bill, |boundary| {
            assert_eq!(expected[seen], boundary, "basin boundary order");
            seen += 1;
            if trigger == Some(boundary) {
                std::process::exit(CHILD_EXIT);
            }
        })?;
        ensure(seen == expected.len() && bytes > 0, BAD)?;
        for reply in pending {
            emit_reply(&reply)?;
            replies.push(reply);
        }
        if at && stage == Stage::AfterReply {
            std::process::exit(CHILD_EXIT);
        }
        prior = chain;
        if gi < target_group {
            advance(&mut index, &pub_dir, FOLDS[gi + 1])?;
        }
    }
    Err(Error::Corrupt(
        "basin exit publisher completed without exit",
    ))
}
