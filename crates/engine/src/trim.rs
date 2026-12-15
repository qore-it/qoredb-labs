//! Physical free-page reclamation after a clean service drain, never on the ACK path.
use crate::{RecoveryMode, Result, STORE_FILE, Store, error::StorageResult};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, atomic::Ordering};

const MAX_CATALOG: u64 = 8 * 1024 * 1024;
const MIN_FREE: u64 = 128 * 1024;

pub(crate) struct Catalog {
    path: PathBuf,
    identity: (u64, u64),
}

impl Catalog {
    pub(crate) fn observe(root: &Path) -> Option<Self> {
        let path = std::path::absolute(root.join(STORE_FILE)).ok()?;
        let m = path.symlink_metadata().ok()?;
        (m.is_file() && m.nlink() == 1).then_some(Self {
            path,
            identity: (m.dev(), m.ino()),
        })
    }

    // The path is only a size hint. All work uses the existing locked database.
    fn eligible_len(&self) -> Option<u64> {
        let m = self.path.symlink_metadata().ok()?;
        (m.is_file()
            && m.nlink() == 1
            && (m.dev(), m.ino()) == self.identity
            && (2 * MIN_FREE..=MAX_CATALOG).contains(&m.len()))
        .then_some(m.len())
    }
}

fn worth_packing(len: u64, pages: u64, page_bytes: u64) -> bool {
    let Some(occupied) = pages.checked_add(2).and_then(|p| p.checked_mul(page_bytes)) else {
        return false;
    };
    len.saturating_sub(occupied) >= MIN_FREE.max(len.div_ceil(8))
}

impl Store {
    pub(crate) fn trim_after_drain(&mut self) -> Result<bool> {
        if self.mode != RecoveryMode::Scan
            || self.extents.is_some()
            || self.poisoned.load(Ordering::Acquire)
            || self.auditor_active.load(Ordering::Acquire)
        {
            return Ok(false);
        }
        let Some(len) = self.catalog.as_ref().and_then(Catalog::eligible_len) else {
            return Ok(false);
        };
        let Some(db) = Arc::get_mut(&mut self.db) else {
            return Ok(false);
        };
        let tx = db.begin_write().storage()?;
        let stats = tx.stats().storage()?;
        tx.abort().storage()?;
        if !worth_packing(len, stats.allocated_pages(), stats.page_size() as u64) {
            return Ok(false);
        }
        db.compact().storage()
    }
}

#[cfg(test)]
mod tests;
