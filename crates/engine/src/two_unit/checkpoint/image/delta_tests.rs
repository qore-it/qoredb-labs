use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use redb::StorageBackend;

use super::super::MAX_IMAGE_BYTES;
use super::{BaseRead, Image, PAGE_BYTES};

/// Read-only base that records the bytes and attempts it served.
struct Probe {
    bytes: Vec<u8>,
    read_bytes: AtomicU64,
    calls: AtomicU64,
}

impl Probe {
    fn new(bytes: Vec<u8>) -> Arc<Self> {
        Arc::new(Self {
            bytes,
            read_bytes: AtomicU64::new(0),
            calls: AtomicU64::new(0),
        })
    }

    fn read_bytes(&self) -> u64 {
        self.read_bytes.load(Ordering::SeqCst)
    }

    fn calls(&self) -> u64 {
        self.calls.load(Ordering::SeqCst)
    }
}

impl BaseRead for Arc<Probe> {
    fn read_range_at(&self, offset: u64, out: &mut [u8]) -> io::Result<u64> {
        let start = offset as usize;
        let Some(bytes) = self.bytes.get(start..start + out.len()) else {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "probe ended before the requested range",
            ));
        };
        out.copy_from_slice(bytes);
        self.read_bytes
            .fetch_add(out.len() as u64, Ordering::SeqCst);
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(out.len() as u64)
    }
}

fn image(bytes: Vec<u8>, len: u64) -> (Arc<Probe>, Image) {
    let probe = Probe::new(bytes);
    let image = Image::with_base(Box::new(probe.clone()), len).unwrap();
    (probe, image)
}

fn pattern(pages: usize, fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; pages * PAGE_BYTES];
    for (index, page) in bytes.chunks_mut(PAGE_BYTES).enumerate() {
        page.fill(fill.wrapping_add(index as u8));
    }
    bytes
}

#[test]
fn aligned_base_preserves_pages_without_reading_it() {
    let contents = pattern(3, 0x10);
    let (probe, image) = image(contents.clone(), contents.len() as u64);

    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.len, contents.len() as u64);
    assert_eq!(delta.preserve_pages, 3);
    assert!(delta.changes.is_empty());
    assert_eq!(delta.boundary_read_bytes, 0);
    assert_eq!(probe.calls(), 0);
}

#[test]
fn partial_boundary_page_is_materialized_from_the_valid_prefix() {
    let contents = pattern(2, 0x20);
    let len = PAGE_BYTES as u64 + 100;
    let (probe, image) = image(contents.clone(), len);

    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.preserve_pages, 2);
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].0, 1);
    assert_eq!(
        &delta.changes[0].1[..100],
        &contents[PAGE_BYTES..PAGE_BYTES + 100]
    );
    assert!(delta.changes[0].1[100..].iter().all(|&byte| byte == 0));
    assert_eq!(delta.boundary_read_bytes, 100);
    assert_eq!(probe.read_bytes(), 100);
    assert_eq!(probe.calls(), 1);
    assert_eq!(image.base_read_bytes(), 100);
}

#[test]
fn dirty_boundary_page_is_not_materialized_twice() {
    let contents = pattern(2, 0x30);
    let (_probe, image) = image(contents.clone(), PAGE_BYTES as u64 + 64);

    image.write(PAGE_BYTES as u64 + 8, &[7, 7]).unwrap();
    assert_eq!(image.base_read_bytes(), 64);

    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.preserve_pages, 2);
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].0, 1);
    let page = &delta.changes[0].1;
    assert_eq!(&page[..8], &contents[PAGE_BYTES..PAGE_BYTES + 8]);
    assert_eq!(&page[8..10], &[7, 7]);
    assert_eq!(&page[10..64], &contents[PAGE_BYTES + 10..PAGE_BYTES + 64]);
    assert!(page[64..].iter().all(|&byte| byte == 0));
    assert_eq!(delta.boundary_read_bytes, 0);
    assert_eq!(image.base_read_bytes(), 64);
}

#[test]
fn shrink_then_regrow_zeroes_without_touching_the_base() {
    let contents = pattern(4, 0x40);
    let (probe, image) = image(contents.clone(), contents.len() as u64);

    image.set_len(PAGE_BYTES as u64 + 10).unwrap();
    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.len, PAGE_BYTES as u64 + 10);
    assert_eq!(delta.preserve_pages, 2);
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].0, 1);
    assert_eq!(
        &delta.changes[0].1[..10],
        &contents[PAGE_BYTES..PAGE_BYTES + 10]
    );
    assert!(delta.changes[0].1[10..].iter().all(|&byte| byte == 0));
    assert_eq!(probe.read_bytes(), 10);

    image.set_len(3 * PAGE_BYTES as u64).unwrap();
    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.len, 3 * PAGE_BYTES as u64);
    assert_eq!(delta.preserve_pages, 2);
    assert_eq!(delta.changes.len(), 1, "regrown pages stay absent");
    assert!(delta.changes[0].1[10..].iter().all(|&byte| byte == 0));
    assert_eq!(probe.read_bytes(), 20);
    assert_eq!(probe.calls(), 2);
}

#[test]
fn full_page_overlay_changes_without_reading_the_base() {
    let contents = pattern(2, 0x50);
    let (probe, image) = image(contents, 2 * PAGE_BYTES as u64);

    image.write(0, &[0xAA; PAGE_BYTES]).unwrap();
    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.preserve_pages, 2);
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].0, 0);
    assert!(delta.changes[0].1.iter().all(|&byte| byte == 0xAA));
    assert_eq!(delta.boundary_read_bytes, 0);
    assert_eq!(probe.calls(), 0);
    assert_eq!(image.base_read_bytes(), 0);
}

#[test]
fn sparse_extension_changes_only_the_written_page() {
    let contents = pattern(1, 0x80);
    let (probe, image) = image(contents, PAGE_BYTES as u64);

    image.write(2 * PAGE_BYTES as u64, &[7]).unwrap();
    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.len, 2 * PAGE_BYTES as u64 + 1);
    assert_eq!(delta.preserve_pages, 1);
    assert_eq!(delta.changes.len(), 1);
    assert_eq!(delta.changes[0].0, 2);
    assert_eq!(delta.changes[0].1[..2], [7, 0]);
    assert_eq!(probe.calls(), 0);
}

#[test]
fn changes_are_keyed_and_sorted_by_page_number() {
    let contents = pattern(4, 0x60);
    let (_probe, image) = image(contents, 4 * PAGE_BYTES as u64);

    image
        .write(3 * PAGE_BYTES as u64, &[3; PAGE_BYTES])
        .unwrap();
    image.write(0, &[1; PAGE_BYTES]).unwrap();
    image
        .write(2 * PAGE_BYTES as u64, &[2; PAGE_BYTES])
        .unwrap();

    let delta = image.checkpoint_delta().unwrap();
    let numbers: Vec<u64> = delta.changes.iter().map(|(number, _)| *number).collect();
    assert_eq!(numbers, vec![0, 2, 3]);
}

#[test]
fn delta_snapshots_dirty_pages_before_later_writes() {
    let contents = pattern(1, 0x70);
    let (_probe, image) = image(contents, PAGE_BYTES as u64);
    let clone = image.clone();

    clone.write(0, &[0x11; PAGE_BYTES]).unwrap();
    let first = clone.checkpoint_delta().unwrap();
    image.write(0, &[0x22; PAGE_BYTES]).unwrap();
    let second = image.checkpoint_delta().unwrap();

    assert!(first.changes[0].1.iter().all(|&byte| byte == 0x11));
    assert!(second.changes[0].1.iter().all(|&byte| byte == 0x22));
}

#[test]
fn empty_image_has_no_preserved_pages_or_changes() {
    let (_probe, image) = image(Vec::new(), 0);

    let delta = image.checkpoint_delta().unwrap();
    assert_eq!(delta.len, 0);
    assert_eq!(delta.preserve_pages, 0);
    assert!(delta.changes.is_empty());
    assert_eq!(delta.boundary_read_bytes, 0);
}

#[test]
fn an_indexed_base_is_bounded_by_the_image_limit() {
    let oversized = Image::with_base(Box::new(Probe::new(Vec::new())), MAX_IMAGE_BYTES + 1);
    assert_eq!(oversized.unwrap_err().kind(), io::ErrorKind::InvalidInput);
}
