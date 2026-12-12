//! Opt-in local protocol prototype, not a replacement for the one-file store.

use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use redb::{DatabaseError, ReadableTable, Table, WriteTransaction};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::StorageResult;
use crate::frame::{self, CompressionPolicy};
use crate::schema::{self, FRAMES};
use crate::{
    Error, MAX_FRAME_BYTES, MAX_MUTATIONS, RecoveryMode, Result, Store, StoreId, StoreOptions,
    Transaction, Version, builder, checked_authority_path, observe_health, require_health,
};

pub mod checkpoint;
mod packs;
mod payload;
mod slots;
pub use packs::seal;
use slots::Slots;

pub(crate) const CATALOG_FILE: &str = "two-unit.qdb";
const MAX_LOCATOR_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unit {
    Even,
    Odd,
}

impl Unit {
    const ALL: [Self; 2] = [Self::Even, Self::Odd];

    fn index(self) -> usize {
        match self {
            Self::Even => 0,
            Self::Odd => 1,
        }
    }

    fn route(entity: &str) -> Result<Self> {
        match entity.as_bytes().first() {
            Some(byte) => Ok(Self::ALL[usize::from(byte & 1)]),
            None => Err(Error::Corrupt("fragment contains an empty entity key")),
        }
    }

    fn directory(self, relocated: bool) -> &'static str {
        match (self, relocated) {
            (Self::Even, false) => "unit-even",
            (Self::Odd, false) => "unit-odd",
            (Self::Even, true) => "relocated-even",
            (Self::Odd, true) => "relocated-odd",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PayloadWork {
    pub fragment_opens: u64,
    pub stored_bytes_read: u64,
}

/// Creates a disposable two-unit store. Normal open and backup paths refuse it.
pub fn create(root: impl AsRef<Path>, options: StoreOptions, mode: RecoveryMode) -> Result<Store> {
    Store::create_layout(root.as_ref(), options, mode, true)
}

/// Opens the catalog and permits its normal recovery, without scanning payload.
pub fn open(root: impl AsRef<Path>, options: StoreOptions) -> Result<Store> {
    open_catalog(root.as_ref(), options, true)
}

/// Admits readiness only when a full catalog repair is not required.
pub fn open_without_full_repair(root: impl AsRef<Path>, options: StoreOptions) -> Result<Store> {
    open_catalog(root.as_ref(), options, false)
}

fn open_catalog(root: &Path, options: StoreOptions, allow_repair: bool) -> Result<Store> {
    let path = checked_authority_path(root, CATALOG_FILE)?;
    let mut builder = builder(options)?;
    if !allow_repair {
        builder.set_repair_callback(|session| session.abort());
    }
    let db = match builder.open(path) {
        Err(DatabaseError::RepairAborted) if !allow_repair => {
            return Err(Error::FullRepairRequired);
        }
        result => result.storage()?,
    };
    let info = schema::inspect_layout(&db, true)?;
    Ok(Store::from_db(
        db,
        info.recovery_mode,
        Some(Arc::new(Extents::open(root)?)),
    ))
}

/// Counts fragment work on this handle, excluding catalog I/O.
pub fn payload_work(store: &Store) -> Result<PayloadWork> {
    let extents = store_extents(store)?;
    Ok(PayloadWork {
        fragment_opens: extents.fragment_opens.load(Ordering::Relaxed),
        stored_bytes_read: extents.stored_bytes_read.load(Ordering::Relaxed),
    })
}

/// Switches a loose fragment or its entire pack after a synced copy.
/// The original remains available to readers of old catalog snapshots.
pub fn relocate(store: &mut Store, sequence: u64, unit: Unit) -> Result<bool> {
    let extents = store_extents(store)?;
    observe_health(&store.poisoned, || {
        let info = store.info()?;
        if !(1..=info.head).contains(&sequence) {
            return Err(Error::Invalid("fragment transaction is not published"));
        }
        let tx = store.begin_write()?;
        {
            let mut frames = tx.open_table(FRAMES).storage()?;
            let mut locator = {
                let raw = frames
                    .get(sequence)
                    .storage()?
                    .ok_or(Error::Corrupt("published locator is missing"))?;
                Locator::parse(raw.value())?
            };
            let piece = locator.pieces[unit.index()]
                .ok_or(Error::Invalid("transaction has no fragment in this unit"))?;
            if let Some(pos) = piece.packed {
                if !packs::relocate(extents, &mut frames, sequence, unit, piece, pos)? {
                    return Ok(false);
                }
            } else {
                extents.assemble(&locator, info.store_id, sequence)?;
                if piece.relocated {
                    return Ok(false);
                }
                let bytes = extents.read_piece(sequence, unit, piece)?;
                extents.slots.stage(sequence, unit, true, &bytes)?;
                locator.pieces[unit.index()] = Some(Piece {
                    relocated: true,
                    ..piece
                });
                replace_locator(&mut frames, sequence, &locator)?;
            }
        }
        publish_layout(store, tx)?;
        Ok(true)
    })
}

fn replace_locator(frames: &mut Table<'_, u64, &[u8]>, seq: u64, locator: &Locator) -> Result<()> {
    if frames
        .insert(seq, locator.serialize()?.as_slice())
        .storage()?
        .is_none()
    {
        return Err(Error::Corrupt("published locator disappeared"));
    }
    Ok(())
}

fn publish_layout(store: &Store, tx: WriteTransaction) -> Result<()> {
    require_health(&store.poisoned)?;
    #[cfg(test)]
    reach(CrashPoint::BeforePublish);
    tx.commit()
        .map_err(|error| Error::OutcomeUnknown(error.to_string()))?;
    #[cfg(test)]
    reach(CrashPoint::AfterPublish);
    if require_health(&store.poisoned).is_err() {
        return Err(Error::OutcomeUnknown(
            "store was poisoned by concurrent audit around locator publication".into(),
        ));
    }
    Ok(())
}

fn store_extents(store: &Store) -> Result<&Extents> {
    store
        .extents
        .as_deref()
        .ok_or(Error::Invalid("this operation requires a two-unit store"))
}

pub(crate) fn declared_size(extents: Option<&Extents>, raw: &[u8]) -> Result<usize> {
    match extents {
        None => frame::declared_size(raw),
        Some(_) => Ok(Locator::parse(raw)?.decoded_bytes),
    }
}

pub(crate) fn decode(
    extents: Option<&Extents>,
    raw: &[u8],
    store: StoreId,
    seq: u64,
) -> Result<Transaction> {
    match extents {
        None => frame::decode(raw, store, seq),
        Some(extents) => extents.assemble(&Locator::parse(raw)?, store, seq),
    }
}

pub(crate) struct Extents {
    slots: Slots,
    lane: Option<Arc<File>>,
    fragment_opens: AtomicU64,
    stored_bytes_read: AtomicU64,
}

fn encode_pieces(
    transaction: &Transaction,
    policy: &dyn CompressionPolicy,
    mut place: impl FnMut(Unit, &[u8]) -> Result<Option<u64>>,
) -> Result<(Locator, u64)> {
    let canonical = frame::canonical(transaction)?;
    let mut groups: [Vec<&Version>; 2] = [Vec::new(), Vec::new()];
    for version in &transaction.events {
        groups[Unit::route(&version.entity)?.index()].push(version);
    }
    let mut pieces = [None, None];
    let mut stored_bytes = 0;
    for (unit, group) in Unit::ALL.into_iter().zip(groups) {
        if group.is_empty() {
            continue;
        }
        let bytes = frame::pack(&frame::canonical(&group)?, policy)?;
        let fused_offset = place(unit, &bytes)?;
        stored_bytes += bytes.len() as u64;
        pieces[unit.index()] = Some(Piece {
            stored_bytes: bytes.len(),
            sha256: Sha256::digest(&bytes).into(),
            relocated: false,
            packed: None,
            fused_offset,
        });
    }
    let locator = Locator {
        request_id: transaction.request_id.clone(),
        decoded_bytes: canonical.len(),
        transaction_sha256: Sha256::digest(&canonical).into(),
        pieces,
    };
    Ok((locator, stored_bytes))
}

impl Extents {
    pub(crate) fn create(root: &Path) -> Result<Self> {
        Ok(Self::with_slots(Slots::create(root)?, None))
    }

    fn open(root: &Path) -> Result<Self> {
        Ok(Self::with_slots(Slots::open(root)?, None))
    }

    fn with_slots(slots: Slots, lane: Option<Arc<File>>) -> Self {
        Self {
            slots,
            lane,
            fragment_opens: AtomicU64::new(0),
            stored_bytes_read: AtomicU64::new(0),
        }
    }

    pub(crate) fn stage(
        &self,
        transaction: &Transaction,
        policy: &dyn CompressionPolicy,
    ) -> Result<(Vec<u8>, u64)> {
        #[cfg(test)]
        let mut first = true;
        let (locator, stored_bytes) = encode_pieces(transaction, policy, |unit, bytes| {
            self.slots.stage(transaction.sequence, unit, false, bytes)?;
            #[cfg(test)]
            if std::mem::take(&mut first) {
                reach(CrashPoint::AfterFirstFragment);
            }
            Ok(None)
        })?;
        Ok((locator.serialize()?, stored_bytes))
    }

    fn read_piece(&self, seq: u64, unit: Unit, piece: Piece) -> Result<Vec<u8>> {
        let bytes = match piece.fused_offset {
            Some(offset) => payload::read(self.lane.as_deref(), offset, piece.stored_bytes)?,
            None => self.slots.read(seq, unit, piece)?,
        };
        self.fragment_opens.fetch_add(1, Ordering::Relaxed);
        self.stored_bytes_read
            .fetch_add(bytes.len() as u64, Ordering::Relaxed);
        if Sha256::digest(&bytes).as_slice() != piece.sha256 {
            return Err(Error::Corrupt("published fragment differs from locator"));
        }
        Ok(bytes)
    }

    fn assemble(&self, locator: &Locator, store: StoreId, seq: u64) -> Result<Transaction> {
        let mut events = Vec::new();
        let mut decoded = 0;
        for (unit, piece) in Unit::ALL.into_iter().zip(locator.pieces) {
            let Some(piece) = piece else { continue };
            let bytes = self.read_piece(seq, unit, piece)?;
            decoded += frame::declared_size(&bytes)?;
            if decoded > locator.decoded_bytes {
                return Err(Error::Corrupt("fragment decode budget exceeds locator"));
            }
            let versions: Vec<Version> = serde_json::from_slice(&frame::unpack(&bytes)?)
                .map_err(|_| Error::Corrupt("invalid fragment versions"))?;
            if versions.is_empty() || versions.len() > MAX_MUTATIONS - events.len() {
                return Err(Error::Corrupt("invalid fragment event count"));
            }
            for version in &versions {
                if Unit::route(&version.entity)? != unit {
                    return Err(Error::Corrupt("version is stored in the wrong unit"));
                }
            }
            events.extend(versions);
        }
        events.sort_unstable_by_key(|version| version.id.ordinal);
        let tx = Transaction {
            store_id: store,
            sequence: seq,
            request_id: locator.request_id.clone(),
            events,
        };
        frame::validate_decoded(&tx, store, seq)?;
        let canonical = frame::canonical(&tx)
            .map_err(|_| Error::Corrupt("reassembled transaction exceeds frame limit"))?;
        if canonical.len() != locator.decoded_bytes
            || Sha256::digest(&canonical).as_slice() != locator.transaction_sha256
        {
            return Err(Error::Corrupt(
                "reassembled transaction differs from locator",
            ));
        }
        Ok(tx)
    }
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Piece {
    stored_bytes: usize,
    sha256: [u8; 32],
    relocated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    packed: Option<packs::PackPosition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fused_offset: Option<u64>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Locator {
    request_id: String,
    decoded_bytes: usize,
    transaction_sha256: [u8; 32],
    pieces: [Option<Piece>; 2],
}

impl Locator {
    fn check(&self) -> Result<()> {
        if !(1..=MAX_FRAME_BYTES).contains(&self.decoded_bytes)
            || crate::types::validate_id(&self.request_id).is_err()
            || self.pieces.iter().all(Option::is_none)
            || self.pieces.iter().flatten().any(|piece| {
                !(1..=frame::MAX_STORED_BYTES).contains(&piece.stored_bytes)
                    || piece
                        .packed
                        .is_some_and(|pos| !pos.valid_for(piece.stored_bytes))
                    || piece.fused_offset.is_some_and(|offset| {
                        piece.relocated
                            || piece.packed.is_some()
                            || !payload::valid_range(offset, piece.stored_bytes as u64)
                    })
            })
        {
            return Err(Error::Corrupt("invalid two-unit locator bounds"));
        }
        Ok(())
    }

    fn parse(raw: &[u8]) -> Result<Self> {
        if raw.len() > MAX_LOCATOR_BYTES {
            return Err(Error::Corrupt("two-unit locator exceeds size bound"));
        }
        let locator: Self =
            serde_json::from_slice(raw).map_err(|_| Error::Corrupt("invalid two-unit locator"))?;
        locator.check()?;
        Ok(locator)
    }

    fn serialize(&self) -> Result<Vec<u8>> {
        self.check()?;
        let raw = frame::canonical(self)?;
        if raw.len() > MAX_LOCATOR_BYTES {
            return Err(Error::Limit("two-unit locator exceeds size bound"));
        }
        Ok(raw)
    }
}

#[cfg(test)]
#[derive(Clone, Copy, Eq, PartialEq)]
pub(crate) enum CrashPoint {
    AfterFirstFragment,
    BeforePublish,
    AfterPublish,
}

#[cfg(test)]
thread_local! {
    static CRASH: std::cell::Cell<Option<CrashPoint>> = const { std::cell::Cell::new(None) };
}

#[cfg(test)]
fn arm_crash(point: CrashPoint) {
    CRASH.set(Some(point));
}

#[cfg(test)]
pub(crate) fn reach(point: CrashPoint) {
    if CRASH.get() == Some(point) {
        std::process::abort();
    }
}

#[cfg(test)]
fn extent_path(root: &Path, unit: Unit, sequence: u64, relocated: bool) -> std::path::PathBuf {
    root.join(unit.directory(relocated))
        .join(slots::fragment_name(sequence))
}

#[cfg(test)]
mod catalog_study;
#[cfg(test)]
mod snapshot_tests;
#[cfg(test)]
mod tests;
