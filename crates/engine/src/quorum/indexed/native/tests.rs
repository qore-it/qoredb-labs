use super::*;
use crate::quorum::indexed::tests::fixture;
use std::{
    fs::{self, File},
    os::unix::fs::FileExt,
};

fn tape(n: usize) -> (Image, Archive) {
    let image = fixture(1, n);
    let archive = Archive::build(&image, 0, Policy::Adaptive).unwrap();
    (image, archive)
}

fn encode_log(log: &Archive) -> Vec<u8> {
    let mut bytes = log.frames().unwrap().concat();
    bytes.extend(log.terminal().unwrap());
    bytes
}

fn query(text: &str) -> Query {
    Query {
        start: 0,
        end: 255,
        text: Some(text.to_owned()),
        select: Select::Latest,
    }
}

#[test]
fn checked_handoff_keeps_the_old_reader_until_the_new_seal_is_verified() {
    let (prior, old) = tape(2);
    let (next, new) = tape(3);
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("active");
    let candidate = dir.path().join("standby");
    let saved = dir.path().join("pinned");
    fs::write(&root, encode_log(&old)).unwrap();
    let handle = File::open(&root).unwrap();
    let pin = Archive::open(&handle, &prior.anchor, 0, Policy::Adaptive).unwrap();
    let (at, tail) = new.extension(&pin, 0).unwrap();
    assert_eq!(new.extension(&pin, 1), Err(Failure::Limit));
    assert_eq!(new.extension(&tape(1).1, 0), Err(Failure::Limit));
    fs::copy(&root, &candidate).unwrap();
    let staged = File::options()
        .read(true)
        .write(true)
        .open(&candidate)
        .unwrap();
    staged.write_all_at(&tail[..tail.len() - 1], at).unwrap();
    assert!(Archive::open(&staged, &next.anchor, 0, Policy::Adaptive).is_err());
    assert_eq!(pin.feed(16).unwrap().len(), 16);
    staged.write_all_at(&tail, at).unwrap();
    staged.sync_all().unwrap();
    let installed = Archive::open(&staged, &next.anchor, 0, Policy::Adaptive).unwrap();
    fs::rename(&root, &saved).unwrap();
    fs::rename(&candidate, &root).unwrap();
    assert_eq!(fs::read(&root).unwrap(), encode_log(&new));
    assert_eq!(pin.feed(24), Err(Failure::Stale));
    assert_eq!(pin.rank(16, &query("value-16")).unwrap().total, 0);
    assert_eq!(installed.rank(24, &query("value-16")).unwrap().total, 1);
    assert_eq!(pin.feed(16).unwrap(), installed.feed(16).unwrap());
    assert!(Archive::open(&handle, &next.anchor, 0, Policy::Adaptive).is_err());
}

#[test]
fn rehashed_filter_cannot_hide_a_match_and_another_members_file_is_not_a_vote() {
    let (image, log) = tape(1);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("raw");
    let mut frame = log.frames().unwrap().pop().unwrap();
    let mut seal = log.terminal().unwrap();
    let end = frame.len() - 64;
    frame[end - 1] ^= 1;
    let digest = hash(&frame[..end]);
    frame[end..].copy_from_slice(digest.as_bytes());
    seal[8..72].copy_from_slice(hash(&frame).as_bytes());
    frame.extend(seal);
    fs::write(&path, &frame).unwrap();
    let open = |id, p| Archive::open(&File::open(&path).unwrap(), &image.anchor, id, p);
    assert!(matches!(open(0, Policy::Adaptive), Err(Failure::Corrupt)));
    fs::write(&path, encode_log(&log)).unwrap();
    assert!(open(1, Policy::Adaptive).is_err());
    assert!(open(0, Policy::Sixteen).is_err());
    assert_eq!(
        open(0, Policy::Adaptive)
            .unwrap()
            .rank(8, &query("VALUE-7"))
            .unwrap()
            .total,
        1
    );
}

#[test]
fn interrupted_successor_only_selects_a_previous_complete_record() {
    let (_, log) = tape(3);
    let frames = log.frames().unwrap();
    let bytes = encode_log(&log);
    let first = frames[0].len();
    let second = first + frames[1].len();
    for boundary in [first + 1, first + 74, second - 1] {
        assert_eq!(
            log.recovery(&bytes[..boundary], first, 0).unwrap().selected,
            0
        );
        assert!(log.recovery(&bytes, boundary, 0).is_err());
    }
    let r = log.recovery(&bytes, second, 0).unwrap();
    assert_eq!((r.selected, r.unresolved), (8, 8));
    assert_eq!(log.recovery(&bytes, second, 1), Err(Failure::Limit));
    assert_eq!(log.recovery(&bytes, bytes.len(), 0).unwrap().selected, 24);
    assert_eq!(
        log.recovery(&bytes, bytes.len(), u64::MAX),
        Err(Failure::Limit)
    );
}

#[test]
fn exact_text_filters_false_candidates_and_preserves_whole_corpus_scores() {
    let (image, _) = tape(3);
    let log = Archive::build(&image, 0, Policy::Eight).unwrap();
    let first = log.rank(1, &query("value-0")).unwrap();
    let later = log.rank(19, &query("value-0 VALUE-0")).unwrap();
    assert_eq!(first.items[0].score.as_ref().unwrap().numerator, 4);
    assert_eq!(later.items[0].score.as_ref().unwrap().numerator, 4 * 19);
    assert_eq!(later.items[0].score.as_ref().unwrap().denominator, 8 * 19);
    let false_hit = (0..512)
        .map(|i| log.rank(24, &query(&format!("missing-{i}"))).unwrap())
        .find(|r| !r.positions.is_empty())
        .unwrap();
    assert!(false_hit.items.is_empty());
    assert!(
        log.rank(24, &query("value-1 value-2"))
            .unwrap()
            .items
            .is_empty()
    );
    assert!(log.rank(25, &query("absent")).is_err());
    assert!(log.rank(8, &query("   ")).is_err());
}
