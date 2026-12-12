use std::fs;
use std::io;
use std::os::unix::fs::FileExt;

use super::super::map;
use super::super::map::{Header, PAGE, slot};
use super::super::store::Source;
use super::support::*;
use crate::Error;
use crate::two_unit::checkpoint::disk;
use crate::two_unit::checkpoint::image::PAGE_BYTES;

#[test]
fn missing_or_damaged_generation_selects_the_older_checkpoint() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 2)).unwrap();
    let pages = map::page_count(LEN).unwrap();
    let built = append(root, base, 1, &delta(LEN, pages, vec![])).unwrap();
    let path = disk::checkpoint_path(root, 1);

    // A rotation with no changed pages still opens and copies no data.
    assert_eq!(built.data_blocks_written, 0);
    assert_eq!(built.map_blocks_written, 1, "only the root is rewritten");
    assert_eq!(read_all(&open(root, built.check).unwrap()), pattern(LEN, 2));

    let pack = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(open(root, built.check).is_none());
    assert!(
        open(root, base).is_some(),
        "the older checkpoint still serves"
    );

    let mut damaged = pack.clone();
    damaged[10] ^= 0xFF;
    fs::write(&path, &damaged).unwrap();
    assert!(open(root, built.check).is_none(), "header digest mismatch");

    fs::write(&path, &pack[..PAGE as usize]).unwrap();
    assert!(open(root, built.check).is_none(), "wrong physical geometry");

    let mut forged = pack.clone();
    forged[0] = b'X';
    fs::write(&path, &forged).unwrap();
    assert!(open(root, built.check).is_none(), "damaged header");
}

#[test]
fn damaged_page_fails_closed_without_hiding_its_neighbours() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let full = pattern(LEN, 4);
    let base = super::super::bootstrap(root, flat(root, LEN, 4)).unwrap();
    let pages = map::page_count(LEN).unwrap();
    let mut changed = page_bytes(&full, 6);
    changed[3] = 0x42;
    let built = append(root, base, 1, &delta(LEN, pages, vec![(6, changed)])).unwrap();

    let target = locate(root, built.check, 6);
    let file = fs::OpenOptions::new()
        .write(true)
        .open(disk::checkpoint_path(root, 1))
        .unwrap();
    file.write_all_at(&[0xAA], target.block * PAGE + 9).unwrap();
    drop(file);

    let reader = open(root, built.check).expect("header alone still opens");
    let error = read(&reader, 6 * PAGE, PAGE_BYTES).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    let (other, _) = read(&reader, 5 * PAGE, PAGE_BYTES).unwrap();
    assert_eq!(other, full[5 * PAGE as usize..6 * PAGE as usize].to_vec());
}

#[test]
fn header_geometry_is_checked_before_a_generation_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 8)).unwrap();
    let path = disk::checkpoint_path(root, 0);
    let mut bytes = header_bytes(&fs::File::open(&path).unwrap());

    // Claim one extra block without extending the file.
    let end = u64::from_le_bytes(bytes[64..72].try_into().unwrap());
    bytes[64..72].copy_from_slice(&(end + PAGE).to_le_bytes());
    fs::OpenOptions::new()
        .write(true)
        .open(&path)
        .unwrap()
        .write_all_at(&bytes, 0)
        .unwrap();
    let forged = crate::two_unit::checkpoint::disk::Checkpoint {
        header_sha256: map::hash(&bytes),
        ..base
    };
    assert!(open(root, forged).is_none());
}

#[test]
fn map_nodes_are_bound_to_their_position() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 4)).unwrap();
    let file = disk::regular_file(&disk::checkpoint_path(root, 0)).unwrap();
    let header = Header::decode(&header_bytes(&file)).unwrap();
    let root_node = node_at(&file, header.root);
    let middle = root_node.entry(slot(0));
    let middle_node = node_at(&file, middle);
    let leaf = middle_node.entry(slot(0));

    let mut source = Source::new(root, 0);
    assert!(
        source.node(Some(&middle), &leaf, 0, 1).is_err(),
        "wrong index"
    );
    assert!(
        source.node(Some(&middle), &leaf, 1, 0).is_err(),
        "wrong level"
    );
    assert!(
        source.node(Some(&leaf), &header.root, 2, 0).is_err(),
        "forward reference"
    );
    assert!(source.node(Some(&middle), &leaf, 0, 0).is_ok());
    assert_eq!(base.generation, 0);
}

#[test]
fn cached_bytes_do_not_bypass_a_different_expected_digest() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 4)).unwrap();
    let reference = locate(root, base, 6);
    let mut source = Source::new(root, base.generation);
    assert!(source.data(None, &reference, 6).is_ok());
    let mut mismatched = reference;
    mismatched.hash[0] ^= 1;
    let error = source.data(None, &mismatched, 6).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
}

#[test]
fn refusals_are_explicit() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let base = super::super::bootstrap(root, flat(root, LEN, 7)).unwrap();
    let pages = map::page_count(LEN).unwrap();

    assert!(matches!(
        super::super::append(
            root,
            base,
            base.generation,
            1,
            [0; 32],
            &delta(LEN, pages, vec![])
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        super::super::append(
            root,
            base,
            map::MAX_GENERATIONS,
            1,
            [0; 32],
            &delta(LEN, pages, vec![])
        ),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        append(
            root,
            base,
            1,
            &delta(map::MAX_PACK_BYTES * 4, pages, vec![])
        ),
        Err(Error::Limit(_))
    ));
    assert!(matches!(
        append(
            root,
            base,
            1,
            &delta(
                LEN,
                pages,
                vec![
                    (2, Box::new([1; PAGE_BYTES])),
                    (1, Box::new([1; PAGE_BYTES])),
                ]
            )
        ),
        Err(Error::Invalid(_))
    ));
    assert!(matches!(
        append(
            root,
            base,
            1,
            &delta(LEN, pages, vec![(pages, Box::new([1; PAGE_BYTES]))])
        ),
        Err(Error::Invalid(_))
    ));
}
