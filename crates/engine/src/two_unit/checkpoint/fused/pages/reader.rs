//! Read side of one indexed generation: header validation and page lookup.

use std::io;
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

use super::map::{self, Header, PAGE, ROOT_LEVEL};
use super::store::{Source, damaged};
use crate::two_unit::checkpoint::disk;
use crate::two_unit::checkpoint::disk::Checkpoint;
use crate::two_unit::checkpoint::image::{BaseRead, PAGE_BYTES};
use crate::{Error, Result};

/// Serves catalog pages of one generation, following shared references into
/// older generations. Only the selected paths are ever opened.
pub(in crate::two_unit::checkpoint::fused) struct Reader {
    header: Header,
    source: Mutex<Source>,
}

impl Reader {
    fn new(root: &Path, header: Header) -> Self {
        Self {
            header,
            source: Mutex::new(Source::new(root, header.generation)),
        }
    }

    fn lock(&self) -> io::Result<MutexGuard<'_, Source>> {
        self.source
            .lock()
            .map_err(|_| io::Error::other("indexed checkpoint reader is poisoned"))
    }

    #[cfg(test)]
    pub(super) fn page_count(&self) -> u64 {
        self.header.page_count()
    }

    #[cfg(test)]
    pub(super) fn len(&self) -> u64 {
        self.header.len
    }

    #[cfg(test)]
    pub(super) fn generation(&self) -> u64 {
        self.header.generation
    }

    fn page(&self, source: &mut Source, page: u64) -> io::Result<Option<Arc<[u8; PAGE_BYTES]>>> {
        if page >= self.header.page_count() {
            return Err(damaged("catalog page lies beyond the generation length"));
        }
        let root_ref = self.header.root;
        let root = source.node(None, &root_ref, ROOT_LEVEL, 0)?;
        let level_one = map::level_one_index(page);
        let level_one_ref = root.entry(map::slot(level_one));
        if level_one_ref.is_hole() {
            return Ok(None);
        }
        let level_one_node = source.node(Some(&root_ref), &level_one_ref, 1, level_one)?;
        let leaf = map::leaf_index(page);
        let leaf_ref = level_one_node.entry(map::slot(leaf));
        if leaf_ref.is_hole() {
            return Ok(None);
        }
        let leaf_node = source.node(Some(&level_one_ref), &leaf_ref, 0, leaf)?;
        let data_ref = leaf_node.entry(map::slot(page));
        if data_ref.is_hole() {
            return Ok(None);
        }
        Ok(Some(source.data(Some(&leaf_ref), &data_ref, page)?))
    }
}

impl BaseRead for Reader {
    fn read_range_at(&self, offset: u64, out: &mut [u8]) -> io::Result<u64> {
        if out.is_empty() {
            return Ok(0);
        }
        let end = offset
            .checked_add(out.len() as u64)
            .ok_or_else(|| damaged("catalog read offset overflows"))?;
        if end > self.header.len {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "catalog read exceeds the generation length",
            ));
        }
        let mut source = self.lock()?;
        let before = source.reads;
        let mut done = 0;
        while done < out.len() {
            let position = offset + done as u64;
            let within = (position % PAGE) as usize;
            let take = (PAGE_BYTES - within).min(out.len() - done);
            match self.page(&mut source, position / PAGE)? {
                Some(bytes) => {
                    out[done..done + take].copy_from_slice(&bytes[within..within + take])
                }
                None => out[done..done + take].fill(0),
            }
            done += take;
        }
        Ok(source.reads - before)
    }
}

/// Opens the selected generation, returning `None` only when it is missing or
/// its header is unusable so the caller can fall back to an older one.
pub(super) fn open(
    root: &Path,
    check: Checkpoint,
    header_reads: &mut u64,
) -> Result<Option<Reader>> {
    let path = disk::checkpoint_path(root, check.generation);
    let file = match disk::regular_file(&path) {
        Err(Error::Io(error)) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(Error::Corrupt(_)) => return Ok(None),
        other => other?,
    };
    let mut bytes = [0; PAGE_BYTES];
    if file.read_exact_at(&mut bytes, 0).is_err() {
        return Ok(None);
    }
    *header_reads += PAGE;
    if map::hash(&bytes) != check.header_sha256 {
        return Ok(None);
    }
    let Some(header) = Header::decode(&bytes) else {
        return Ok(None);
    };
    if header.generation != check.generation
        || header.len != check.len
        || header.tip != check.through
        || header.anchor != check.anchor
        || file.metadata()?.len() != header.end
    {
        return Ok(None);
    }
    Ok(Some(Reader::new(root, header)))
}
