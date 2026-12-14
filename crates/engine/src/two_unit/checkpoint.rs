//! Opt-in checkpoint and bounded physical redo proof for a local catalog.

use std::fs::{self, DirBuilder, File};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use redb::DatabaseError;
use serde::Serialize;

use super::{CATALOG_FILE, Extents, Unit};
use crate::error::StorageResult;
use crate::{
    AuditPage, CommitRequest, Cut, Error, Page, PageLimits, Receipt, RecoveryMode, Result,
    Selector, Store, StoreInfo, StoreOptions, Transaction, Version, builder, schema,
};

mod disk;
pub mod fused;
mod group;
mod image;
mod redo;

#[cfg(test)]
mod coalesce;

use disk::{Checkpoint, State};
use image::Image;

const MAX_RECORDS: u64 = 8;
const MAX_DELTA_BYTES: usize = 1024 * 1024;
const MAX_IMAGE_BYTES: u64 = 64 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum JournalEncoding {
    Raw,
    Lossless,
}

/// Local prototype. Its redb handle is a private view, not a second authority.
pub struct CheckpointStore {
    root: PathBuf,
    options: StoreOptions,
    state: State,
    ready: Option<Ready>,
    journal_encoding: JournalEncoding,
    _owner: disk::Owner,
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub struct RecoveryWork {
    pub available: bool,
    pub checkpoint_generation: u64,
    pub newest_generation: u64,
    pub checkpoint_file_bytes: u64,
    pub replayed_records: u64,
    pub replayed_bytes: u64,
    /// Witness and body bytes checked on the fused lane, excluding its identity header.
    #[serde(skip_serializing_if = "is_zero")]
    pub verified_lane_bytes: u64,
    pub replay_base_read_bytes: u64,
    pub checkpoint_read_bytes_at_open: u64,
    pub checkpoint_read_bytes: u64,
}

fn is_zero(value: &u64) -> bool {
    *value == 0
}

struct Replay {
    base: Checkpoint,
    image: Image,
    work: RecoveryWork,
}

struct Ready {
    store: Store,
    replay: Replay,
}

impl CheckpointStore {
    pub fn create(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        create_seeded(root.as_ref(), options, |_| Ok(()))
    }

    pub fn open(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        let root = root.as_ref();
        if !fs::symlink_metadata(root)?.is_dir()
            || !fs::symlink_metadata(root.join("root.state"))?.is_file()
        {
            return Err(Error::Invalid("not a checkpoint root"));
        }
        let root = fs::canonicalize(root)?;
        let owner = disk::lock(&root)?;
        let state = disk::read_state(&root)?;
        let ready = Ready::load(&root, options, state)?;
        Ok(Self {
            root,
            options,
            state,
            ready: Some(ready),
            journal_encoding: JournalEncoding::Raw,
            _owner: owner,
        })
    }

    pub fn info(&self) -> Result<StoreInfo> {
        self.ready()?.store.info()
    }

    /// Selects the encoding for new decisions only. Open and create default to raw.
    pub fn set_journal_encoding(&mut self, encoding: JournalEncoding) {
        self.journal_encoding = encoding;
    }

    pub fn pin(&self, sequence: Option<u64>) -> Result<Cut> {
        self.ready()?.store.pin(sequence)
    }

    pub fn point(&self, cut: Cut, entity: &str, selector: Selector) -> Result<Option<Version>> {
        self.ready()?.store.point(cut, entity, selector)
    }

    pub fn range(
        &self,
        cut: Cut,
        after: Option<&str>,
        limits: PageLimits,
    ) -> Result<Page<Version, String>> {
        self.ready()?.store.range(cut, after, limits)
    }

    pub fn feed(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<Page<Transaction, u64>> {
        self.ready()?.store.feed(cut, after, limits)
    }

    pub fn audit_page(&self, cut: Cut, after: u64, limits: PageLimits) -> Result<AuditPage> {
        self.ready()?.store.audit_page(cut, after, limits)
    }

    /// Cumulative reads on this view, or unavailable if the view was discarded.
    pub fn recovery_work(&self) -> RecoveryWork {
        self.ready
            .as_ref()
            .map_or_else(RecoveryWork::default, Ready::work)
    }

    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        // A durable receipt remains replayable even when the journal is full.
        if self.has_receipt(&request.request_id)? {
            return self
                .ready
                .as_mut()
                .ok_or(Error::NeedsRecovery)?
                .store
                .commit(request);
        }
        self.change(|store| Ok((store.commit(request)?, true)))
    }

    pub fn seal(&mut self, first: u64, last: u64, unit: Unit) -> Result<bool> {
        self.change(|store| {
            let changed = super::seal(store, first, last, unit)?;
            Ok((changed, changed))
        })
    }

    pub fn relocate(&mut self, sequence: u64, unit: Unit) -> Result<bool> {
        self.change(|store| {
            let changed = super::relocate(store, sequence, unit)?;
            Ok((changed, changed))
        })
    }

    /// Materializes the durable view outside startup and switches generations.
    pub fn checkpoint(&mut self) -> Result<()> {
        self.info()?;
        let before = self.state;
        let generation = before
            .newest
            .generation
            .checked_add(1)
            .ok_or(Error::Limit("checkpoint generation exhausted"))?;
        // Never capture speculative redb open/close writes in a checkpoint.
        let replay = Replay::load(&self.root, before)?;
        let newest = disk::write_checkpoint(
            &self.root,
            generation,
            before.tip,
            before.anchor,
            &replay.image,
        )?;
        let after = State {
            newest,
            older: Some(replay.base),
            ..before
        };
        let ready = Ready::load(&self.root, self.options, after)?;
        #[cfg(test)]
        reach(CheckpointCrash::BeforeCheckpoint);
        self.ready.take();
        publish_root(&self.root, after)?;
        #[cfg(test)]
        reach(CheckpointCrash::AfterCheckpoint);
        self.state = after;
        disk::prune(&self.root, before, after).map_err(|e| {
            Error::OutcomeUnknown(format!("checkpoint published; pruning failed: {e}"))
        })?;
        self.ready = Some(ready);
        Ok(())
    }

    fn ready(&self) -> Result<&Ready> {
        self.ready.as_ref().ok_or(Error::NeedsRecovery)
    }

    fn change<T>(&mut self, apply: impl FnOnce(&mut Store) -> Result<(T, bool)>) -> Result<T> {
        self.reserve_decisions(1)?;
        // Any error after taking this view requires reopening from the durable root.
        let mut ready = self.ready.take().ok_or(Error::NeedsRecovery)?;
        let (answer, changed) = apply(&mut ready.store)?;
        if changed {
            let after = self.stage_decision(&mut ready, self.state)?;
            self.publish_staged(after)?;
        }
        self.ready = Some(ready);
        Ok(answer)
    }
}

fn create_seeded(
    root: &Path,
    options: StoreOptions,
    seed: impl FnOnce(&mut Store) -> Result<()>,
) -> Result<CheckpointStore> {
    create_with_initial(root, options, |units| {
        let mut initial = super::create(units, options, RecoveryMode::AllocatorSnapshot)?;
        seed(&mut initial)?;
        initial.info()
    })
}

fn create_with_initial(
    root: &Path,
    options: StoreOptions,
    prepare_closed_catalog: impl FnOnce(&Path) -> Result<StoreInfo>,
) -> Result<CheckpointStore> {
    let Initial { root, owner, state } = prepare_initial(root, prepare_closed_catalog)?;
    let ready = Ready::load(&root, options, state)?;
    publish_root(&root, state)?;
    sync_parent(&root)?;
    Ok(CheckpointStore {
        root,
        options,
        state,
        ready: Some(ready),
        journal_encoding: JournalEncoding::Raw,
        _owner: owner,
    })
}

struct Initial {
    root: PathBuf,
    owner: disk::Owner,
    state: State,
}

fn prepare_initial(
    root: &Path,
    prepare_closed_catalog: impl FnOnce(&Path) -> Result<StoreInfo>,
) -> Result<Initial> {
    DirBuilder::new().mode(0o700).create(root)?;
    let root = fs::canonicalize(root)?;
    let owner = disk::lock(&root)?;
    let units = root.join("units");
    let info = prepare_closed_catalog(&units)?;
    let newest = disk::make_initial(&root, &units.join(CATALOG_FILE))?;
    let state = State {
        info,
        tip: 0,
        anchor: disk::GENESIS,
        newest,
        older: None,
    };
    Ok(Initial { root, owner, state })
}

fn sync_parent(root: &Path) -> Result<()> {
    disk::sync_dir(
        root.parent()
            .ok_or(Error::Invalid("checkpoint root needs a parent"))?,
    )
}

fn publish_root(root: &Path, state: State) -> Result<()> {
    disk::write_state(root, state).map_err(|e| Error::OutcomeUnknown(e.to_string()))
}

impl Replay {
    fn select_base(root: &Path, state: State) -> Result<(Checkpoint, File, u64)> {
        let mut header_reads = 0;
        let (base, file) =
            if let Some(file) = disk::open_checkpoint(root, state.newest, &mut header_reads)? {
                (state.newest, file)
            } else {
                let older = state
                    .older
                    .ok_or(Error::Corrupt("no usable catalog checkpoint"))?;
                let file = disk::open_checkpoint(root, older, &mut header_reads)?
                    .ok_or(Error::Corrupt("no usable catalog checkpoint"))?;
                (older, file)
            };
        Ok((base, file, header_reads))
    }

    fn load(root: &Path, state: State) -> Result<Self> {
        let (base, file, header_reads) = Self::select_base(root, state)?;
        let image = Image::new(file, base.len)?;
        let mut anchor = base.anchor;
        let mut replayed_bytes = 0;
        for index in base.through..state.tip {
            let (next, read) = disk::replay_delta(root, index + 1, anchor, &image)?;
            anchor = next;
            replayed_bytes += read;
        }
        if anchor != state.anchor {
            return Err(Error::Corrupt(
                "catalog replay does not match acknowledged tip",
            ));
        }
        let replay_base_read_bytes = image.base_read_bytes();
        Ok(Self {
            base,
            image,
            work: RecoveryWork {
                available: true,
                checkpoint_generation: base.generation,
                newest_generation: state.newest.generation,
                checkpoint_file_bytes: base.len,
                replayed_records: state.tip - base.through,
                replayed_bytes,
                verified_lane_bytes: 0,
                replay_base_read_bytes,
                checkpoint_read_bytes_at_open: 0,
                checkpoint_read_bytes: header_reads,
            },
        })
    }
}

impl Ready {
    fn load(root: &Path, options: StoreOptions, state: State) -> Result<Self> {
        let replay = Replay::load(root, state)?;
        Self::from_replay(options, state, replay, || {
            Extents::open(&root.join("units"))
        })
    }

    fn from_replay(
        options: StoreOptions,
        state: State,
        mut replay: Replay,
        extents: impl FnOnce() -> Result<Extents>,
    ) -> Result<Self> {
        let mut builder = builder(options)?;
        builder.set_repair_callback(|repair| repair.abort());
        let db = match builder.create_with_backend(replay.image.clone()) {
            Err(DatabaseError::RepairAborted) => return Err(Error::FullRepairRequired),
            result => result.storage()?,
        };
        let info = schema::inspect_layout(&db, true)?;
        if info != state.info {
            return Err(Error::Corrupt(
                "recovered catalog does not match acknowledged head",
            ));
        }
        replay.work.checkpoint_read_bytes_at_open =
            replay.work.checkpoint_read_bytes + replay.image.base_read_bytes();
        Ok(Self {
            store: Store::from_db(db, info.recovery_mode, Some(Arc::new(extents()?))),
            replay,
        })
    }

    fn work(&self) -> RecoveryWork {
        let mut work = self.replay.work;
        work.checkpoint_read_bytes += self.replay.image.base_read_bytes();
        work
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CheckpointCrash {
    AfterFirstGroupDelta,
    DuringJournalBundle,
    BeforeTip,
    AfterTip,
    BeforeCheckpoint,
    AfterCheckpoint,
}

#[cfg(test)]
thread_local! {
    static CRASH: std::cell::Cell<Option<CheckpointCrash>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn arm_crash(point: CheckpointCrash) {
    CRASH.set(Some(point));
}

#[cfg(test)]
fn reach(point: CheckpointCrash) {
    if CRASH.get() == Some(point) {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod write_study;

#[cfg(test)]
#[test]
fn writer_owns_the_root_without_an_independent_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("checkpointed");
    let options = StoreOptions {
        cache_bytes: 1024 * 1024,
    };
    let mut store = CheckpointStore::create(&root, options).unwrap();
    let base = disk::checkpoint_path(&root, 0);
    let sealed = fs::read(&base).unwrap();
    assert!(matches!(
        CheckpointStore::open(&root, options),
        Err(Error::Storage(_))
    ));
    assert!(super::open(root.join("units"), options).is_err());
    let receipt = store
        .commit(&CommitRequest {
            request_id: "only-root-publishes".into(),
            mutations: vec![crate::Mutation {
                entity: "alpha".into(),
                event_time: None,
                operation: crate::Operation::Put {
                    payload: "value".into(),
                },
            }],
        })
        .unwrap();
    assert_eq!(fs::read(&base).unwrap(), sealed);
    drop(store);
    let mut store = CheckpointStore::open(&root, options).unwrap();
    assert_eq!(store.info().unwrap().head, receipt.sequence);
    store.checkpoint().unwrap();
    assert_eq!(fs::read(&base).unwrap(), sealed);
}

#[cfg(test)]
#[test]
fn checkpoint_rotation_uses_the_durable_image_not_the_live_open_state() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("checkpointed");
    let options = StoreOptions {
        cache_bytes: 1024 * 1024,
    };
    let mut store = CheckpointStore::create(&root, options).unwrap();
    let receipt = store
        .commit(&CommitRequest {
            request_id: "checkpoint-source".into(),
            mutations: vec![crate::Mutation {
                entity: "alpha".into(),
                event_time: None,
                operation: crate::Operation::Put {
                    payload: "value".into(),
                },
            }],
        })
        .unwrap();
    store.checkpoint().unwrap();
    let canonical = fs::read(disk::checkpoint_path(&root, 1)).unwrap();
    drop(store);
    let mut store = CheckpointStore::open(&root, options).unwrap();
    store.checkpoint().unwrap();
    assert_eq!(
        fs::read(disk::checkpoint_path(&root, 2)).unwrap(),
        canonical
    );
    assert_eq!(store.info().unwrap().head, receipt.sequence);
}
