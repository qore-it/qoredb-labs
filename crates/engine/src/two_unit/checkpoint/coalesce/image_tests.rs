use std::fs::{self, File};

use redb::StorageBackend;

use super::super::image::{Change, Image};
use super::coalesce;

const PAGE: usize = 4096;

fn resize(len: usize) -> Change {
    Change::Resize(len as u64)
}

fn write(offset: usize, bytes: Vec<u8>) -> Change {
    Change::Write {
        offset: offset as u64,
        bytes,
    }
}

fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|index| seed.wrapping_add((index % 233) as u8).wrapping_mul(31))
        .collect()
}

fn transfer(base: &[u8], len: u64, changes: &[Change]) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("checkpoint.img");
    fs::write(&path, base).unwrap();
    let image = Image::new(File::open(&path).unwrap(), len).unwrap();
    for change in changes {
        image.apply(change).unwrap();
    }
    let mut out = vec![0u8; image.len().unwrap() as usize];
    image.read(0, &mut out).unwrap();
    out
}

fn check(base: &[u8], len: u64, changes: &[Change]) {
    assert_eq!(
        transfer(base, len, changes),
        transfer(base, len, &coalesce(changes).unwrap()),
        "len {len} base {} changes {changes:#?}",
        base.len()
    );
}

#[test]
fn image_transfers_match_raw_replay_across_page_boundaries() {
    let base = pattern(3 * PAGE, 0xC3);
    let cases = vec![
        vec![write(PAGE - 3, vec![1; 9])],
        vec![resize(PAGE + 7), write(PAGE - 2, vec![2; 11])],
        vec![
            write(2 * PAGE + 10, vec![3; 40]),
            resize(PAGE + 3),
            resize(3 * PAGE),
            write(0, vec![4; 5]),
        ],
        vec![resize(10), write(5, vec![5; 20]), resize(2 * PAGE)],
        vec![
            write(1, vec![6; PAGE + 2]),
            resize(PAGE),
            write(PAGE - 1, vec![7; 4]),
        ],
    ];
    for len in [0, 1, PAGE - 1, PAGE, PAGE + 1, 2 * PAGE, 3 * PAGE] {
        for changes in &cases {
            check(&base, len as u64, changes);
        }
    }
}

#[test]
fn image_transfers_do_not_resurrect_a_truncated_reextended_base() {
    let base = pattern(3 * PAGE, 0x5A);
    let changes = vec![
        write(PAGE - 4, vec![0xEE; 12]),
        resize(PAGE + 2),
        resize(3 * PAGE),
        write(PAGE - 6, vec![0x11; 3]),
    ];
    for len in [0, PAGE, PAGE + 2, 2 * PAGE, 3 * PAGE] {
        let got = transfer(&base, len as u64, &changes);
        assert_eq!(got.len(), 3 * PAGE);
        assert_eq!(&got[PAGE - 6..PAGE - 3], &[0x11; 3]);
        assert!(
            got[PAGE + 2..].iter().all(|&byte| byte == 0),
            "len {len} resurrected bytes"
        );
        let kept = len.min(PAGE - 6);
        assert_eq!(&got[..kept], &base[..kept]);
        check(&base, len as u64, &changes);
    }
}

fn next(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

#[test]
fn image_transfers_match_raw_replay_for_random_sequences() {
    let base = pattern(2 * PAGE, 0x21);
    let lengths = [0, 1, PAGE - 1, PAGE, PAGE + 1, 2 * PAGE];
    let mut state = 0xA5A5_0F0F_1234_5678;
    for _ in 0..250 {
        let count = 1 + (next(&mut state) % 12) as usize;
        let mut changes = Vec::with_capacity(count);
        for _ in 0..count {
            let value = next(&mut state);
            if value.is_multiple_of(3) {
                changes.push(Change::Resize(value % (3 * PAGE as u64)));
            } else {
                let offset = value % (2 * PAGE as u64);
                let len = 1 + (next(&mut state) % (PAGE as u64 + 8)) as usize;
                let bytes: Vec<u8> = (0..len).map(|_| next(&mut state) as u8).collect();
                changes.push(Change::Write { offset, bytes });
            }
        }
        let len = lengths[(next(&mut state) % lengths.len() as u64) as usize];
        check(&base, len as u64, &changes);
    }
}
