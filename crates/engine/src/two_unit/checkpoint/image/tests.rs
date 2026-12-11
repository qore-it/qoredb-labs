use std::fs::File;
use std::io;

use redb::{Database, ReadableDatabase, StorageBackend, TableDefinition};

use super::super::{MAX_DELTA_BYTES, MAX_IMAGE_BYTES};
use super::{Change, HEADER_RESERVE_BYTES, Image, PAGE_BYTES, WRITE_BYTES};

fn open_image(contents: &[u8]) -> (tempfile::TempDir, Image) {
    open_image_len(contents, contents.len() as u64)
}

fn open_image_len(contents: &[u8], len: u64) -> (tempfile::TempDir, Image) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("checkpoint.qdb");
    std::fs::write(&path, contents).unwrap();
    let image = Image::new(File::open(&path).unwrap(), len).unwrap();
    (dir, image)
}

fn read_all(image: &Image) -> Vec<u8> {
    let mut out = vec![0u8; image.len().unwrap() as usize];
    image.read(0, &mut out).unwrap();
    out
}

fn pattern(pages: usize, fill: u8) -> Vec<u8> {
    let mut bytes = vec![fill; pages * PAGE_BYTES];
    for (index, page) in bytes.chunks_mut(PAGE_BYTES).enumerate() {
        page.fill(fill.wrapping_add(index as u8));
    }
    bytes
}

#[test]
fn serves_untouched_ranges_from_the_sealed_file() {
    let contents = pattern(3, 0x10);
    let (_dir, image) = open_image(&contents);

    assert_eq!(image.base_read_bytes(), 0);
    assert_eq!(image.len().unwrap(), contents.len() as u64);
    assert_eq!(read_all(&image), contents);
    assert_eq!(image.base_read_bytes(), contents.len() as u64);

    let mut page = vec![0u8; PAGE_BYTES];
    image.read(PAGE_BYTES as u64, &mut page).unwrap();
    assert_eq!(page, contents[PAGE_BYTES..2 * PAGE_BYTES]);
    assert_eq!(image.base_read_bytes(), 4 * PAGE_BYTES as u64);
}

#[test]
fn partial_writes_merge_base_pages_but_full_pages_do_not() {
    let contents = pattern(2, 0x20);
    let (_dir, image) = open_image(&contents);

    image.write(10, &[9, 9, 9, 9]).unwrap();
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    let mut first = vec![0u8; PAGE_BYTES];
    image.read(0, &mut first).unwrap();
    assert_eq!(&first[..10], &contents[..10]);
    assert_eq!(&first[10..14], &[9, 9, 9, 9]);
    assert_eq!(&first[14..], &contents[14..PAGE_BYTES]);
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    let (_dir, image) = open_image(&contents);
    image.write(0, &vec![0x5A; PAGE_BYTES]).unwrap();
    assert_eq!(image.base_read_bytes(), 0);
    let second = vec![0x5A; PAGE_BYTES];
    let mut page = vec![0u8; PAGE_BYTES];
    image.read(0, &mut page).unwrap();
    assert_eq!(page, second);
    assert_eq!(image.base_read_bytes(), 0);
}

#[test]
fn captures_ordered_raw_changes_until_drained() {
    let (_dir, image) = open_image(&vec![0x33; PAGE_BYTES]);

    image.write(0, &[1, 2, 3]).unwrap();
    image.write(PAGE_BYTES as u64, &[4]).unwrap();
    image.set_len(2 * PAGE_BYTES as u64).unwrap();
    assert_eq!(
        image.take_changes().unwrap(),
        vec![
            Change::Write {
                offset: 0,
                bytes: vec![1, 2, 3],
            },
            Change::Write {
                offset: PAGE_BYTES as u64,
                bytes: vec![4],
            },
            Change::Resize(2 * PAGE_BYTES as u64),
        ]
    );
    assert!(image.take_changes().unwrap().is_empty());
    assert_eq!(image.len().unwrap(), 2 * PAGE_BYTES as u64);

    image.write(0, &[]).unwrap();
    image.set_len(2 * PAGE_BYTES as u64).unwrap();
    assert!(image.take_changes().unwrap().is_empty());
}

#[test]
fn replay_applies_changes_without_recording_them() {
    let contents = vec![0x77; PAGE_BYTES];
    let (_dir, image) = open_image(&contents);

    image
        .apply(&Change::Resize(PAGE_BYTES as u64 + 10))
        .unwrap();
    image
        .apply(&Change::Write {
            offset: PAGE_BYTES as u64 + 5,
            bytes: vec![8, 9],
        })
        .unwrap();
    assert!(image.take_changes().unwrap().is_empty());
    assert_eq!(image.len().unwrap(), PAGE_BYTES as u64 + 10);

    let got = read_all(&image);
    assert_eq!(&got[..PAGE_BYTES], &contents[..]);
    assert_eq!(&got[PAGE_BYTES..PAGE_BYTES + 5], &[0; 5]);
    assert_eq!(&got[PAGE_BYTES + 5..PAGE_BYTES + 7], &[8, 9]);
    assert_eq!(&got[PAGE_BYTES + 7..], &[0; 3]);
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);
}

#[test]
fn replay_full_page_overwrites_avoid_base_reads() {
    let (_dir, image) = open_image(&vec![0u8; PAGE_BYTES]);

    image
        .apply(&Change::Write {
            offset: 0,
            bytes: vec![0x44; PAGE_BYTES],
        })
        .unwrap();
    assert_eq!(image.base_read_bytes(), 0);
    assert_eq!(read_all(&image), vec![0x44; PAGE_BYTES]);
    assert_eq!(image.base_read_bytes(), 0);

    image
        .apply(&Change::Write {
            offset: PAGE_BYTES as u64 - 1,
            bytes: vec![1, 2],
        })
        .unwrap();
    assert_eq!(image.base_read_bytes(), 0);
}

#[test]
fn replay_counts_partial_page_base_merges() {
    let (_dir, image) = open_image(&pattern(2, 0x60));

    image
        .apply(&Change::Write {
            offset: 5,
            bytes: vec![1],
        })
        .unwrap();
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    image
        .apply(&Change::Write {
            offset: PAGE_BYTES as u64,
            bytes: vec![0x33; PAGE_BYTES],
        })
        .unwrap();
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);
}

#[test]
fn truncating_discards_base_bytes_across_reextension() {
    let contents = pattern(3, 0x30);
    let (_dir, image) = open_image(&contents);

    image.set_len(PAGE_BYTES as u64).unwrap();
    image.set_len(3 * PAGE_BYTES as u64).unwrap();
    let got = read_all(&image);
    assert_eq!(&got[..PAGE_BYTES], &contents[..PAGE_BYTES]);
    assert!(got[PAGE_BYTES..].iter().all(|&byte| byte == 0));
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    image.set_len(0).unwrap();
    image.set_len(PAGE_BYTES as u64).unwrap();
    let mut zeroed = vec![0xFFu8; PAGE_BYTES];
    image.read(0, &mut zeroed).unwrap();
    assert!(zeroed.iter().all(|&byte| byte == 0));
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);
}

#[test]
fn truncating_a_dirty_page_zeroes_its_discarded_tail() {
    let (_dir, image) = open_image(&vec![0x66; PAGE_BYTES]);

    image.write(0, &vec![0x55; PAGE_BYTES]).unwrap();
    image.set_len(PAGE_BYTES as u64 / 2).unwrap();
    image.set_len(PAGE_BYTES as u64).unwrap();
    let got = read_all(&image);
    assert!(got[..PAGE_BYTES / 2].iter().all(|&byte| byte == 0x55));
    assert!(got[PAGE_BYTES / 2..].iter().all(|&byte| byte == 0));
    assert_eq!(image.base_read_bytes(), 0);

    image.write(PAGE_BYTES as u64 / 2 + 8, &[7, 7]).unwrap();
    let got = read_all(&image);
    assert!(
        got[PAGE_BYTES / 2..PAGE_BYTES / 2 + 8]
            .iter()
            .all(|&byte| byte == 0)
    );
    assert_eq!(&got[PAGE_BYTES / 2 + 8..PAGE_BYTES / 2 + 10], &[7, 7]);
    assert_eq!(image.base_read_bytes(), 0);
}

#[test]
fn sparse_extension_zeroes_the_gap_and_regrown_space() {
    let (_dir, image) = open_image(&vec![0x11; PAGE_BYTES]);

    image.write(2 * PAGE_BYTES as u64, &[7]).unwrap();
    assert_eq!(image.len().unwrap(), 2 * PAGE_BYTES as u64 + 1);
    assert_eq!(image.base_read_bytes(), 0);

    let got = read_all(&image);
    assert_eq!(&got[..PAGE_BYTES], &[0x11; PAGE_BYTES]);
    assert!(
        got[PAGE_BYTES..2 * PAGE_BYTES]
            .iter()
            .all(|&byte| byte == 0)
    );
    assert_eq!(got[2 * PAGE_BYTES], 7);
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    image.set_len(3 * PAGE_BYTES as u64).unwrap();
    let mut regrown = vec![0xFFu8; PAGE_BYTES];
    image.read(2 * PAGE_BYTES as u64, &mut regrown).unwrap();
    assert_eq!(regrown[0], 7);
    assert!(regrown[1..].iter().all(|&byte| byte == 0));
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);

    let (_dir, image) = open_image(&vec![0x22; 1000]);
    image.write(1001, &[7]).unwrap();
    let got = read_all(&image);
    assert_eq!(&got[..1000], &[0x22; 1000]);
    assert_eq!(got[1000], 0);
    assert_eq!(got[1001], 7);
    assert_eq!(image.base_read_bytes(), 1000);
}

#[test]
fn pending_delta_budget_refuses_before_mutating() {
    let (_dir, image) = open_image(&vec![0x11; PAGE_BYTES]);

    let fill = MAX_DELTA_BYTES - HEADER_RESERVE_BYTES - WRITE_BYTES;
    image.write(0, &vec![0xEE; fill]).unwrap();
    assert!(image.write(0, &[1]).is_err());

    let mut page = vec![0u8; PAGE_BYTES];
    image.read(0, &mut page).unwrap();
    assert!(page.iter().all(|&byte| byte == 0xEE));
    assert_eq!(image.take_changes().unwrap().len(), 1);
}

#[test]
fn oversized_ranges_are_rejected_without_mutation() {
    let (_dir, image) = open_image(&vec![0x11; PAGE_BYTES]);

    assert_eq!(
        image.set_len(MAX_IMAGE_BYTES + 1).unwrap_err().kind(),
        io::ErrorKind::InvalidInput
    );
    assert_eq!(image.len().unwrap(), PAGE_BYTES as u64);
    assert!(image.write(MAX_IMAGE_BYTES, &[1]).is_err());
    assert!(image.write(u64::MAX, &[1, 2]).is_err());
    assert!(image.write(0, &vec![0u8; MAX_DELTA_BYTES + 1]).is_err());
    assert!(image.take_changes().unwrap().is_empty());

    let mut out = [0u8; 2];
    assert_eq!(
        image
            .read(PAGE_BYTES as u64 - 1, &mut out)
            .unwrap_err()
            .kind(),
        io::ErrorKind::UnexpectedEof
    );
    assert_eq!(image.base_read_bytes(), 0);
    assert!(image.apply(&Change::Resize(MAX_IMAGE_BYTES + 1)).is_err());
    assert_eq!(image.len().unwrap(), PAGE_BYTES as u64);

    let mut page = vec![0u8; PAGE_BYTES];
    image.read(0, &mut page).unwrap();
    assert!(page.iter().all(|&byte| byte == 0x11));
}

#[test]
fn logical_length_shorter_than_the_file_keeps_the_tail_zero() {
    let contents = pattern(2, 0x40);
    let (_dir, image) = open_image_len(&contents, PAGE_BYTES as u64);

    image.set_len(2 * PAGE_BYTES as u64).unwrap();
    let got = read_all(&image);
    assert_eq!(&got[..PAGE_BYTES], &contents[..PAGE_BYTES]);
    assert!(got[PAGE_BYTES..].iter().all(|&byte| byte == 0));
    assert_eq!(image.base_read_bytes(), PAGE_BYTES as u64);
}

#[test]
fn a_shorter_file_than_the_claimed_image_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("checkpoint.qdb");
    std::fs::write(&path, [0x11; 16]).unwrap();
    let error = Image::new(File::open(&path).unwrap(), 17).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn clone_shares_the_speculative_view() {
    let (_dir, image) = open_image(&vec![0x11; PAGE_BYTES]);
    let clone = image.clone();

    clone.write(0, &[7]).unwrap();
    let mut first = [0u8; 1];
    image.read(0, &mut first).unwrap();
    assert_eq!(first, [7]);
    assert_eq!(image.take_changes().unwrap().len(), 1);
    assert_eq!(clone.base_read_bytes(), image.base_read_bytes());
}

const DATA: TableDefinition<&str, &str> = TableDefinition::new("data");

#[test]
fn redb_commits_replay_through_the_private_view() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("sealed.qdb");
    {
        let db = Database::create(&path).unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut table = tx.open_table(DATA).unwrap();
            table.insert("base", "kept").unwrap();
        }
        tx.commit().unwrap();
    }

    let len = std::fs::metadata(&path).unwrap().len();
    let image = Image::new(File::open(&path).unwrap(), len).unwrap();
    {
        let db = redb::Builder::new()
            .create_with_backend(image.clone())
            .unwrap();
        let tx = db.begin_write().unwrap();
        {
            let mut table = tx.open_table(DATA).unwrap();
            table.insert("tail", "added").unwrap();
        }
        tx.commit().unwrap();
    }

    let changes = image.take_changes().unwrap();
    assert!(!changes.is_empty());
    assert!(image.base_read_bytes() > 0);

    let replay = Image::new(File::open(&path).unwrap(), len).unwrap();
    for change in &changes {
        replay.apply(change).unwrap();
    }
    let mut builder = redb::Builder::new();
    builder.set_repair_callback(|session| session.abort());
    let db = builder.create_with_backend(replay).unwrap();
    let tx = db.begin_read().unwrap();
    let table = tx.open_table(DATA).unwrap();
    assert_eq!(table.get("base").unwrap().unwrap().value(), "kept");
    assert_eq!(table.get("tail").unwrap().unwrap().value(), "added");
}
