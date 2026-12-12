//! Opt-in checkpoint writer with a single durable publication lane.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use redb::ReadableDatabase;

use super::{
    Extents, Initial, JournalEncoding, MAX_RECORDS, Ready, RecoveryWork, State, disk,
    prepare_initial, sync_parent,
};
use crate::error::StorageResult;
use crate::{
    AuditPage, CommitRequest, Cut, Error, Page, PageLimits, Receipt, RecoveryMode, Result,
    Selector, StoreInfo, StoreOptions, Transaction, Version, schema,
};

mod lane;
mod pages;
mod recovery;
mod root;
mod rotation;

use lane::{Lane, MAX_LANE_BYTES, MAX_PAYLOAD_BYTES, Publication};
use recovery::Recovered;
use root::Root;
pub use rotation::IndexedCheckpointWork;

/// Local two-route writer with durable payload and redo in one bounded lane.
pub struct FusedStore {
    root: PathBuf,
    options: StoreOptions,
    root_state: Root,
    pub(super) state: State,
    end: u64,
    lane: Lane,
    ready: Option<Ready>,
    checkpoint_work: Option<IndexedCheckpointWork>,
    _owner: File,
    #[cfg(test)]
    last_journal_bytes: [u64; 2],
}

impl FusedStore {
    pub fn create(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::create_with_initial(root.as_ref(), options, |units| {
            super::super::create(units, options, RecoveryMode::AllocatorSnapshot)?.info()
        })
    }

    /// Creates a fused writer whose checkpoint generations reuse immutable pages.
    pub fn create_indexed(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::create_indexed_with_initial(root.as_ref(), options, |units| {
            super::super::create(units, options, RecoveryMode::AllocatorSnapshot)?.info()
        })
    }

    pub(super) fn create_with_initial(
        root: &Path,
        options: StoreOptions,
        prepare: impl FnOnce(&Path) -> Result<StoreInfo>,
    ) -> Result<Self> {
        Self::create_with_layout(root, options, prepare, false)
    }

    pub(super) fn create_indexed_with_initial(
        root: &Path,
        options: StoreOptions,
        prepare: impl FnOnce(&Path) -> Result<StoreInfo>,
    ) -> Result<Self> {
        Self::create_with_layout(root, options, prepare, true)
    }

    fn create_with_layout(
        root: &Path,
        options: StoreOptions,
        prepare: impl FnOnce(&Path) -> Result<StoreInfo>,
        indexed: bool,
    ) -> Result<Self> {
        let Initial {
            root,
            owner,
            mut state,
        } = prepare_initial(root, prepare)?;
        if indexed {
            state.newest = pages::bootstrap(&root, state.newest)?;
        }
        let root_state = Root::initial(state, indexed);
        let lane = Lane::create(&root, state.info.store_id)?;
        let recovered = recovery::load(&root, root_state, &lane)?;
        let store = Self::from_recovered(root, options, root_state, lane, owner, recovered)?;
        root_state.publish(&store.root)?;
        sync_parent(&store.root)?;
        Ok(store)
    }

    pub fn open(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        let root = root.as_ref();
        if !fs::symlink_metadata(root)?.is_dir() {
            return Err(Error::Invalid("not a fused checkpoint directory"));
        }
        let root = fs::canonicalize(root)?;
        let owner = disk::lock(&root)?;
        let root_state = Root::read(&root)?;
        let lane = Lane::open(&root, root_state.state.info.store_id)?;
        let mut recovered = recovery::load(&root, root_state, &lane)?;
        let witnesses = std::mem::take(&mut recovered.witnesses);
        let mut store = Self::from_recovered(root, options, root_state, lane, owner, recovered)?;
        let verified = store.lane.stabilize(&witnesses)?;
        disk::sync_dir(&store.root)?;
        store.ready_mut()?.replay.work.verified_lane_bytes += verified;
        Ok(store)
    }

    fn from_recovered(
        root: PathBuf,
        options: StoreOptions,
        root_state: Root,
        lane: Lane,
        owner: File,
        recovered: Recovered,
    ) -> Result<Self> {
        let state = recovered.state;
        let end = recovered.end;
        let ready = load_view(&root, options, &lane, recovered)?;
        Ok(Self {
            root,
            options,
            root_state,
            state,
            end,
            lane,
            ready: Some(ready),
            checkpoint_work: None,
            _owner: owner,
            #[cfg(test)]
            last_journal_bytes: [0; 2],
        })
    }

    pub fn info(&self) -> Result<StoreInfo> {
        self.ready()?.store.info()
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

    pub fn recovery_work(&self) -> RecoveryWork {
        self.ready
            .as_ref()
            .map_or_else(RecoveryWork::default, Ready::work)
    }

    #[cfg(test)]
    pub(super) fn last_journal_bytes(&self) -> [u64; 2] {
        self.last_journal_bytes
    }

    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        if self.has_receipt(&request.request_id)? {
            return self.ready_mut()?.store.commit(request);
        }
        let [receipt] = self.publish_new([request])?;
        Ok(receipt)
    }

    /// A new pair uses one barrier; exact pair replays do not write.
    pub fn commit_pair(
        &mut self,
        first: &CommitRequest,
        second: &CommitRequest,
    ) -> Result<[Receipt; 2]> {
        if first.request_id == second.request_id {
            return Err(Error::Invalid("a pair requires distinct request IDs"));
        }
        match (
            self.has_receipt(&first.request_id)?,
            self.has_receipt(&second.request_id)?,
        ) {
            (true, true) => {
                let store = &mut self.ready_mut()?.store;
                Ok([store.commit(first)?, store.commit(second)?])
            }
            (false, false) => self.publish_new([first, second]),
            _ => Err(Error::Invalid(
                "a pair cannot mix a replay with a new request",
            )),
        }
    }

    fn ready(&self) -> Result<&Ready> {
        self.ready.as_ref().ok_or(Error::NeedsRecovery)
    }

    fn ready_mut(&mut self) -> Result<&mut Ready> {
        self.ready.as_mut().ok_or(Error::NeedsRecovery)
    }

    fn has_receipt(&self, id: &str) -> Result<bool> {
        let read = self.ready()?.store.db.begin_read().storage()?;
        let requests = read.open_table(schema::REQUESTS).storage()?;
        Ok(requests.get(id).storage()?.is_some())
    }

    fn publish_new<const N: usize>(
        &mut self,
        requests: [&CommitRequest; N],
    ) -> Result<[Receipt; N]> {
        debug_assert!(matches!(N, 1 | 2));
        let tail = self.state.tip - self.state.floor().through;
        if N as u64 > MAX_RECORDS - tail {
            return Err(Error::Limit("oldest checkpoint has a full replay tail"));
        }
        self.state
            .tip
            .checked_add(N as u64)
            .ok_or(Error::Limit("fused witness index exhausted"))?;
        if self.end >= MAX_LANE_BYTES {
            return Err(Error::Limit("fused lane is full"));
        }

        let mut ready = self.ready.take().ok_or(Error::NeedsRecovery)?;
        let mut payload = Vec::new();
        let mut receipts = [None; N];
        let mut deltas = [None, None];
        let mut anchor = self.state.anchor;
        let first = self.state.tip + 1;
        for (index, request) in requests.into_iter().enumerate() {
            let receipt = ready
                .store
                .commit_staged(request, |extents, transaction, policy| {
                    extents.stage_in_lane(transaction, policy, |bytes| {
                        append_payload(&mut payload, self.end, bytes)
                    })
                })?;
            let changes = ready.replay.image.take_changes()?;
            let delta = disk::encode_delta(
                first + index as u64,
                anchor,
                changes,
                JournalEncoding::Lossless,
            )?;
            anchor = delta.anchor;
            receipts[index] = Some(receipt);
            deltas[index] = Some(delta);
        }
        let info = ready.store.info()?;
        let witness = self.lane.publish(
            self.state.floor().through,
            Publication {
                first,
                offset: self.end,
                payload: &payload,
                deltas: deltas.each_ref().map(|delta| {
                    delta
                        .as_ref()
                        .map_or(&[][..], |delta| delta.bytes.as_slice())
                }),
                info,
                anchor,
            },
        )?;
        self.state = State {
            tip: witness.last(),
            anchor,
            info,
            ..self.state
        };
        self.end = witness.end();
        #[cfg(test)]
        {
            self.last_journal_bytes = [
                u64::from(witness.payload_bytes) + u64::from(witness.deltas[0]),
                u64::from(witness.deltas[1]),
            ];
        }
        self.ready = Some(ready);
        Ok(receipts.map(|receipt| receipt.expect("published decision has a receipt")))
    }
}

fn append_payload(payload: &mut Vec<u8>, start: u64, bytes: &[u8]) -> Result<u64> {
    #[cfg(test)]
    let _charge = crate::ack_trace::Span::new(crate::ack_trace::Phase::FusedPayloadCopy);
    if bytes.len() > MAX_PAYLOAD_BYTES - payload.len() {
        return Err(Error::Limit("fused publication payload exceeds byte bound"));
    }
    let offset = start + payload.len() as u64;
    payload.extend_from_slice(bytes);
    Ok(offset)
}

fn load_view(
    root: &Path,
    options: StoreOptions,
    lane: &Lane,
    recovered: Recovered,
) -> Result<Ready> {
    Ready::from_replay(options, recovered.state, recovered.replay, || {
        Extents::open_fused(&root.join("units"), lane.file())
    })
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum FusedCrash {
    DuringBody,
    BeforeWitness,
    AfterFirstWitness,
    AfterSync,
    BeforeCheckpoint,
    AfterCheckpoint,
}

#[cfg(test)]
thread_local! {
    static CRASH: std::cell::Cell<Option<FusedCrash>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn arm_crash(point: FusedCrash) {
    CRASH.set(Some(point));
}

#[cfg(test)]
fn reach(point: FusedCrash) {
    if CRASH.get() == Some(point) {
        std::process::abort();
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod indexed_tests;
