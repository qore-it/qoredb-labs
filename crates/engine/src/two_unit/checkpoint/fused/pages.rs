//! Indexed checkpoint generations: a rotation reuses the unchanged catalog
//! pages of its base instead of copying the cold image.
//!
//! Each generation is one `checkpoint-<generation>.qdb` pack holding a 4 KiB
//! authenticated header, the data pages it added and the map paths it copied.
//! `Checkpoint.len` stays the logical catalog length; the header binds the
//! physical end, the root map pointer and the checkpoint anchor.
//!
//! The delta contract is page based: `preserve_pages` counts the leading pages
//! that may still be served from the base generation, including a partial
//! boundary page (`base_valid.div_ceil(4096)`); pages at or above it take their
//! content only from `changes`, so a page dropped by truncation reads as zero on
//! regrowth instead of returning stale bytes. `changes` is sorted by logical
//! page number and overrides the preserved reference for that page; a listed
//! all-zero page is a hole. A partial final page is zero-filled past `len`; when
//! a shrink cuts into a preserved page this module re-materializes it from the
//! base so its tail cannot resurrect.

use std::path::Path;

use super::super::disk::Checkpoint;
use super::super::image::{Delta, PAGE_BYTES};
use crate::Result;

mod bootstrap;
mod build;
mod map;
mod reader;
mod store;

#[cfg(test)]
mod tests;

pub(super) use reader::Reader;

/// Physical cost of one rotation, reported so catalog I/O stays visible.
pub(super) struct Built {
    pub(super) check: Checkpoint,
    pub(super) map_reads: u64,
    pub(super) map_blocks_written: u64,
    pub(super) data_blocks_written: u64,
    /// Old header plus every old block read, including a boundary page.
    pub(super) read_bytes: u64,
    /// Bytes of the sealed generation pack.
    pub(super) written_bytes: u64,
}

/// Converts the closed flat generation once through a distinct pending file.
pub(super) fn bootstrap(root: &Path, flat: Checkpoint) -> Result<Checkpoint> {
    bootstrap::bootstrap(root, flat)
}

/// Opens the selected generation; `None` means missing, damaged or the wrong
/// physical geometry, so the caller may select an older checkpoint.
pub(super) fn open(
    root: &Path,
    check: Checkpoint,
    header_reads: &mut u64,
) -> Result<Option<Reader>> {
    reader::open(root, check, header_reads)
}

/// Advances one generation by writing only the changed pages and map paths.
pub(super) fn append(
    root: &Path,
    base: Checkpoint,
    generation: u64,
    tip: u64,
    anchor: [u8; 32],
    delta: &Delta,
) -> Result<Built> {
    build::append(root, base, generation, tip, anchor, delta)
}

const _: () = assert!(PAGE_BYTES == 4096);
const _: () = assert!(std::mem::size_of::<map::Ref>() <= 64);
