//! This test keeps a single owner, not a single large read transaction.
//! Frames are immutable only in the admitted unpartitioned layout.
mod tests;
mod trial;

use super::{BATCH, Snapshot, Stage, Work};
use crate::backup::{BackupOptions, Report, backup, encode_hex, ensure};
use crate::{
    Error, Result, Store, StoreInfo, begin_write, error::StorageResult, require_health, schema,
};
use redb::{ReadableDatabase, ReadableTableMetadata};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::sync::{Arc, Weak};
use tempfile::TempDir;

const BAD: Error = Error::Corrupt("Breakwater lost prefix coverage");
const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/breakwater-protocol.md"
));

struct Prefix {
    owner: Weak<redb::Database>,
    base: StoreInfo,
    copied: u64,
    bytes: u64,
    hash: Sha256,
    pins: u64,
    longest: u64,
    stage: Stage,
    dir: TempDir,
}

fn include(hash: &mut Sha256, sequence: u64, body: &[u8]) {
    hash.update(sequence.to_le_bytes());
    hash.update((body.len() as u64).to_le_bytes());
    hash.update(body);
}

struct Image {
    report: Report,
    work: Work,
    pins: u64,
    longest: u64,
    tail: u64,
    frozen_bytes: u64,
}

impl Prefix {
    fn start(db: &Store, root: &Path) -> Result<Self> {
        let base = Snapshot::pin(db)?.info;
        let dir = tempfile::tempdir_in(root)?;
        Ok(Self {
            owner: Arc::downgrade(&db.db),
            base,
            copied: 0,
            bytes: 0,
            hash: Sha256::new(),
            pins: 0,
            longest: 0,
            stage: Stage::new(dir.path(), base.recovery_mode)?,
            dir,
        })
    }

    fn snapshot(&self, db: &Store) -> Result<Snapshot> {
        let same = Weak::ptr_eq(&self.owner, &Arc::downgrade(&db.db));
        ensure(same, Error::Invalid("snapshot owner changed"))?;
        let pin = Snapshot::pin(db)?;
        ensure(
            pin.info.store_id == self.base.store_id && pin.info.head >= self.base.head,
            BAD,
        )?;
        Ok(pin)
    }

    fn copy_next(&mut self, db: &Store) -> Result<()> {
        let pin = self.snapshot(db)?;
        let through = self.base.head.min(self.copied + BATCH as u64);
        ensure(
            through > self.copied,
            Error::Invalid("no more prefix frames"),
        )?;
        self.frames(&pin, through)
    }

    fn frames(&mut self, pin: &Snapshot, through: u64) -> Result<()> {
        let count = through.checked_sub(self.copied).ok_or(BAD)?;
        ensure(
            count <= BATCH as u64,
            Error::Limit("tail exceeds one batch"),
        )?;
        require_health(&pin.health)?;
        let source = pin.read.open_table(schema::FRAMES).storage()?;
        ensure(source.len().storage()? == pin.info.head, BAD)?;
        let tx = begin_write(&self.stage.db, self.stage.mode)?;
        {
            let mut out = tx.open_table(schema::FRAMES).storage()?;
            for seq in self.copied + 1..=through {
                let row = source.get(seq).storage()?.ok_or(BAD)?;
                ensure(out.insert(seq, row.value()).storage()?.is_none(), BAD)?;
                include(&mut self.hash, seq, row.value());
                self.bytes = self
                    .bytes
                    .checked_add(row.value().len() as u64)
                    .ok_or(BAD)?;
            }
        }
        tx.commit().storage()?;
        let target = self
            .stage
            .db
            .begin_read()
            .storage()?
            .open_table(schema::FRAMES)
            .storage()?;
        ensure(target.len().storage()? == through, BAD)?;
        for seq in self.copied + 1..=through {
            let old = source.get(seq).storage()?.ok_or(BAD)?;
            let copy = target.get(seq).storage()?.ok_or(BAD)?;
            ensure(copy.value() == old.value(), BAD)?;
        }
        require_health(&pin.health)?;
        self.pins += 1;
        self.longest = self.longest.max(count);
        self.copied = through;
        let work = &mut self.stage.work;
        work.batches += 1;
        work.max_batch = work.max_batch.max(count as usize);
        work.rows += count;
        work.row_bytes = self.bytes + through * 8;
        Ok(())
    }

    fn seal(
        mut self,
        db: &mut Store,
        package: &Path,
        after_pin: impl FnOnce(&mut Store) -> Result<()>,
    ) -> Result<Image> {
        ensure(
            self.copied == self.base.head && self.bytes == self.base.stored_frame_bytes,
            BAD,
        )?;
        let final_pin = self.snapshot(db)?;
        let info = final_pin.info;
        let tail = info.head - self.copied;
        let prefix_bytes = self.bytes;
        ensure(tail <= BATCH as u64, Error::Limit("tail exceeds one batch"))?;
        after_pin(db)?;
        self.frames(&final_pin, info.head)?;
        ensure(self.bytes == info.stored_frame_bytes, BAD)?;
        self.stage.work.tables += 1;
        self.stage.copy(&final_pin, schema::METADATA)?;
        let work = final_pin.finish(self.stage)?;
        // This full read is of the private stage, after releasing the live pin.
        let file = super::super::PinnedStore::open(&self.dir.path().join(crate::STORE_FILE))?;
        let closed = super::super::open_read_only(&file)?;
        let staged = closed
            .begin_read()
            .storage()?
            .open_table(schema::FRAMES)
            .storage()?;
        let mut check = Sha256::new();
        ensure(staged.len().storage()? == info.head, BAD)?;
        for seq in 1..=info.head {
            include(
                &mut check,
                seq,
                staged.get(seq).storage()?.ok_or(BAD)?.value(),
            );
        }
        ensure(check.finalize() == self.hash.finalize(), BAD)?;
        drop(staged);
        drop(closed);
        require_health(&db.poisoned)?;
        let report = backup(self.dir.path(), package, BackupOptions::default())?;
        ensure(info == report.store, BAD)?;
        Ok(Image {
            report,
            work,
            pins: self.pins,
            longest: self.longest,
            tail,
            frozen_bytes: info.stored_frame_bytes - prefix_bytes,
        })
    }
}

fn protocol_hash() -> String {
    encode_hex(&Sha256::digest(PLAN))
}
