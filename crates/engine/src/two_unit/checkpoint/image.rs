//! Private copy-on-write view over a sealed checkpoint image.
//!
//! Opening does not copy the checkpoint: untouched ranges are served by the
//! pinned read-only base and only written 4096-byte pages are materialized.
//! The wrapper records the ordered [`Change`]s for one completed decision and
//! publishes them durably; this view holds no stable-media authority.
//!
//! [`Image::checkpoint_delta`] reads the same bookkeeping as a page-level
//! delta, so an indexed checkpoint can share unchanged base pages instead of
//! copying the cold catalog.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::{Arc, Mutex, MutexGuard};

use redb::StorageBackend;

use super::{MAX_DELTA_BYTES, MAX_IMAGE_BYTES};

pub(super) const PAGE_BYTES: usize = 4096;
const WRITE_BYTES: usize = 1 + 8 + 4;
const RESIZE_BYTES: usize = 1 + 8;
const HEADER_RESERVE_BYTES: usize = 128;

/// Read-only page source behind an [`Image`].
///
/// A successful call fills `out` completely. The return value is the number of
/// bytes actually fetched from backing storage, which includes map-block reads
/// an indexed source needs to answer the range.
pub(super) trait BaseRead: Send + Sync {
    fn read_range_at(&self, offset: u64, out: &mut [u8]) -> io::Result<u64>;
}

/// The sealed flat checkpoint keeps its previous fill-or-fail read behavior.
impl BaseRead for File {
    fn read_range_at(&self, offset: u64, out: &mut [u8]) -> io::Result<u64> {
        let mut done = 0usize;
        while done < out.len() {
            match self.read_at(&mut out[done..], offset + done as u64) {
                Ok(0) => {
                    return Err(io::Error::new(
                        io::ErrorKind::UnexpectedEof,
                        "sealed checkpoint ended before its image length",
                    ));
                }
                Ok(read) => done += read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(done as u64)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Change {
    Resize(u64),
    Write { offset: u64, bytes: Vec<u8> },
}

#[derive(Clone, Debug)]
pub(super) struct Image {
    shared: Arc<Shared>,
}

/// Page-level delta from the base generation to the current logical content.
///
/// `changes` is sorted by page number (not offset). `preserve_pages` counts the
/// leading pages that still derive from the base generation, including a
/// partial boundary: when `base_valid` ends inside a page, that page is also
/// materialized here as its valid prefix plus zeroes, because the base page's
/// stale tail cannot be shared. A consumer copies the preserved references
/// first and applies `changes` as overrides.
#[derive(Debug)]
pub(super) struct Delta {
    pub(super) len: u64,
    pub(super) preserve_pages: u64,
    pub(super) changes: Vec<(u64, Box<[u8; PAGE_BYTES]>)>,
    /// Bytes fetched to materialize the partially preserved boundary page.
    pub(super) boundary_read_bytes: u64,
}

struct Shared {
    base: Box<dyn BaseRead>,
    state: Mutex<State>,
}

struct State {
    len: u64,
    /// Bytes below this offset may come from `base`; everything at or above it
    /// is zero unless a dirty overlay page covers it.
    base_valid: u64,
    pages: BTreeMap<u64, Page>,
    changes: Vec<Change>,
    pending_bytes: usize,
    base_read_bytes: u64,
}

#[derive(Clone)]
struct Page(Box<[u8; PAGE_BYTES]>);

impl Page {
    fn zeroed() -> Self {
        Self(Box::new([0; PAGE_BYTES]))
    }
}

impl fmt::Debug for Page {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Page").field("bytes", &PAGE_BYTES).finish()
    }
}

impl Image {
    /// Opens a speculative view over a sealed read-only image.
    pub(super) fn new(base: File, len: u64) -> io::Result<Self> {
        if len > MAX_IMAGE_BYTES {
            return Err(invalid("checkpoint image exceeds the image limit"));
        }
        if base.metadata()?.len() < len {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "sealed checkpoint is shorter than its image length",
            ));
        }
        Self::with_base(Box::new(base), len)
    }

    /// Opens a view over an immutable indexed checkpoint reader.
    ///
    /// The reader owns the generation header and page map, so only ranges this
    /// view actually needs are fetched from it.
    pub(super) fn with_base(base: Box<dyn BaseRead>, len: u64) -> io::Result<Self> {
        if len > MAX_IMAGE_BYTES {
            return Err(invalid("checkpoint image exceeds the image limit"));
        }
        Ok(Self {
            shared: Arc::new(Shared {
                base,
                state: Mutex::new(State {
                    len,
                    base_valid: len,
                    pages: BTreeMap::new(),
                    changes: Vec::new(),
                    pending_bytes: 0,
                    base_read_bytes: 0,
                }),
            }),
        })
    }

    /// Replays one raw change without recording it for publication.
    pub(super) fn apply(&self, change: &Change) -> io::Result<()> {
        let mut state = self.lock()?;
        match change {
            Change::Resize(len) => resize(&mut state, *len),
            Change::Write { offset, bytes } => {
                write_overlay(self.shared.base.as_ref(), &mut state, *offset, bytes)
            }
        }
    }

    /// Drains the writes of a completed allocator-snapshot commit.
    /// Speculative shutdown writes are not part of that decision.
    pub(super) fn take_changes(&self) -> io::Result<Vec<Change>> {
        let mut state = self.lock()?;
        state.pending_bytes = 0;
        Ok(std::mem::take(&mut state.changes))
    }

    /// Counts bytes actually returned from the sealed file, including merges.
    pub(super) fn base_read_bytes(&self) -> u64 {
        match self.shared.state.lock() {
            Ok(state) => state.base_read_bytes,
            Err(poisoned) => poisoned.into_inner().base_read_bytes,
        }
    }

    /// Snapshots the dirty overlays and the base-preserved page prefix.
    ///
    /// Cold ranges are never read and nothing is journaled: only pages this
    /// view already materialized can change a shared base page.
    pub(super) fn checkpoint_delta(&self) -> io::Result<Delta> {
        let mut state = self.lock()?;
        let page_bytes = PAGE_BYTES as u64;
        let base_valid = state.base_valid;
        let preserve_pages = base_valid.div_ceil(page_bytes);
        let mut changes: Vec<(u64, Box<[u8; PAGE_BYTES]>)> = state
            .pages
            .iter()
            .map(|(&start, page)| (start / page_bytes, page.0.clone()))
            .collect();
        let mut boundary_read_bytes = 0;
        if !base_valid.is_multiple_of(page_bytes) {
            let index = base_valid / page_bytes;
            let start = index * page_bytes;
            if !state.pages.contains_key(&start) {
                let mut page = Page::zeroed();
                let take = (base_valid - start) as usize;
                let before = state.base_read_bytes;
                read_base(
                    self.shared.base.as_ref(),
                    start,
                    &mut page.0[..take],
                    &mut state.base_read_bytes,
                )?;
                boundary_read_bytes = state.base_read_bytes - before;
                let at = changes.partition_point(|(number, _)| *number < index);
                changes.insert(at, (index, page.0));
            }
        }
        Ok(Delta {
            len: state.len,
            preserve_pages,
            changes,
            boundary_read_bytes,
        })
    }

    fn lock(&self) -> io::Result<MutexGuard<'_, State>> {
        self.shared
            .state
            .lock()
            .map_err(|_| io::Error::other("checkpoint image view is poisoned"))
    }
}

impl fmt::Debug for Shared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self
            .state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f.debug_struct("Image")
            .field("len", &state.len)
            .field("base_valid", &state.base_valid)
            .field("pages", &state.pages.len())
            .field("changes", &state.changes.len())
            .field("pending_bytes", &state.pending_bytes)
            .field("base_read_bytes", &state.base_read_bytes)
            .finish()
    }
}

impl StorageBackend for Image {
    fn len(&self) -> io::Result<u64> {
        Ok(self.lock()?.len)
    }

    fn read(&self, offset: u64, out: &mut [u8]) -> io::Result<()> {
        let mut state = self.lock()?;
        read_range(self.shared.base.as_ref(), &mut state, offset, out)
    }

    fn set_len(&self, len: u64) -> io::Result<()> {
        let mut state = self.lock()?;
        if len > MAX_IMAGE_BYTES {
            return Err(invalid("checkpoint image exceeds the image limit"));
        }
        if len == state.len {
            return Ok(());
        }
        if state.pending_bytes + RESIZE_BYTES + HEADER_RESERVE_BYTES > MAX_DELTA_BYTES {
            return Err(budget());
        }
        resize(&mut state, len)?;
        state.pending_bytes += RESIZE_BYTES;
        state.changes.push(Change::Resize(len));
        Ok(())
    }

    fn write(&self, offset: u64, data: &[u8]) -> io::Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        validate_write(offset, data.len())?;
        if data.len() > MAX_DELTA_BYTES {
            return Err(budget());
        }
        let mut state = self.lock()?;
        if state.pending_bytes + WRITE_BYTES + data.len() + HEADER_RESERVE_BYTES > MAX_DELTA_BYTES {
            return Err(budget());
        }
        write_overlay(self.shared.base.as_ref(), &mut state, offset, data)?;
        state.pending_bytes += WRITE_BYTES + data.len();
        state.changes.push(Change::Write {
            offset,
            bytes: data.to_vec(),
        });
        Ok(())
    }

    /// Private speculative view: this has no stable-media authority. The
    /// wrapper publishes the journal decision only after a successful apply.
    fn sync_data(&self) -> io::Result<()> {
        Ok(())
    }

    /// The wrapper owns the pinned file and the durable root lock.
    fn close(&self) -> io::Result<()> {
        Ok(())
    }

    // Locking stays unsupported (the trait default): the wrapper's exclusive
    // root lock is the cross-process fence, not this private view.
}

fn read_range(
    base: &dyn BaseRead,
    state: &mut State,
    offset: u64,
    out: &mut [u8],
) -> io::Result<()> {
    if out.is_empty() {
        return Ok(());
    }
    let end = offset
        .checked_add(out.len() as u64)
        .ok_or_else(|| invalid("checkpoint image read overflows"))?;
    if end > state.len {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "checkpoint image read exceeds its length",
        ));
    }
    let mut done = 0usize;
    while done < out.len() {
        let position = offset + done as u64;
        let start = position - position % PAGE_BYTES as u64;
        let within = (position - start) as usize;
        let take = (PAGE_BYTES - within).min(out.len() - done);
        if let Some(page) = state.pages.get(&start) {
            out[done..done + take].copy_from_slice(&page.0[within..within + take]);
        } else {
            let mut from_base = 0usize;
            if position < state.base_valid {
                let valid = (state.base_valid - position).min(take as u64) as usize;
                read_base(
                    base,
                    position,
                    &mut out[done..done + valid],
                    &mut state.base_read_bytes,
                )?;
                from_base = valid;
            }
            out[done + from_base..done + take].fill(0);
        }
        done += take;
    }
    Ok(())
}

fn write_overlay(
    base: &dyn BaseRead,
    state: &mut State,
    offset: u64,
    data: &[u8],
) -> io::Result<()> {
    if data.is_empty() {
        return Ok(());
    }
    let end = validate_write(offset, data.len())?;
    let updates = plan_write(base, state, offset, data, end)?;
    for (start, page) in updates {
        state.pages.insert(start, page);
    }
    if end > state.len {
        state.len = end;
    }
    Ok(())
}

fn resize(state: &mut State, len: u64) -> io::Result<()> {
    if len > MAX_IMAGE_BYTES {
        return Err(invalid("checkpoint image exceeds the image limit"));
    }
    if len < state.len {
        state.base_valid = state.base_valid.min(len);
        let _ = state.pages.split_off(&len);
        if len > 0 {
            let start = len - len % PAGE_BYTES as u64;
            if let Some(page) = state.pages.get_mut(&start) {
                page.0[(len - start) as usize..].fill(0);
            }
        }
    }
    state.len = len;
    Ok(())
}

fn plan_write(
    base: &dyn BaseRead,
    state: &mut State,
    offset: u64,
    data: &[u8],
    end: u64,
) -> io::Result<Vec<(u64, Page)>> {
    let page_bytes = PAGE_BYTES as u64;
    let first = offset - offset % page_bytes;
    let last_position = end - 1;
    let last = last_position - last_position % page_bytes;
    let mut updates = Vec::new();
    let mut start = first;
    while start <= last {
        let stop = start + page_bytes;
        let from = offset.max(start);
        let to = end.min(stop);
        let mut page = match state.pages.get(&start).cloned() {
            Some(page) => page,
            None if from == start && to == stop => {
                let mut page = Page::zeroed();
                let src = (start - offset) as usize;
                page.0.copy_from_slice(&data[src..src + PAGE_BYTES]);
                page
            }
            None => load_page(base, state, start)?,
        };
        let dst = (from - start) as usize;
        let src = (from - offset) as usize;
        let take = (to - from) as usize;
        page.0[dst..dst + take].copy_from_slice(&data[src..src + take]);
        updates.push((start, page));
        start = stop;
    }
    Ok(updates)
}

fn load_page(base: &dyn BaseRead, state: &mut State, start: u64) -> io::Result<Page> {
    let mut page = Page::zeroed();
    let stop = start + PAGE_BYTES as u64;
    let valid = state.base_valid.min(stop);
    if valid > start {
        let take = (valid - start) as usize;
        read_base(base, start, &mut page.0[..take], &mut state.base_read_bytes)?;
    }
    Ok(page)
}

fn read_base(
    base: &dyn BaseRead,
    offset: u64,
    out: &mut [u8],
    counter: &mut u64,
) -> io::Result<()> {
    *counter = counter.saturating_add(base.read_range_at(offset, out)?);
    Ok(())
}

fn validate_write(offset: u64, len: usize) -> io::Result<u64> {
    let len = u64::try_from(len).map_err(|_| invalid("checkpoint image write length overflows"))?;
    let end = offset
        .checked_add(len)
        .ok_or_else(|| invalid("checkpoint image write offset overflows"))?;
    if end > MAX_IMAGE_BYTES {
        return Err(invalid("checkpoint image write exceeds the image limit"));
    }
    Ok(end)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, message)
}

fn budget() -> io::Error {
    io::Error::other("checkpoint image pending changes exceed the delta budget")
}

#[cfg(test)]
mod delta_tests;
#[cfg(test)]
mod tests;
