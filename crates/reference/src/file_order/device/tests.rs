use super::run;
use qoredb_goals::order::file::{Io, Layout, Stamp};
use std::{fs, io, path::Path};
use tempfile::tempdir;

fn record(len: usize, tag: u8) -> Vec<u8> {
    (0..len)
        .map(|i| (i as u8).wrapping_mul(37).wrapping_add(tag).wrapping_add(1))
        .collect()
}

fn sample() -> (tempfile::TempDir, std::path::PathBuf) {
    let root = tempdir().unwrap();
    let dir = root.path().join("sample");
    fs::create_dir(&dir).unwrap();
    (root, dir)
}

fn expected(records: &[Vec<u8>]) -> Vec<u8> {
    records.iter().flatten().copied().collect()
}

fn assert_files(dir: &Path, expected: &[u8]) {
    for name in ["0.run", "1.run"] {
        let data = fs::read(dir.join(name)).unwrap();
        assert_eq!(data.len(), expected.len());
        assert_eq!(data.as_slice(), expected);
    }
}

fn assert_stamps(stamps: &[Stamp; 2], begin: u64, done: u64) {
    for (index, stamp) in stamps.iter().enumerate() {
        assert_eq!(stamp.member, index as u8);
        assert!(begin <= stamp.start_ns);
        assert!(stamp.start_ns <= stamp.returned_ns);
        assert!(stamp.returned_ns <= stamp.finish_ns);
        assert!(stamp.finish_ns <= done);
    }
}

fn assert_layout(layout: Layout, records: &[Vec<u8>]) {
    let (_root, dir) = sample();
    let timing = run(&dir, Io::Buffered, layout, records).unwrap();
    assert_eq!(timing.rounds.len(), records.len());
    assert_eq!(timing.setup_ns, timing.rounds[0].begin_ns);
    for (index, round) in timing.rounds.iter().enumerate() {
        assert_stamps(&round.cut, round.begin_ns, round.done_ns);
        match layout {
            Layout::Joint => assert!(round.body.is_none()),
            Layout::Split => {
                let body = round.body.expect("split body stamps");
                assert_stamps(&body, round.begin_ns, round.done_ns);
                for (stamp, cut) in body.iter().zip(round.cut.iter()) {
                    assert_eq!(stamp.member, cut.member);
                    assert!(stamp.finish_ns <= cut.start_ns);
                }
            }
        }
        if let Some(next) = timing.rounds.get(index + 1) {
            assert!(round.done_ns <= next.begin_ns);
        }
    }
    assert_files(&dir, &expected(records));
}

#[test]
fn buffered_joint_one_record() {
    assert_layout(Layout::Joint, &[record(20 * 1024, 1)]);
}

#[test]
fn buffered_joint_three_records() {
    assert_layout(
        Layout::Joint,
        &[
            record(24 * 1024, 1),
            record(20 * 1024, 2),
            record(24 * 1024, 3),
        ],
    );
}

#[test]
fn buffered_split_one_record() {
    assert_layout(Layout::Split, &[record(24 * 1024, 9)]);
}

#[test]
fn buffered_split_three_records() {
    assert_layout(
        Layout::Split,
        &[
            record(8 * 1024, 4),
            record(24 * 1024, 5),
            record(32 * 1024, 6),
        ],
    );
}

#[test]
fn rejects_bad_record_shapes() {
    let (_root, dir) = sample();
    let cases: Vec<Vec<Vec<u8>>> = vec![
        vec![],
        vec![record(8192, 1), record(8192, 2)],
        vec![
            record(8192, 1),
            record(8192, 2),
            record(8192, 3),
            record(8192, 4),
        ],
        vec![record(4096, 1)],
        vec![record(8193, 1)],
        vec![record(36 * 1024, 1)],
        vec![record(8192, 1), record(12 * 1024 + 1, 2), record(8192, 3)],
    ];
    for records in cases {
        let error = run(&dir, Io::Buffered, Layout::Joint, &records).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
    }
}

#[test]
fn rejects_existing_target_without_modifying_it() {
    let (_root, dir) = sample();
    let existing = dir.join("0.run");
    fs::write(&existing, b"keep me").unwrap();
    let records = [record(8192, 1)];
    let error = run(&dir, Io::Buffered, Layout::Joint, &records).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::AlreadyExists);
    assert_eq!(fs::read(&existing).unwrap().as_slice(), b"keep me");
    assert!(!dir.join("1.run").exists());
}

#[test]
fn rejects_missing_directory() {
    let root = tempdir().unwrap();
    let dir = root.path().join("missing");
    let records = [record(8192, 1)];
    let error = run(&dir, Io::Buffered, Layout::Joint, &records).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::NotFound);
}
