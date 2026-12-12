use std::fs;

use super::super::map;
use super::super::map::PAGE;
use super::support::*;
use crate::two_unit::checkpoint::disk;
use crate::two_unit::checkpoint::image::PAGE_BYTES;

#[test]
fn rotation_writes_only_changed_pages_and_map_paths() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 5)).unwrap();
    let pages = map::page_count(LEN).unwrap();

    let mut changed = page_bytes(&pattern(LEN, 5), 7);
    changed[100] ^= 0xFF;
    let built = append(root, base, 1, &delta(LEN, pages, vec![(7, changed)])).unwrap();

    assert_eq!(built.data_blocks_written, 1);
    assert_eq!(built.map_blocks_written, 3, "leaf, middle and root");
    assert_eq!(built.map_reads, 3);
    assert!(built.map_reads <= 3 * (1 + 1));
    assert_eq!(built.read_bytes, PAGE + built.map_reads * PAGE);
    assert_eq!(
        built.written_bytes,
        PAGE * (1 + built.data_blocks_written + built.map_blocks_written)
    );
    assert_eq!(built.check.len, LEN);
    assert_eq!(built.check.through, 10);

    let reader = open(root, built.check).expect("rotation opens");
    let mut expected = pattern(LEN, 5);
    expected[(7 * PAGE) as usize + 100] ^= 0xFF;
    assert_eq!(read_all(&reader), expected);

    // The base generation still serves its own bytes unchanged.
    assert_eq!(read_all(&open(root, base).unwrap()), pattern(LEN, 5));
    assert!(fs::metadata(disk::checkpoint_path(root, 0)).unwrap().len() > PAGE);
}

#[test]
fn truncation_drops_by_subtree_and_regrowth_stays_zero() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let full = pattern(LEN, 3);
    let base = super::super::bootstrap(root, flat(root, LEN, 3)).unwrap();

    let short = 5 * PAGE + 100;
    let mut boundary = page_bytes(&full, 5);
    boundary[100..].fill(0);
    let first = append(root, base, 1, &delta(short, 5, vec![(5, boundary)])).unwrap();
    assert_eq!(first.data_blocks_written, 1, "the partial boundary page");
    assert_eq!(first.check.len, short);

    let reader = open(root, first.check).unwrap();
    assert_eq!(read_all(&reader), full[..short as usize].to_vec());
    assert!(read(&reader, short, 1).is_err());
    assert_eq!(
        read(&reader, short - 1, 1).unwrap().0,
        vec![full[short as usize - 1]]
    );

    let regrow = delta(LEN, 5, vec![(5, Box::new([0; PAGE_BYTES]))]);
    let second = append(root, first.check, 2, &regrow).unwrap();
    assert_eq!(second.check.len, LEN);
    let reader = open(root, second.check).unwrap();
    let bytes = read_all(&reader);
    assert_eq!(&bytes[..5 * PAGE as usize], &full[..5 * PAGE as usize]);
    assert_eq!(
        &bytes[5 * PAGE as usize..],
        vec![0; (LEN - 5 * PAGE) as usize]
    );
}

#[test]
fn truncation_into_a_preserved_page_zeroes_its_tail() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let len = 11 * PAGE + 777;
    let full = pattern(len, 12);
    let base = super::super::bootstrap(root, flat(root, len, 12)).unwrap();
    let pages = map::page_count(len).unwrap();

    // The base still keeps every page, but the last one is cut to 50 bytes.
    let short = 11 * PAGE + 50;
    let cut = delta(short, pages, vec![]);
    let built = append(root, base, 1, &cut).unwrap();
    assert_eq!(built.data_blocks_written, 1, "the boundary page is rebuilt");
    assert_eq!(built.map_reads, 3);
    assert_eq!(built.read_bytes, PAGE + 4 * PAGE, "map plus boundary page");
    let reader = open(root, built.check).unwrap();
    assert_eq!(read_all(&reader), full[..short as usize].to_vec());

    // Regrowing reuses that preserved page, so its old tail cannot return.
    let grow = delta(len, pages, vec![]);
    let regrown = append(root, built.check, 2, &grow).unwrap();
    assert_eq!(regrown.data_blocks_written, 0);
    let reader = open(root, regrown.check).unwrap();
    let bytes = read_all(&reader);
    assert_eq!(bytes.len() as u64, len);
    assert_eq!(&bytes[..short as usize], &full[..short as usize]);
    assert_eq!(&bytes[short as usize..], vec![0; (len - short) as usize]);
}

#[test]
fn partial_boundary_survives_an_equal_length_rotation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let full = pattern(LEN, 9);
    let base = super::super::bootstrap(root, flat(root, LEN, 9)).unwrap();
    let pages = map::page_count(LEN).unwrap();
    let mut changed = page_bytes(&full, 1);
    changed[5] = 0x7E;
    let built = append(root, base, 1, &delta(LEN, pages, vec![(1, changed)])).unwrap();
    let reader = open(root, built.check).unwrap();
    assert_eq!(reader.page_count(), pages);
    let mut expected = full.clone();
    expected[PAGE as usize + 5] = 0x7E;
    assert_eq!(read_all(&reader), expected);
}

#[test]
fn a_large_truncation_never_scans_the_dropped_tail() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let len = 200 * PAGE;
    let base = super::super::bootstrap(root, flat(root, len, 10)).unwrap();
    let keep = 20 * PAGE;
    let built = append(root, base, 1, &delta(keep, 20, vec![])).unwrap();
    assert_eq!(built.data_blocks_written, 0);
    assert_eq!(built.map_reads, 3, "root and one path only");
    assert_eq!(built.map_blocks_written, 3);
    let reader = open(root, built.check).unwrap();
    assert_eq!(reader.page_count(), 20);
    assert_eq!(
        read_all(&reader),
        pattern(len, 10)[..keep as usize].to_vec()
    );
    assert!(read(&reader, keep, 1).is_err());
}

#[test]
fn shrink_and_regrow_before_rotation_cannot_share_the_truncated_suffix() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let len = 200 * PAGE;
    let source = pattern(len, 11);
    let base = super::super::bootstrap(root, flat(root, len, 11)).unwrap();
    for (generation, preserve) in [(1, 20), (2, 64)] {
        let replacement = Box::new([0xAC; PAGE_BYTES]);
        let delta = delta(len, preserve, vec![(150, replacement.clone())]);
        let built = append(root, base, generation, &delta).unwrap();
        assert!(built.map_reads <= 3 * 2);
        assert!(built.map_blocks_written <= 3 * 2);
        assert_eq!(built.data_blocks_written, 1);
        let prefix = (preserve * PAGE) as usize;
        let mut expected = vec![0; len as usize];
        expected[..prefix].copy_from_slice(&source[..prefix]);
        let dirty = 150 * PAGE_BYTES;
        expected[dirty..dirty + PAGE_BYTES].copy_from_slice(&replacement[..]);
        assert_eq!(read_all(&open(root, built.check).unwrap()), expected);
    }
    assert_eq!(read_all(&open(root, base).unwrap()), source);
}

#[test]
fn unchanged_map_nodes_are_reused_not_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 1)).unwrap();
    let pages = map::page_count(LEN).unwrap();
    let source = pattern(LEN, 1);
    // Two pages inside one leaf keep exactly one path.
    let built = append(
        root,
        base,
        1,
        &delta(
            LEN,
            pages,
            vec![(4, page_bytes(&source, 4)), (5, page_bytes(&source, 5))],
        ),
    )
    .unwrap();
    assert_eq!(built.data_blocks_written, 2);
    assert_eq!(built.map_blocks_written, 3);
    assert_eq!(built.map_reads, 3);
}

#[test]
fn changed_page_bounds_hold_for_wide_rotations() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let len = 200 * PAGE;
    let base = super::super::bootstrap(root, flat(root, len, 6)).unwrap();
    let source = pattern(len, 6);
    for changed in [1u64, 40] {
        let updates: Vec<_> = (0..changed)
            .map(|page| (page * 3 + 1, page_bytes(&source, page * 3 + 1)))
            .collect();
        let built = append(root, base, 1, &delta(len, 200, updates)).unwrap();
        assert!(built.data_blocks_written <= changed);
        assert!(built.map_reads <= 3 * (changed + 1));
        assert!(built.map_blocks_written <= 3 * (changed + 1));
        assert_eq!(
            built.written_bytes,
            PAGE * (1 + built.data_blocks_written + built.map_blocks_written)
        );
        assert_eq!(read_all(&open(root, built.check).unwrap()), source);
    }
}
