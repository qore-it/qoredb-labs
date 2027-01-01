//! Test-only snapshot of the ordinary, unpartitioned main store.
//! Only the throwaway reconstruction is ever opened by the offline packager.
mod breakwater;
#[path = "../../tests/breakwater/contention.rs"]
mod contention;
#[path = "../../tests/breakwater/host.rs"]
mod host;
mod lifeline;
#[path = "../../tests/breakwater/lookout.rs"]
mod lookout;
mod mooring;
#[path = "../../tests/breakwater/overlap.rs"]
mod overlap;
#[path = "../../tests/breakwater/scratch.rs"]
mod scratch;
mod tests;

use super::{BackupOptions, Report, backup, ensure};
use crate::{
    Error, RecoveryMode, Result, STORE_FILE, Store, StoreInfo, StoreOptions, begin_write, builder,
    error::StorageResult, require_health, schema,
};
use redb::{
    Database, Key, ReadTransaction, ReadableDatabase, ReadableTable, ReadableTableMetadata,
    TableDefinition, TableHandle, Value,
};
use std::collections::BTreeSet;
use std::fs::OpenOptions;
use std::path::Path;
use std::sync::{Arc, atomic::AtomicBool};

const BATCH: usize = 8;
const CACHE: StoreOptions = StoreOptions {
    cache_bytes: 4 << 20,
};

// Explicitly enumerate the private v1 schema. A new table is a refusal,
// not permission to produce a package missing part of the authority.
const GUARDED: TableDefinition<&str, &[u8]> = TableDefinition::new("qoredb.guarded.v1");
const CONSUMERS: TableDefinition<&str, &[u8]> = TableDefinition::new("qoredb.subscriptions.v1");
const DOCS: TableDefinition<(u64, u16), &[u8]> = TableDefinition::new("text.v1.versions");
const TOTALS: TableDefinition<u64, &[u8]> = TableDefinition::new("text.v1.totals");
type Count = (u64, [u8; 32]);
const BUCKETS: TableDefinition<u32, Count> = TableDefinition::new("text.v1.buckets");
const POSTINGS: TableDefinition<(u32, u64, u16), Count> = TableDefinition::new("text.v1.postings");

#[derive(Default, Debug)]
struct Work {
    tables: u64,
    batches: u64,
    rows: u64,
    max_batch: usize,
    row_bytes: u64,
}

struct Snapshot {
    read: ReadTransaction,
    health: Arc<AtomicBool>,
    info: StoreInfo,
    guarded: bool,
    consumers: bool,
    text: bool,
}

impl Snapshot {
    fn pin(store: &Store) -> Result<Self> {
        let unsupported = Error::Unsupported("Stillwater requires an ordinary local main store");
        if store.tier.is_some() || store.extents.is_some() {
            return Err(unsupported);
        }
        store.observe(|| {
            let read = store.db.begin_read().storage()?;
            let info = schema::read_info(&read)?;
            let mut expected = BTreeSet::from([
                schema::METADATA.name(),
                schema::FRAMES.name(),
                schema::REQUESTS.name(),
                schema::ENTITIES.name(),
                schema::HISTORY.name(),
                schema::TIME.name(),
            ]);
            let meta = read.open_table(schema::METADATA).storage()?;
            let guarded = meta.get(schema::GUARDED_KEY).storage()?.is_some();
            let consumers = meta.get(schema::SUBSCRIPTIONS_KEY).storage()?.is_some();
            let text = meta.get(schema::TEXT_KEY).storage()?.is_some();
            if guarded {
                expected.insert(GUARDED.name());
            }
            if consumers {
                expected.insert(CONSUMERS.name());
            }
            if text {
                expected.extend([DOCS.name(), TOTALS.name(), BUCKETS.name(), POSTINGS.name()]);
            }
            // Key 0 is StoreInfo and 6 is the event-time coverage marker.
            for row in meta.iter().storage()? {
                let key = row.storage()?.0.value();
                if !matches!(
                    key,
                    0 | 6 | schema::TEXT_KEY | schema::GUARDED_KEY | schema::SUBSCRIPTIONS_KEY
                ) {
                    return Err(unsupported);
                }
            }
            if read.list_multimap_tables().storage()?.next().is_some() {
                return Err(unsupported);
            }
            for handle in read.list_tables().storage()? {
                if !expected.remove(handle.name()) {
                    return Err(unsupported);
                }
            }
            ensure(
                expected.is_empty(),
                Error::Corrupt("missing snapshot table"),
            )?;
            crate::commit::guarded::check_registry(&read, info)?;
            crate::subscription::check_registry(&read, info.store_id)?;
            schema::time::indexed(&read, info)?;
            Ok(Self {
                read,
                health: store.poisoned.clone(),
                info,
                guarded,
                consumers,
                text,
            })
        })
    }

    fn stage(self, dir: &Path, after_frames: impl FnOnce() -> Result<()>) -> Result<Work> {
        let mut stage = Stage::new(dir, self.info.recovery_mode)?;
        stage.copy(&self, schema::METADATA)?;
        stage.copy(&self, schema::FRAMES)?;
        after_frames()?;
        self.finish(stage)
    }

    fn finish(self, mut stage: Stage) -> Result<Work> {
        stage.copy(&self, schema::REQUESTS)?;
        stage.copy(&self, schema::ENTITIES)?;
        stage.copy(&self, schema::HISTORY)?;
        stage.copy(&self, schema::TIME)?;
        if self.guarded {
            stage.copy(&self, GUARDED)?;
        }
        if self.consumers {
            stage.copy(&self, CONSUMERS)?;
        }
        if self.text {
            stage.copy(&self, DOCS)?;
            stage.copy(&self, TOTALS)?;
            stage.copy(&self, BUCKETS)?;
            stage.copy(&self, POSTINGS)?;
        }
        ensure(
            crate::inspect(&stage.db)? == self.info,
            Error::Corrupt("staging counters"),
        )?;
        require_health(&self.health)?;
        Ok(stage.work)
    }

    fn package(
        self,
        package: &Path,
        options: BackupOptions,
        after_frames: impl FnOnce() -> Result<()>,
    ) -> Result<(Report, Work)> {
        let dir = tempfile::tempdir_in(super::parent_dir(package))?;
        let work = self.stage(dir.path(), after_frames)?;
        let report = backup(dir.path(), package, options)?;
        Ok((report, work))
    }
}

struct Stage {
    db: Database,
    mode: RecoveryMode,
    work: Work,
}

impl Stage {
    fn new(dir: &Path, mode: RecoveryMode) -> Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create_new(true)
            .open(dir.join(STORE_FILE))?;
        Ok(Self {
            db: builder(CACHE)?.create_file(file).storage()?,
            mode,
            work: Work::default(),
        })
    }

    fn copy<K: Key + 'static, V: Value + 'static>(
        &mut self,
        source: &Snapshot,
        def: TableDefinition<'_, K, V>,
    ) -> Result<()> {
        let table = source.read.open_table(def).storage()?;
        let mut items = table.iter().storage()?.peekable();
        // Open even an empty table: its existence is part of the schema.
        loop {
            require_health(&source.health)?;
            let tx = begin_write(&self.db, self.mode)?;
            let mut count = 0;
            {
                let mut out = tx.open_table(def).storage()?;
                for item in items.by_ref().take(BATCH) {
                    let (k, v) = item.storage()?;
                    let previous = out.insert(k.value(), v.value()).storage()?;
                    ensure(previous.is_none(), Error::Corrupt("duplicate snapshot row"))?;
                    self.work.row_bytes += (K::as_bytes(&k.value()).as_ref().len()
                        + V::as_bytes(&v.value()).as_ref().len())
                        as u64;
                    count += 1;
                }
            }
            tx.commit().storage()?;
            self.work.max_batch = self.work.max_batch.max(count);
            self.work.batches += 1;
            self.work.rows += count as u64;
            if items.peek().is_none() {
                break;
            }
        }
        let copied = self.db.begin_read().storage()?.open_table(def).storage()?;
        ensure(
            table.len().storage()? == copied.len().storage()?,
            Error::Corrupt("snapshot count"),
        )?;
        for (old, new) in table.iter().storage()?.zip(copied.iter().storage()?) {
            let (key, value) = old.storage()?;
            let (k, v) = new.storage()?;
            ensure(
                K::as_bytes(&key.value()).as_ref() == K::as_bytes(&k.value()).as_ref()
                    && V::as_bytes(&value.value()).as_ref() == V::as_bytes(&v.value()).as_ref(),
                Error::Corrupt("snapshot row mismatch"),
            )?;
        }
        self.work.tables += 1;
        Ok(())
    }
}
