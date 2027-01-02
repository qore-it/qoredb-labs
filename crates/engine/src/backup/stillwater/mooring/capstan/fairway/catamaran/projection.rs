//! Private volatile copy-on-write view over an immutable restored store base.
//!
//! Reads that were not overwritten pass through to the pinned read-only base.
//! Writes materialize sparse 4096-byte dirty pages in memory under a hard dirty
//! page cap. This view has no stable-media authority: sync is a no-op, the base
//! file is never modified, and the exclusive flock on the base fences off both a
//! live writable store and another projection.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use redb::{DatabaseError, StorageBackend};
use rustix::fs::{FlockOperation, flock};

use crate::backup::stillwater::CACHE;
use crate::error::StorageResult;
use crate::{Error, Result, STORE_FILE, Store};

const PAGE_BYTES: usize = 4096;
const MAX_DIRTY_BYTES: u64 = 256 * 1024 * 1024;

/// Captured dirty-page high-water mark for one private projection.
#[derive(Clone, Debug)]
pub(super) struct Usage {
    peak: Arc<AtomicU64>,
}

impl Usage {
    pub(super) fn peak_bytes(&self) -> u64 {
        self.peak.load(Ordering::Acquire)
    }
}

/// Opens a private projection over the restored base at `source/store.qdb`.
pub(super) fn open(source: &Path) -> Result<(Store, Usage)> {
    open_with_cap(source, MAX_DIRTY_BYTES)
}

fn open_with_cap(source: &Path, cap: u64) -> Result<(Store, Usage)> {
    let path = crate::checked_authority_path(source, STORE_FILE)?;
    let file = File::open(&path)?;
    let metadata = file.metadata()?;
    if !metadata.is_file() || metadata.nlink() != 1 {
        return Err(Error::Invalid(
            "immutable base must be a single-link regular file",
        ));
    }
    if metadata.len() == 0 {
        return Err(Error::Corrupt("empty immutable base"));
    }
    flock(&file, FlockOperation::NonBlockingLockExclusive)
        .map_err(|_| Error::Invalid("immutable base is already owned"))?;
    let (view, usage) = View::new(file, metadata.len(), cap);
    let mut builder = crate::builder(CACHE)?;
    builder.set_repair_callback(|session| session.abort());
    let db = match builder.create_with_backend(view) {
        Err(DatabaseError::RepairAborted) => return Err(Error::FullRepairRequired),
        result => result.storage()?,
    };
    let store = Store::finish_open(db, source, None)?;
    if store.info()?.recovery_mode != crate::RecoveryMode::Scan {
        return Err(Error::Unsupported("Catamaran requires a Scan base"));
    }
    Ok((store, usage))
}

struct View {
    base: File,
    base_len: u64,
    cap: u64,
    state: Mutex<State>,
    peak: Arc<AtomicU64>,
}

struct State {
    len: u64,
    /// Bytes below this offset may still be served from the immutable base.
    base_valid: u64,
    pages: BTreeMap<u64, Box<[u8; PAGE_BYTES]>>,
}

impl View {
    fn new(base: File, base_len: u64, cap: u64) -> (Self, Usage) {
        let peak = Arc::new(AtomicU64::new(0));
        let usage = Usage {
            peak: Arc::clone(&peak),
        };
        let view = Self {
            base,
            base_len,
            cap,
            state: Mutex::new(State {
                len: base_len,
                base_valid: base_len,
                pages: BTreeMap::new(),
            }),
            peak,
        };
        (view, usage)
    }

    fn lock(&self) -> io::Result<MutexGuard<'_, State>> {
        self.state
            .lock()
            .map_err(|_| io::Error::other("projection view is poisoned"))
    }

    fn read_base(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let end = offset
            .checked_add(out.len() as u64)
            .ok_or_else(|| invalid("projection base read overflows"))?;
        if end > self.base_len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "projection base read exceeds the immutable base",
            ));
        }
        self.base.read_exact_at(out, offset)
    }

    fn load_page(&self, state: &State, start: u64) -> io::Result<Box<[u8; PAGE_BYTES]>> {
        let mut page = Box::new([0u8; PAGE_BYTES]);
        let stop = start.saturating_add(PAGE_BYTES as u64);
        let valid = state.base_valid.min(stop);
        if valid > start {
            let take = (valid - start) as usize;
            self.read_base(start, &mut page[..take])?;
        }
        Ok(page)
    }

    fn reserve_pages(&self, state: &mut State, offset: u64, end: u64) -> io::Result<()> {
        let page_bytes = PAGE_BYTES as u64;
        let first = offset - offset % page_bytes;
        let last_position = end - 1;
        let last = last_position - last_position % page_bytes;
        let resident = state.pages.range(first..=last).count();
        let total = (state.pages.len() - resident) as u64 + (last - first) / page_bytes + 1;
        let bytes = total.checked_mul(page_bytes).ok_or_else(capped)?;
        if bytes > self.cap {
            return Err(capped());
        }
        // Finish every fallible base read before changing any existing page.
        let mut fresh = Vec::new();
        for start in (first..=last).step_by(PAGE_BYTES) {
            if !state.pages.contains_key(&start) {
                let page = if start >= offset && end - start >= page_bytes {
                    Box::new([0; PAGE_BYTES])
                } else {
                    self.load_page(state, start)?
                };
                fresh.push((start, page));
            }
        }
        state.pages.extend(fresh);
        self.peak.fetch_max(bytes, Ordering::AcqRel);
        Ok(())
    }

    fn write_overlay(&self, state: &mut State, offset: u64, data: &[u8]) -> io::Result<()> {
        let len =
            u64::try_from(data.len()).map_err(|_| invalid("projection write length overflows"))?;
        let end = offset
            .checked_add(len)
            .ok_or_else(|| invalid("projection write overflows"))?;
        if end > state.len {
            return Err(invalid("projection write exceeds its length"));
        }
        if data.is_empty() {
            return Ok(());
        }
        self.reserve_pages(state, offset, end)?;
        let first = offset - offset % PAGE_BYTES as u64;
        for (&start, page) in state.pages.range_mut(first..end) {
            let from = start.max(offset);
            let to = end.min(start.saturating_add(PAGE_BYTES as u64));
            page[(from - start) as usize..(to - start) as usize]
                .copy_from_slice(&data[(from - offset) as usize..(to - offset) as usize]);
        }
        Ok(())
    }
}

impl fmt::Debug for View {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f.debug_struct("View")
            .field("base_len", &self.base_len)
            .field("len", &state.len)
            .field("base_valid", &state.base_valid)
            .field("pages", &state.pages.len())
            .field("cap", &self.cap)
            .finish()
    }
}

impl StorageBackend for View {
    fn len(&self) -> io::Result<u64> {
        Ok(self.lock()?.len)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let state = self.lock()?;
        if out.is_empty() {
            if offset > state.len {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "projection read exceeds its length",
                ));
            }
            return Ok(());
        }
        let end = offset
            .checked_add(out.len() as u64)
            .ok_or_else(|| invalid("projection read overflows"))?;
        if end > state.len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "projection read exceeds its length",
            ));
        }
        let first = offset - offset % PAGE_BYTES as u64;
        if end <= state.base_valid && state.pages.range(first..end).next().is_none() {
            return self.read_base(offset, out);
        }
        let mut done = 0usize;
        while done < out.len() {
            let position = offset + done as u64;
            let start = position - position % PAGE_BYTES as u64;
            let within = (position - start) as usize;
            let take = (PAGE_BYTES - within).min(out.len() - done);
            if let Some(page) = state.pages.get(&start) {
                out[done..done + take].copy_from_slice(&page[within..within + take]);
            } else {
                let mut from_base = 0usize;
                if position < state.base_valid {
                    let valid = (state.base_valid - position).min(take as u64) as usize;
                    self.read_base(position, &mut out[done..done + valid])?;
                    from_base = valid;
                }
                out[done + from_base..done + take].fill(0);
            }
            done += take;
        }
        Ok(())
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        let mut state = self.lock()?;
        if len == state.len {
            return Ok(());
        }
        resize(&mut state, len);
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut state = self.lock()?;
        self.write_overlay(&mut state, offset, data)
    }

    // Volatile private projection: a sync call has no stable-media role and is
    // never a durability payment.
    fn sync_data(&self) -> io::Result<()> {
        Ok(())
    }

    fn close(&self) -> io::Result<()> {
        Ok(())
    }

    // Locking stays unsupported (trait default), matching redb's in-memory
    // backend; the exclusive flock on the immutable base is the ownership fence.
}

fn resize(state: &mut State, len: u64) {
    if len < state.len {
        state.base_valid = state.base_valid.min(len);
        state.pages.retain(|&start, _| start < len);
        if !len.is_multiple_of(PAGE_BYTES as u64) {
            let boundary = len - len % PAGE_BYTES as u64;
            if let Some(page) = state.pages.get_mut(&boundary) {
                page[(len - boundary) as usize..].fill(0);
            }
        }
    }
    state.len = len;
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn capped() -> io::Error {
    io::Error::other("projection dirty page data exceeds the hard cap")
}

#[cfg(test)]
mod tests;
