#![forbid(unsafe_code)]

#[cfg(not(target_os = "linux"))]
compile_error!("QoreDB's durability and locking profile is Linux-only");

#[cfg(test)]
mod ack_trace;
mod audit;
mod audit_lane;
pub mod backup;
mod branch;
mod commit;
mod error;
mod frame;
#[cfg(feature = "handoff")]
pub mod handoff;
mod partition;
#[cfg(feature = "quorum")]
pub mod quorum;
mod read;
#[cfg(feature = "roots")]
pub mod roots;
mod schema;
mod search;
pub mod service;
mod subscription;
mod tier;
mod trim;
pub mod two_unit;
mod types;

use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Instant;

use redb::{Builder, Database, DatabaseError, Durability, ReadableDatabase, WriteTransaction};

pub use audit::{AuditPage, AuditReader};
pub use audit_lane::{AuditBudget, AuditLane, AuditProgress};
pub use branch::temporal::{
    RangeKind, RangePage, RangeQuery, RangeSelector, range_cursor_sequence,
};
pub use branch::{
    BranchAudit, BranchCut, BranchInfo, BranchInventory, BranchList, BranchOrder, BranchOutcome,
    BranchPage, BranchSearchHit, BranchSearchPage, BranchTransaction, BranchVersion,
};
pub use commit::CommitTiming;
pub use commit::guarded::{
    Condition, Conflict, OptimisticTransaction, TransactionOutcome, TransactionRequest,
    TransactionStatus,
};
use error::StorageResult;
pub use error::{Error, Result};
pub use frame::{
    CompressionPolicy, FramePacking, MIN_COMPRESSION_BYTES, RuleCompression,
    minimum_compression_savings,
};
pub use partition::{
    BalancedRepairReport, CodeExtentStatus, CodePlacementStatus, CodeRepairReport, CodeReplayPage,
    CodeWindowStatus, FrameIndexInfo, PartitionInfo, PoolRepairReport, ReflinkWork, TierInfo,
    TierRepairReport,
};
#[cfg(feature = "domain-trial")]
pub use partition::{DomainEnrollment, DomainFlow, DomainRepairer, DomainResume, DomainStore};
pub(crate) use schema::inspect;
pub use schema::time::TimeProgress;
pub use search::{
    SearchHit, SearchOptions, SearchPage, SearchPath, SearchScore, SearchSelector, TextProgress,
    search_cursor_sequence,
};
pub use subscription::{Delivery, Subscriber, SubscriptionStatus};
use tier::Source;
#[cfg(feature = "domain-trial")]
pub use tier::domains::directory::flow::{DomainFlowMode, DomainWire};
#[cfg(feature = "domain-trial")]
pub use tier::domains::directory::{DomainDirectoryIo, DomainPrefix};
#[cfg(feature = "domain-trial")]
pub use tier::domains::{DomainBuild, DomainIo, DomainLayout, DomainRepair};
pub use tier::{
    CodePlacement, CodeRepairOptions, PoolMemberWork, PoolRepairOptions, TierCodeStatus,
    TierPoolStatus,
};
pub use tier::{
    DEFAULT_TIER_CACHE_BYTES, MAX_TIER_CACHE_BYTES, MirrorOptions, RepairStats, TierCacheStatus,
    TierProofStatus, TierReadMode,
};
pub use types::*;

pub(crate) const STORE_FILE: &str = "store.qdb";

pub struct Store {
    db: Arc<Database>,
    catalog: Option<trim::Catalog>,
    mode: RecoveryMode,
    poisoned: Arc<AtomicBool>,
    auditor_active: Arc<AtomicBool>,
    live: OnceLock<subscription::Live>,
    extents: Option<Arc<two_unit::Extents>>,
    tier: Option<tier::Tier>,
}

impl Store {
    pub fn create(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::create_with_recovery(root, options, RecoveryMode::Scan)
    }

    pub fn create_with_recovery(
        root: impl AsRef<Path>,
        options: StoreOptions,
        mode: RecoveryMode,
    ) -> Result<Self> {
        Self::create_layout(root.as_ref(), options, mode, false)
    }

    fn create_layout(
        root: &Path,
        options: StoreOptions,
        mode: RecoveryMode,
        two_unit: bool,
    ) -> Result<Self> {
        let builder = builder(options)?;
        let mut store_id = [0; 16];
        File::open("/dev/urandom")?.read_exact(&mut store_id)?;
        fs::create_dir(root)?;
        let (name, extents) = if two_unit {
            (
                two_unit::CATALOG_FILE,
                Some(Arc::new(two_unit::Extents::create(root)?)),
            )
        } else {
            (STORE_FILE, None)
        };
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(root.join(name))?;
        let db = builder.create_file(file).storage()?;
        let mut new = Self::from_db(db, mode, extents);
        if !two_unit {
            new.catalog = trim::Catalog::observe(root);
        }
        schema::initialize(new.begin_write()?, StoreId(store_id), mode, two_unit)?;
        File::open(root)?.sync_all()?;
        let parent = root
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        File::open(parent)?.sync_all()?;
        Ok(new)
    }

    pub fn open(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::open_bound(root, options, None)
    }

    /// Open with an explicit external history directory, allowing backend repair.
    pub fn open_bound(
        root: impl AsRef<Path>,
        options: StoreOptions,
        tier_dir: Option<&Path>,
    ) -> Result<Self> {
        let db = builder(options)?
            .open(authority_path(root.as_ref())?)
            .storage()?;
        Self::finish_open(db, root.as_ref(), tier_dir.map(Source::Directory))
    }

    pub fn open_pool(root: impl AsRef<Path>, options: StoreOptions, pool: &Path) -> Result<Self> {
        let db = builder(options)?
            .open(authority_path(root.as_ref())?)
            .storage()?;
        Self::finish_open(db, root.as_ref(), Some(Source::Pool(pool)))
    }

    pub fn open_code(root: impl AsRef<Path>, options: StoreOptions, code: &Path) -> Result<Self> {
        let db = builder(options)?
            .open(authority_path(root.as_ref())?)
            .storage()?;
        Self::finish_open(db, root.as_ref(), Some(Source::Code(code)))
    }

    pub fn open_without_full_repair_code(
        root: impl AsRef<Path>,
        options: StoreOptions,
        code: &Path,
    ) -> Result<Self> {
        Self::try_open_without_full_repair_code(root, options, code)?
            .ok_or_else(|| Error::Storage(DatabaseError::DatabaseAlreadyOpen.to_string()))
    }

    pub fn try_open_without_full_repair_code(
        root: impl AsRef<Path>,
        options: StoreOptions,
        code: &Path,
    ) -> Result<Option<Self>> {
        Self::open_checked(root.as_ref(), options, Some(Source::Code(code)))
    }

    pub fn open_observed_code(
        root: impl AsRef<Path>,
        options: StoreOptions,
        code: &Path,
    ) -> Result<(Self, OpenObservation)> {
        Self::observe_open(root.as_ref(), options, Some(Source::Code(code)))
    }

    /// Opens a writable handle but refuses before a full backend repair.
    /// This may still load a snapshot and is not a read-only open.
    pub fn open_without_full_repair(root: impl AsRef<Path>, options: StoreOptions) -> Result<Self> {
        Self::open_without_full_repair_bound(root, options, None)
    }

    pub fn open_without_full_repair_bound(
        root: impl AsRef<Path>,
        options: StoreOptions,
        tier_dir: Option<&Path>,
    ) -> Result<Self> {
        Self::try_open_without_full_repair_bound(root, options, tier_dir)?
            .ok_or_else(|| Error::Storage(DatabaseError::DatabaseAlreadyOpen.to_string()))
    }

    /// Like `open_without_full_repair`, but a conflicting open returns `None`.
    pub fn try_open_without_full_repair(
        root: impl AsRef<Path>,
        options: StoreOptions,
    ) -> Result<Option<Self>> {
        Self::try_open_without_full_repair_bound(root, options, None)
    }

    pub fn try_open_without_full_repair_bound(
        root: impl AsRef<Path>,
        options: StoreOptions,
        tier_dir: Option<&Path>,
    ) -> Result<Option<Self>> {
        Self::open_checked(root.as_ref(), options, tier_dir.map(Source::Directory))
    }

    pub fn open_without_full_repair_pool(
        root: impl AsRef<Path>,
        options: StoreOptions,
        pool: &Path,
    ) -> Result<Self> {
        Self::try_open_without_full_repair_pool(root, options, pool)?
            .ok_or_else(|| Error::Storage(DatabaseError::DatabaseAlreadyOpen.to_string()))
    }

    pub fn try_open_without_full_repair_pool(
        root: impl AsRef<Path>,
        options: StoreOptions,
        pool: &Path,
    ) -> Result<Option<Self>> {
        Self::open_checked(root.as_ref(), options, Some(Source::Pool(pool)))
    }

    fn open_checked(
        root: &Path,
        options: StoreOptions,
        source: Option<Source<'_>>,
    ) -> Result<Option<Self>> {
        let path = authority_path(root)?;
        let mut builder = builder(options)?;
        builder.set_repair_callback(|session| session.abort());
        let db = match builder.open(path) {
            Err(DatabaseError::DatabaseAlreadyOpen) => return Ok(None),
            Err(DatabaseError::RepairAborted) => return Err(Error::FullRepairRequired),
            result => result.storage()?,
        };
        Self::finish_open(db, root, source).map(Some)
    }

    /// Permits repair and observes the path taken on successful open.
    pub fn open_observed(
        root: impl AsRef<Path>,
        options: StoreOptions,
    ) -> Result<(Self, OpenObservation)> {
        Self::open_observed_bound(root, options, None)
    }

    pub fn open_observed_bound(
        root: impl AsRef<Path>,
        options: StoreOptions,
        tier_dir: Option<&Path>,
    ) -> Result<(Self, OpenObservation)> {
        Self::observe_open(root.as_ref(), options, tier_dir.map(Source::Directory))
    }

    pub fn open_observed_pool(
        root: impl AsRef<Path>,
        options: StoreOptions,
        pool: &Path,
    ) -> Result<(Self, OpenObservation)> {
        Self::observe_open(root.as_ref(), options, Some(Source::Pool(pool)))
    }

    fn observe_open(
        root: &Path,
        options: StoreOptions,
        source: Option<Source<'_>>,
    ) -> Result<(Self, OpenObservation)> {
        let path = authority_path(root)?;
        let mut builder = builder(options)?;
        let callbacks = Arc::new(AtomicU64::new(0));
        let count = Arc::clone(&callbacks);
        builder.set_repair_callback(move |_| {
            count.fetch_add(1, Ordering::Relaxed);
        });
        let begin = Instant::now();
        let db = builder.open(path).storage()?;
        let backend_open_ns = elapsed_ns(begin);
        let inspect = Instant::now();
        let store = Self::finish_open(db, root, source)?;
        Ok((
            store,
            OpenObservation {
                backend_open_ns,
                schema_check_ns: elapsed_ns(inspect),
                full_repair_callbacks: callbacks.load(Ordering::Relaxed),
            },
        ))
    }

    fn finish_open(db: Database, root: &Path, source: Option<Source<'_>>) -> Result<Self> {
        let tier = source.map(|s| s.attach(root)).transpose()?;
        let info = schema::inspect_bound(&db, tier.as_ref())?;
        let mut store = Self::from_db(db, info.recovery_mode, None);
        store.catalog = trim::Catalog::observe(root);
        store.tier = tier;
        if store.tier.as_ref().is_some_and(tier::Tier::coded) {
            let width = store.code_extents()?.width;
            if width != 0 {
                store
                    .tier
                    .as_mut()
                    .expect("bound code")
                    .set_extent_width(width as usize);
            }
        }
        store.reset_pool_counters();
        Ok(store)
    }

    pub fn info(&self) -> Result<StoreInfo> {
        self.observe(|| schema::read_info(&self.db.begin_read().storage()?))
    }

    pub fn pin(&self, sequence: Option<u64>) -> Result<Cut> {
        let info = self.info()?;
        let sequence = sequence.unwrap_or(info.head);
        if sequence > info.head {
            return Err(Error::Invalid("cut is in the future"));
        }
        Ok(Cut {
            store_id: info.store_id,
            sequence,
        })
    }

    fn from_db(db: Database, mode: RecoveryMode, extents: Option<Arc<two_unit::Extents>>) -> Self {
        Self {
            db: Arc::new(db),
            catalog: None,
            mode,
            poisoned: Arc::new(AtomicBool::new(false)),
            auditor_active: Arc::new(AtomicBool::new(false)),
            live: OnceLock::new(),
            extents,
            tier: None,
        }
    }

    fn begin_write(&self) -> Result<WriteTransaction> {
        begin_write(&self.db, self.mode)
    }

    fn observe<T>(&self, work: impl FnOnce() -> Result<T>) -> Result<T> {
        let answer = observe_health(&self.poisoned, work)?;
        require_health(&self.poisoned)?;
        Ok(answer)
    }
}

fn begin_write(db: &Database, mode: RecoveryMode) -> Result<WriteTransaction> {
    let mut tx = db.begin_write().storage()?;
    tx.set_durability(Durability::Immediate).storage()?;
    tx.set_two_phase_commit(true);
    tx.set_quick_repair(mode == RecoveryMode::AllocatorSnapshot);
    Ok(tx)
}

fn require_health(poisoned: &AtomicBool) -> Result<()> {
    if poisoned.load(Ordering::Acquire) {
        return Err(Error::NeedsRecovery);
    }
    Ok(())
}

fn observe_health<T>(poisoned: &AtomicBool, work: impl FnOnce() -> Result<T>) -> Result<T> {
    require_health(poisoned)?;
    let result = work();
    if matches!(
        result,
        Err(Error::Corrupt(_) | Error::Storage(_) | Error::OutcomeUnknown(_))
    ) {
        poisoned.store(true, Ordering::Release);
    }
    result
}

fn elapsed_ns(from: Instant) -> u64 {
    u64::try_from(from.elapsed().as_nanos()).unwrap_or(u64::MAX)
}

fn authority_path(root: &Path) -> Result<PathBuf> {
    checked_authority_path(root, STORE_FILE)
}

fn checked_authority_path(root: &Path, name: &str) -> Result<PathBuf> {
    let path = root.join(name);
    if !fs::symlink_metadata(root)?.is_dir() || !fs::symlink_metadata(&path)?.is_file() {
        return Err(Error::Invalid(
            "store must be a directory with a regular authority",
        ));
    }
    Ok(path)
}

fn builder(options: StoreOptions) -> Result<Builder> {
    if !(1024 * 1024..=1024 * 1024 * 1024).contains(&options.cache_bytes) {
        return Err(Error::Invalid("cache size must be in 1 MiB..=1 GiB"));
    }
    let mut builder = Database::builder();
    builder.set_cache_size(options.cache_bytes);
    Ok(builder)
}
