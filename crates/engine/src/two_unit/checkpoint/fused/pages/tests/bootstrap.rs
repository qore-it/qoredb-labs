use std::fs;
use std::io;

use super::super::map::PAGE;
use super::super::store::pending_path;
use super::support::*;
use crate::Error;
use crate::two_unit::checkpoint::disk;

#[test]
fn bootstrap_streams_the_closed_flat_generation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let len = 200 * PAGE;
    let check = super::super::bootstrap(root, flat(root, len, 11)).unwrap();
    assert_eq!(check.generation, 0);
    assert_eq!(check.len, len);
    assert_eq!(check.through, 0);

    let reader = open(root, check).expect("bootstrapped generation opens");
    assert_eq!(reader.generation(), 0);
    assert_eq!(read_all(&reader), pattern(len, 11));

    let pack = fs::metadata(disk::checkpoint_path(root, 0)).unwrap().len();
    assert_eq!(pack % PAGE, 0);
    assert!(pack < len, "zero pages are not copied into the pack");
    assert!(!pending_path(root, 0).exists());

    // A hole costs no catalog bytes once its map path is cached.
    let (holes, _) = read(&reader, 3 * PAGE, 7).unwrap();
    assert_eq!(holes, vec![0; 7]);
    let (holes, fetched) = read(&reader, 3 * PAGE, 7).unwrap();
    assert_eq!(holes, vec![0; 7]);
    assert_eq!(fetched, 0);
    assert!(read(&reader, len, 1).is_err());
}

#[test]
fn bootstrap_keeps_a_partial_boundary_page_exact() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let check = super::super::bootstrap(root, flat(root, LEN, 11)).unwrap();
    let reader = open(root, check).unwrap();
    assert_eq!(read_all(&reader), pattern(LEN, 11));
    assert_eq!(reader.len(), LEN);
    let (tail, _) = read(&reader, LEN - 9, 9).unwrap();
    assert_eq!(tail, pattern(LEN, 11)[(LEN - 9) as usize..].to_vec());
    let beyond = read(&reader, LEN - 9, 10).unwrap_err();
    assert_eq!(beyond.kind(), io::ErrorKind::UnexpectedEof);
}

#[test]
fn damaged_flat_image_is_never_converted() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let flat = flat(root, LEN, 1);
    let path = disk::checkpoint_path(root, 0);
    let mut bytes = fs::read(&path).unwrap();
    bytes[200] ^= 0x01;
    fs::write(&path, &bytes).unwrap();
    let error = super::super::bootstrap(root, flat).unwrap_err();
    assert!(matches!(error, Error::Corrupt(_)));
    assert_eq!(fs::read(&path).unwrap(), bytes, "the flat image is intact");
    assert!(!pending_path(root, 0).exists());
}

#[test]
fn an_indexed_pack_is_not_bootstrapped_twice() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let check = super::super::bootstrap(root, flat(root, LEN, 3)).unwrap();
    let again = super::super::bootstrap(root, check);
    assert!(matches!(again, Err(Error::Invalid(_))));
    assert_eq!(
        fs::metadata(disk::checkpoint_path(root, 0)).unwrap().len() % PAGE,
        0
    );
    assert_eq!(read_all(&open(root, check).unwrap()), pattern(LEN, 3));
}
