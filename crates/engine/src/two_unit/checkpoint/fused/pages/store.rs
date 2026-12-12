//! Block I/O for immutable generation packs.
//!
//! Every object is exactly one 4 KiB block. Reads verify the referenced digest,
//! level and index before returning bytes; a missing or damaged object is an
//! error, never a zero fill. A bounded cache keeps only whole blocks, and the
//! counters hold physical reads (cache misses), not logical requests.

use std::collections::HashMap;
use std::fs::{self, File};
use std::io;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::map::{self, Kind, Node, PAGE, Ref};
use crate::two_unit::checkpoint::disk;
use crate::two_unit::checkpoint::image::PAGE_BYTES;
use crate::{Error, Result};

const FILE_CACHE: usize = 8;
const BLOCK_CACHE: usize = 128;

pub(super) fn damaged(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

/// Reads blocks of one or more generations, newest generation first.
pub(super) struct Source {
    root: PathBuf,
    /// No reference may point past this generation.
    ceiling: u64,
    files: HashMap<u64, Arc<File>>,
    blocks: HashMap<(u64, u64), CachedBlock>,
    /// Bytes actually read from generation files.
    pub(super) reads: u64,
    /// Map node blocks actually read.
    pub(super) map_reads: u64,
}

struct CachedBlock {
    hash: [u8; 32],
    bytes: Arc<[u8; PAGE_BYTES]>,
}

impl Source {
    pub(super) fn new(root: &Path, ceiling: u64) -> Self {
        Self {
            root: root.to_path_buf(),
            ceiling,
            files: HashMap::new(),
            blocks: HashMap::new(),
            reads: 0,
            map_reads: 0,
        }
    }

    pub(super) fn file(&mut self, generation: u64) -> io::Result<Arc<File>> {
        if let Some(file) = self.files.get(&generation) {
            return Ok(Arc::clone(file));
        }
        if self.files.len() >= FILE_CACHE {
            self.files.clear();
        }
        let path = disk::checkpoint_path(&self.root, generation);
        let file = Arc::new(disk::regular_file(&path).map_err(converted)?);
        self.files.insert(generation, Arc::clone(&file));
        Ok(file)
    }

    /// Fetches one block, reporting whether it came from stable media.
    fn block(&mut self, reference: Ref) -> io::Result<(Arc<[u8; PAGE_BYTES]>, bool)> {
        let key = (reference.generation, reference.block);
        if let Some(cached) = self.blocks.get(&key) {
            if cached.hash != reference.hash {
                return Err(damaged("checkpoint block digest mismatch"));
            }
            return Ok((Arc::clone(&cached.bytes), false));
        }
        let file = self.file(reference.generation)?;
        let offset = reference
            .block
            .checked_mul(PAGE)
            .ok_or_else(|| damaged("checkpoint block offset overflows"))?;
        let mut block = Box::new([0; PAGE_BYTES]);
        file.read_exact_at(&mut block[..], offset)?;
        if map::hash(&block[..]) != reference.hash {
            return Err(damaged("checkpoint block digest mismatch"));
        }
        self.reads += PAGE;
        if self.blocks.len() >= BLOCK_CACHE {
            self.blocks.clear();
        }
        let block: Arc<[u8; PAGE_BYTES]> = Arc::from(block);
        self.blocks.insert(
            key,
            CachedBlock {
                hash: reference.hash,
                bytes: Arc::clone(&block),
            },
        );
        Ok((block, true))
    }

    fn order(&self, parent: Option<&Ref>, reference: Ref) -> io::Result<()> {
        if reference.generation > self.ceiling {
            return Err(damaged("checkpoint reference points at a newer generation"));
        }
        if let Some(parent) = parent
            && (reference.generation > parent.generation
                || (reference.generation == parent.generation && reference.block >= parent.block))
        {
            return Err(damaged(
                "checkpoint block reference is not a back reference",
            ));
        }
        Ok(())
    }

    /// Reads a map node and proves it belongs at `(level, index)`.
    pub(super) fn node(
        &mut self,
        parent: Option<&Ref>,
        reference: &Ref,
        level: u8,
        index: u64,
    ) -> io::Result<Node> {
        if reference.kind != Kind::Map || reference.level != level || reference.index != index {
            return Err(damaged(
                "checkpoint map reference has the wrong type or index",
            ));
        }
        self.order(parent, *reference)?;
        let (bytes, fetched) = self.block(*reference)?;
        if fetched {
            self.map_reads += 1;
        }
        Node::decode(&bytes)
            .filter(|node| node.matches_position(level, index))
            .ok_or_else(|| damaged("checkpoint map node is damaged or out of position"))
    }

    /// Reads a catalog page block; the caller proves it belongs to `page`.
    pub(super) fn data(
        &mut self,
        parent: Option<&Ref>,
        reference: &Ref,
        page: u64,
    ) -> io::Result<Arc<[u8; PAGE_BYTES]>> {
        if reference.kind != Kind::Data || reference.level != 0 || reference.index != page {
            return Err(damaged(
                "checkpoint page reference has the wrong type or index",
            ));
        }
        self.order(parent, *reference)?;
        Ok(self.block(*reference)?.0)
    }
}

fn converted(error: Error) -> io::Error {
    match error {
        Error::Io(error) => error,
        Error::Corrupt(reason) | Error::Invalid(reason) => damaged(reason),
        other => io::Error::other(other.to_string()),
    }
}

/// An unpublished generation file, written through a distinct pending name.
pub(super) struct Pending {
    file: File,
    path: PathBuf,
    next: u64,
}

impl Pending {
    pub(super) fn create(path: PathBuf) -> io::Result<Self> {
        Ok(Self {
            file: disk::fresh_file(&path)?,
            path,
            next: 1,
        })
    }

    /// Appends one block; block 0 stays reserved for the header.
    pub(super) fn put(&mut self, bytes: &[u8; PAGE_BYTES]) -> io::Result<u64> {
        let block = self.next;
        self.file.write_all_at(bytes, block * PAGE)?;
        self.next += 1;
        Ok(block)
    }

    pub(super) fn end(&self) -> u64 {
        self.next * PAGE
    }

    /// Syncs, atomically publishes the pending file and syncs the directory.
    pub(super) fn seal(
        self,
        dir: &Path,
        final_path: &Path,
        header: &[u8; PAGE_BYTES],
    ) -> Result<[u8; 32]> {
        let Self { file, path, next } = self;
        let end = next * PAGE;
        file.write_all_at(header, 0)?;
        if file.metadata()?.len() != end {
            return Err(Error::Storage(
                "indexed checkpoint file ended at the wrong length".into(),
            ));
        }
        file.sync_all()?;
        drop(file);
        fs::rename(path, final_path)?;
        disk::sync_dir(dir)?;
        Ok(map::hash(header))
    }
}

/// Distinct unpublished name for one generation pack.
pub(super) fn pending_path(root: &Path, generation: u64) -> PathBuf {
    root.join(format!("checkpoint-{generation:020}.indexed-pending"))
}
