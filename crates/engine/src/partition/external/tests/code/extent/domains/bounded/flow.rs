use super::*;
use crate::{DomainFlow, DomainFlowMode as Mode};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    thread,
};

fn transfer(
    db: &DomainStore,
    mode: Mode,
    after: u64,
    worker: impl FnOnce(UnixStream) + Send,
) -> Result<DomainFlow> {
    let (owner, peer) = UnixStream::pair()?;
    thread::scope(|scope| {
        let child = scope.spawn(move || worker(peer));
        let result = db.repairer().resume_flow(1, 2, after, mode, owner);
        child.join().unwrap();
        result
    })
}

fn run(db: &DomainStore, root: &Path, mode: Mode, after: u64) -> Result<DomainFlow> {
    transfer(db, mode, after, |peer| {
        let _ = mode.serve(&root.join("domains"), 1, &peer, &peer);
    })
}

#[test]
fn same_repaired_bytes_cross_the_socket_only_for_the_raw_control() {
    for mode in [Mode::Raw, Mode::Digest] {
        let dir = setup_domain(RecoveryMode::Scan, 4);
        let root = dir.path();
        let token = enroll(root, 4);
        hide(root, 2, false);
        clear(root, 1);
        let first = indexed(root, 4, &token)
            .unwrap()
            .repairer()
            .repair(1, 2, 0, 1)
            .unwrap();
        let db = indexed(root, 4, &token).unwrap();
        let report = run(&db, root, mode, 10).unwrap();
        let suffix = report.resume.suffix.unwrap();
        assert_eq!(
            first.written_bytes + suffix.written_bytes,
            db.layout().group_bytes
        );
        assert_eq!(report.resume.prefix.read_bytes, first.written_bytes);
        let check = run(&db, root, mode, 18).unwrap();
        assert!(check.resume.suffix.is_none());
        assert_eq!(check.resume.verified_ranges, 16);
        let facts = check.wire;
        let files = check.resume.prefix.files;
        assert_eq!(facts.requests as u64, files);
        assert_eq!(facts.media_bytes, db.layout().group_bytes);
        assert_eq!(facts.request_bytes, 80 + 45 * files);
        assert_eq!(
            facts.reply_bytes,
            32 + if mode == Mode::Raw {
                facts.media_bytes
            } else {
                32 * files
            }
        );
        let again = run(&db, root, mode, 18).unwrap();
        assert_ne!(facts.transcript, again.wire.transcript);
        assert_ne!(facts.nonce, again.wire.nonce);
        assert_eq!(check.resume.prefix, again.resume.prefix);
        assert_eq!(point(db.reader(), 15).unwrap(), "original 15");
    }
}

#[test]
fn an_equal_copy_cannot_stand_in_for_the_bound_target() {
    let dir = setup_domain(RecoveryMode::AllocatorSnapshot, 4);
    let root = dir.path();
    let token = enroll(root, 4);
    let copy = root.join("other");
    for slot in [2, 3] {
        let dst = copy.join("domains").join(format!("slot-{slot}"));
        fs::create_dir_all(&dst).unwrap();
        for f in fs::read_dir(slot_of(root, slot)).unwrap() {
            let f = f.unwrap();
            fs::copy(f.path(), dst.join(f.file_name())).unwrap();
        }
    }
    for mode in [Mode::Digest, Mode::Raw] {
        let db = indexed(root, 4, &token).unwrap();
        assert!(matches!(
            run(&db, &copy, mode, 18),
            Err(Error::Corrupt("incomplete target reader transcript"))
        ));
        assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn failed_target_readers_and_changed_files_never_complete() {
    let dir = setup_domain(RecoveryMode::Scan, 4);
    let root = dir.path();
    let token = enroll(root, 4);
    for mode in [Mode::Raw, Mode::Digest] {
        let db = indexed(root, 4, &token).unwrap();
        assert!(
            transfer(&db, mode, 18, |mut peer| {
                let mut start = [0; 125];
                peer.read_exact(&mut start).unwrap();
                peer.write_all(&[0; 8]).unwrap();
            })
            .is_err()
        );
        assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    }
    let file = fs::read_dir(slot_of(root, 2))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    damage(&file);
    for mode in [Mode::Raw, Mode::Digest] {
        let db = indexed(root, 4, &token).unwrap();
        assert!(matches!(
            run(&db, root, mode, 18),
            Err(Error::Corrupt("target reader rejected previous file"))
        ));
        assert!(matches!(db.reader().info(), Err(Error::NeedsRecovery)));
    }
}

#[test]
fn cached_response_cannot_close_another_session() {
    let dir = setup_domain(RecoveryMode::Scan, 4);
    let root = dir.path();
    let token = enroll(root, 4);
    let db = indexed(root, 4, &token).unwrap();
    let mut prior = Vec::new();
    let first = transfer(&db, Mode::Digest, 18, |mut peer| {
        let mut command = [0; 125];
        peer.read_exact(&mut command).unwrap();
        Mode::Digest
            .serve(&root.join("domains"), 1, command.as_slice(), &mut prior)
            .unwrap();
        peer.write_all(&prior[..32]).unwrap();
    });
    assert!(first.is_err());
    drop(db);
    let db = indexed(root, 4, &token).unwrap();
    let replay = transfer(&db, Mode::Digest, 18, |mut peer| {
        peer.read_exact(&mut [0; 125]).unwrap();
        peer.write_all(&prior[..32]).unwrap();
    });
    assert!(matches!(
        replay,
        Err(Error::Corrupt("target reader rejected previous file"))
    ));
}

#[test]
fn file_reader_rejects_cross_group_bad_length_wrong_ordinal_and_truncation() {
    let dir = setup_domain(RecoveryMode::Scan, 4);
    let root = dir.path().join("domains");
    let mut request = [0u8; 125];
    request[..7].copy_from_slice(b"QTF1\x01\x01\x02");
    request[79] = 18;
    request[84] = 2;
    request[92] = 1;
    for (offset, byte) in [
        (0, 0),
        (4, 0),
        (5, 3),
        (6, 1),
        (7, 1),
        (79, 0),
        (83, 1),
        (84, 7),
        (85, 1),
        (92, 0),
    ] {
        let mut wrong = request;
        wrong[offset] = byte;
        let mut out = Vec::new();
        assert!(matches!(
            Mode::Digest.serve(&root, 1, wrong.as_slice(), &mut out),
            Err(Error::Invalid(_))
        ));
        assert!(out.is_empty());
    }
    for end in [0, 79, 80, 81, 124] {
        assert!(
            Mode::Digest
                .serve(&root, 1, &request[..end], Vec::new())
                .is_err()
        );
    }
}
