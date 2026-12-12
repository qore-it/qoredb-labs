use std::env;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

use super::fused::FusedStore;
use super::{CheckpointStore, JournalEncoding, create_with_initial, disk};
use crate::two_unit::{self, CATALOG_FILE};
use crate::{
    CommitRequest, Cut, Mutation, Operation, Page, PageLimits, Receipt, RecoveryMode, Result,
    Selector, Store, StoreInfo, StoreOptions, Transaction, Version,
};

mod assay;
mod attribution;
mod driver;
mod group;
mod screen;
mod verify;

use driver::Trace;

const STUDY: &str = "two_unit::checkpoint::write_study::checkpoint_write_pressure";
const CHILD_ARM: &str = "QOREDB_WRITE_PRESSURE_CHILD_ARM";
const CHILD_ROOT: &str = "QOREDB_WRITE_PRESSURE_CHILD_ROOT";
const CHILD_COUNT: &str = "QOREDB_WRITE_PRESSURE_CHILD_COUNT";
const FULL: &str = "QOREDB_CHECKPOINT_WRITE_FULL";
const ENCODING: &str = "QOREDB_CHECKPOINT_WRITE_ENCODING";
const PERIOD_NS: u64 = 8_000_000;
const ROTATE_EVERY: u64 = 4;
pub(super) const OPTIONS: StoreOptions = StoreOptions {
    cache_bytes: 1024 * 1024,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Arm {
    Reference,
    Checkpoint,
    Fused,
}

impl Arm {
    fn name(self) -> &'static str {
        match self {
            Self::Reference => "reference",
            Self::Checkpoint => "checkpoint",
            Self::Fused => "fused",
        }
    }
}

enum Lane {
    Reference(Store),
    Checkpoint(Box<CheckpointStore>),
    Fused(Box<FusedStore>),
}

impl Lane {
    fn open(root: &Path, arm: Arm) -> Result<Self> {
        match arm {
            Arm::Reference => Ok(Self::Reference(two_unit::open_without_full_repair(
                root, OPTIONS,
            )?)),
            Arm::Checkpoint => Ok(Self::Checkpoint(Box::new(CheckpointStore::open(
                root, OPTIONS,
            )?))),
            Arm::Fused => Ok(Self::Fused(Box::new(FusedStore::open(root, OPTIONS)?))),
        }
    }

    fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        match self {
            Self::Reference(store) => store.commit(request),
            Self::Checkpoint(store) => store.commit(request),
            Self::Fused(store) => store.commit(request),
        }
    }

    fn info(&self) -> Result<StoreInfo> {
        match self {
            Self::Reference(store) => store.info(),
            Self::Checkpoint(store) => store.info(),
            Self::Fused(store) => store.info(),
        }
    }

    fn pin(&self, sequence: Option<u64>) -> Result<Cut> {
        match self {
            Self::Reference(store) => store.pin(sequence),
            Self::Checkpoint(store) => store.pin(sequence),
            Self::Fused(store) => store.pin(sequence),
        }
    }

    fn feed(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<Page<Transaction, u64>> {
        match self {
            Self::Reference(store) => store.feed(cut, after, limits),
            Self::Checkpoint(store) => store.feed(cut, after, limits),
            Self::Fused(store) => store.feed(cut, after, limits),
        }
    }

    fn point(&self, cut: Cut, entity: &str) -> Result<Option<Version>> {
        match self {
            Self::Reference(store) => store.point(cut, entity, Selector::Latest),
            Self::Checkpoint(store) => store.point(cut, entity, Selector::Latest),
            Self::Fused(store) => store.point(cut, entity, Selector::Latest),
        }
    }
}

pub(super) fn request(index: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("pressure-{index:04}"),
        mutations: ["alpha", "beta"]
            .into_iter()
            .map(|side| Mutation {
                entity: format!("{side}-{:02}", index % 16),
                event_time: Some(index as i64),
                operation: Operation::Put {
                    payload: format!("{index:04}:{side:.1}{}", "x".repeat(122)),
                },
            })
            .collect(),
    }
}

pub(super) fn seed(root: &Path, cold: u64) -> StoreInfo {
    let mut store = two_unit::create(root, OPTIONS, RecoveryMode::AllocatorSnapshot).unwrap();
    for n in 0..cold {
        store
            .commit(&CommitRequest {
                request_id: format!("seed-{n:06}"),
                mutations: vec![Mutation {
                    entity: format!("cold-{n:06}"),
                    event_time: None,
                    operation: Operation::Put {
                        payload: String::new(),
                    },
                }],
            })
            .unwrap();
    }
    let info = store.info().unwrap();
    assert_eq!(
        (info.head, info.events, info.logical_payload_bytes),
        (cold, cold, 0)
    );
    info
}

fn clone_closed_seed(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    for item in fs::read_dir(from)? {
        let item = item?;
        let target = to.join(item.file_name());
        let kind = item.file_type()?;
        if kind.is_dir() {
            clone_closed_seed(&item.path(), &target)?;
        } else if kind.is_file() {
            if item.file_name() == CATALOG_FILE {
                fs::copy(item.path(), &target)?;
                File::open(target)?.sync_all()?;
            } else if item.path().extension().is_some_and(|ext| ext == "part") {
                // Already-synced immutable cold payload, never rewritten in either arm.
                fs::hard_link(item.path(), target)?;
            } else {
                return Err(io::Error::other("unexpected file in prepared seed"));
            }
        } else {
            return Err(io::Error::other("invalid entry in prepared seed"));
        }
    }
    File::open(to)?.sync_all()
}

fn prepare(arm: Arm, seed_root: &Path, root: &Path, seed_info: StoreInfo) {
    match arm {
        Arm::Reference => {
            clone_closed_seed(seed_root, root).unwrap();
            disk::sync_dir(root.parent().unwrap()).unwrap();
        }
        Arm::Checkpoint => {
            let mut store = create_with_initial(root, OPTIONS, |units| {
                clone_closed_seed(seed_root, units)?;
                Ok(seed_info)
            })
            .unwrap();
            store.checkpoint().unwrap();
            assert_eq!(store.state.newest.through, 0);
            assert_eq!(store.state.older.unwrap().through, 0);
        }
        Arm::Fused => {
            let mut store = FusedStore::create_with_initial(root, OPTIONS, |units| {
                clone_closed_seed(seed_root, units)?;
                Ok(seed_info)
            })
            .unwrap();
            store.checkpoint().unwrap();
            assert_eq!(store.state.newest.through, 0);
            assert_eq!(store.state.older.unwrap().through, 0);
        }
    }
}

fn crash_run(root: &Path, arm: Arm, count: u64) -> Trace {
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", STUDY, "--nocapture"])
        .env(CHILD_ARM, arm.name())
        .env(CHILD_ROOT, root)
        .env(CHILD_COUNT, count.to_string())
        .output()
        .unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    assert_eq!(
        output.status.signal(),
        Some(6),
        "{} {stdout}\n{}",
        arm.name(),
        String::from_utf8_lossy(&output.stderr)
    );
    let mut reports = stdout.lines().filter_map(|line| {
        line.split_once("write-pressure-child ")
            .map(|(_, json)| json)
    });
    let trace: Trace = serde_json::from_str(reports.next().expect("child trace")).unwrap();
    assert!(reports.next().is_none());
    assert_eq!(trace.arm, arm);
    trace
}

fn encoding() -> JournalEncoding {
    match env::var(ENCODING).as_deref() {
        Err(env::VarError::NotPresent) | Ok("raw") => JournalEncoding::Raw,
        Ok("lossless") => JournalEncoding::Lossless,
        other => panic!("invalid write-pressure journal encoding: {other:?}"),
    }
}

#[test]
fn checkpoint_write_pressure() {
    if let Ok(child_arm) = env::var(CHILD_ARM) {
        let arm = match child_arm.as_str() {
            "reference" => Arm::Reference,
            "checkpoint" => Arm::Checkpoint,
            _ => panic!("unknown write-pressure arm"),
        };
        let root = PathBuf::from(env::var_os(CHILD_ROOT).unwrap());
        let count = env::var(CHILD_COUNT).unwrap().parse().unwrap();
        let mut lane = Lane::open(&root, arm).unwrap();
        if let Lane::Checkpoint(store) = &mut lane {
            store.set_journal_encoding(encoding());
        }
        let trace = driver::drive(&mut lane, &root, arm, count);
        assert_eq!(trace.offers.len() as u64, count);
        let mut out = io::stdout().lock();
        writeln!(
            out,
            "write-pressure-child {}",
            serde_json::to_string(&trace).unwrap()
        )
        .unwrap();
        out.flush().unwrap();
        // The writer remains live: neither Store nor its catalog gets a clean close.
        std::process::abort();
    }

    let full = env::var(FULL).as_deref() == Ok("1");
    if full && cfg!(debug_assertions) {
        panic!("the write-pressure contrast requires a release build");
    }
    let (cold, count, repeats) = if full { (1024, 130, 3) } else { (8, 10, 1) };
    let tmp = tempfile::tempdir().unwrap();
    let seed_root = tmp.path().join("seed");
    let seed_info = seed(&seed_root, cold);
    let mut pairs = Vec::with_capacity(repeats);
    for pair in 0..repeats {
        let roots = [
            tmp.path().join(format!("ref-{pair}")),
            tmp.path().join(format!("check-{pair}")),
        ];
        let arms = [Arm::Reference, Arm::Checkpoint];
        for (i, arm) in arms.into_iter().enumerate() {
            prepare(arm, &seed_root, &roots[i], seed_info);
        }
        let order = if pair % 2 == 0 { [0, 1] } else { [1, 0] };
        let first = crash_run(&roots[order[0]], arms[order[0]], count);
        let second = crash_run(&roots[order[1]], arms[order[1]], count);
        let (reference, candidate) = if order[0] == 0 {
            (first, second)
        } else {
            (second, first)
        };
        for (trace, root) in [(&reference, &roots[0]), (&candidate, &roots[1])] {
            let proof = verify::reopen_and_check(root, seed_info, count, trace);
            println!(
                "write-pressure-evidence {}",
                serde_json::json!({
                    "pair": pair + 1, "first": arms[order[0]], "full": full, "cold_transactions": cold,
                    "candidate_encoding": match encoding() {
                        JournalEncoding::Raw => "raw",
                        JournalEncoding::Lossless => "lossless",
                    },
                    "trace": trace, "recovery": proof,
                })
            );
        }
        pairs.push((reference, candidate));
    }
    screen::assess(&pairs, full);
    attribution::assess(&pairs, full && encoding() == JournalEncoding::Lossless);
}
