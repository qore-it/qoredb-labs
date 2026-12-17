use super::*;
use crate::quorum::indexed::tests::{copy, make};
use std::{
    fs,
    os::unix::fs::{FileExt, symlink},
};

#[test]
fn two_previous_runs_can_stand_alone_without_installing_the_pending_eight() {
    let closed = crate::quorum::indexed::tests::fixture(4, 2);
    let extended = make(4);
    assert_eq!(closed.records, extended.records[..2]);
    let mut prior = Reader::open(copy(&closed), &closed.anchor).unwrap();
    let later = Reader::open(copy(&extended), &extended.anchor).unwrap();
    let a = prior.protect(3, 7).unwrap();
    let b = later.protect(3, 7).unwrap();
    let old = tempfile::tempdir().unwrap();
    let new = tempfile::tempdir().unwrap();
    place(old.path(), &a);
    place(new.path(), &b);
    let book = a.selection.directory(old.path(), 2).unwrap();
    let x = book.attest(old.path(), 2).unwrap();
    let y = book.attest(old.path(), 3).unwrap();
    let z = book.attest(old.path(), 4).unwrap();
    let mut m = a.selection.mount(old.path(), &[&x, &y, &z]).unwrap();
    assert_eq!(m.tip().slot, 16);
    assert_eq!(m.feed(16), prior.feed(16));
    assert_eq!(m.feed(17), Err(Failure::Stale));
    assert_eq!(m.retry(16, 116, &extended.bindings[16].1), Ok(None));
    assert!(b.selection.mount(new.path(), &[&x, &y, &z]).is_err());
    let future = b
        .selection
        .directory(new.path(), 0)
        .unwrap()
        .attest(new.path(), 0)
        .unwrap();
    assert!(a.selection.mount(old.path(), &[&x, &y, &future]).is_err());
}

fn place(dir: &Path, b: &Bundle) {
    for role in 0..3 {
        fs::write(dir.join(format!("{role}.root")), &b.root).unwrap();
    }
    for (i, bytes) in b.packs.iter().enumerate() {
        fs::write(dir.join(format!("{i}.pack")), bytes).unwrap();
    }
}

#[test]
fn a_crashed_custodian_cannot_lend_its_old_verification_to_a_returning_reader() {
    use std::{os::unix::process::ExitStatusExt, process::Command};
    const CHILD: &str = "QDB_MOUNT_OWNER_CHILD";
    let image = make(4);
    let mut reader = Reader::open(copy(&image), &image.anchor).unwrap();
    let bundle = reader.protect(2, 7).unwrap();
    let selection = &bundle.selection;
    if let Some(dir) = std::env::var_os(CHILD) {
        let root = Path::new(&dir);
        let book = selection.directory(root, 1).unwrap();
        let x = book.attest(root, 1).unwrap();
        let y = book.attest(root, 3).unwrap();
        let mut m = selection.mount(root, &[&x, &y]).unwrap();
        m.audit().unwrap();
        assert_eq!(m.feed(24), reader.feed(24));
        fs::write(root.join("checked"), selection.digest).unwrap();
        std::process::abort();
    }
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    place(root, &bundle);
    for file in ["0.root", "2.root", "0.pack", "2.pack"] {
        fs::remove_file(root.join(file)).unwrap();
    }
    let name = concat!(
        module_path!(),
        "::a_crashed_custodian_cannot_lend_its_old_verification_to_a_returning_reader"
    );
    let result = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", name.split_once("::").unwrap().1])
        .env(CHILD, root)
        .current_dir(root)
        .output()
        .unwrap();
    assert_eq!(result.status.signal(), Some(6));
    assert_eq!(fs::read(root.join("checked")).unwrap(), selection.digest);
    let target = root.join("3.pack");
    let f = fs::OpenOptions::new().write(true).open(&target).unwrap();
    f.write_all_at(&[0; PAGE], 0).unwrap();
    f.sync_data().unwrap();
    let book = selection.directory(root, 1).unwrap();
    let x = book.attest(root, 1).unwrap();
    assert!(book.attest(root, 3).is_err());
    assert!(selection.mount(root, &[&x]).is_err());
    f.write_all_at(&bundle.packs[3][..PAGE], 0).unwrap();
    f.sync_data().unwrap();
    let y = book.attest(root, 3).unwrap();
    assert_eq!(y.verified_bytes(), bundle.packs[3].len() as u64);
    let mut recovered = selection.mount(root, &[&x, &y]).unwrap();
    let (id, raw) = &image.bindings[0];
    assert_eq!(
        recovered
            .retry(24, *id, raw)
            .unwrap()
            .unwrap()
            .receipt
            .sequence,
        1
    );
    recovered.audit().unwrap();
}

#[test]
fn every_quorum_of_holders_can_read_older_transcripts_and_reject_future_ones() {
    let image = make(4);
    let mut original = Reader::open(copy(&image), &image.anchor).unwrap();
    let before = original.point(15, 70, Select::Latest).unwrap();
    let after = original.point(24, 70, Select::Latest).unwrap();
    assert!(before.is_none() && after.is_some());
    for k in 1..=4 {
        let t = tempfile::tempdir().unwrap();
        let b = original.protect(k, 7).unwrap();
        place(t.path(), &b);
        let book = b.selection.directory(t.path(), 2).unwrap();
        let owners = (0..k + 2)
            .map(|role| book.attest(t.path(), role).unwrap())
            .collect::<Vec<_>>();
        for mask in 0..1 << owners.len() {
            let live = owners
                .iter()
                .enumerate()
                .filter_map(|(i, o)| (mask & (1 << i) != 0).then_some(o))
                .collect::<Vec<_>>();
            let result = b.selection.mount(t.path(), &live);
            if live.len() < k {
                assert!(matches!(result, Err(Failure::Unavailable)));
                continue;
            }
            let mut m = result.unwrap();
            assert_eq!(m.take_work(), Work::default());
            assert_eq!(m.point(15, 70, Select::Latest).unwrap(), before);
            assert_eq!(m.point(24, 70, Select::Effective(9)).unwrap(), None);
            assert_eq!(m.take_work(), Work::default());
            assert_eq!(m.point(24, 70, Select::Latest).unwrap(), after);
            assert_eq!(m.retry(24, 117, b"wrong"), Err(Failure::Invalid));
            assert_eq!(m.feed(25), Err(Failure::Stale));
            assert_eq!(m.feed(24), original.feed(24));
            m.audit().unwrap();
        }
    }
}

#[test]
fn new_epoch_requires_renewal_even_on_identical_data() {
    let image = make(1);
    let r = Reader::open(copy(&image), &image.anchor).unwrap();
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    let (a, b) = (r.protect(2, 1).unwrap(), r.protect(2, 2).unwrap());
    assert_eq!(a.packs, b.packs);
    assert_ne!(a.root, b.root);
    place(root, &a);
    let book = a.selection.directory(root, 0).unwrap();
    let x = book.attest(root, 0).unwrap();
    let y = book.attest(root, 1).unwrap();
    assert!(b.selection.directory(root, 0).is_err());
    fs::write(root.join("0.root"), &b.root).unwrap();
    assert!(a.selection.mount(root, &[&x, &y]).is_err());
    assert!(b.selection.mount(root, &[&x, &y]).is_err());
    let next = b.selection.directory(root, 0).unwrap();
    let fresh = next.attest(root, 0).unwrap();
    assert!(b.selection.mount(root, &[&fresh, &y]).is_err());
    assert!(b.selection.mount(root, &[&fresh, &fresh]).is_err());
    let z = next.attest(root, 1).unwrap();
    b.selection
        .mount(root, &[&fresh, &z])
        .unwrap()
        .audit()
        .unwrap();
}

#[test]
fn a_lost_or_damaged_earlier_run_revokes_even_absence_and_retry() {
    for action in 0..5 {
        let image = make(4);
        let r = Reader::open(copy(&image), &image.anchor).unwrap();
        let t = tempfile::tempdir().unwrap();
        let dir = t.path();
        let b = r.protect(2, 1).unwrap();
        place(dir, &b);
        let book = b.selection.directory(dir, 0).unwrap();
        let x = book.attest(dir, 0).unwrap();
        let y = book.attest(dir, 1).unwrap();
        let mut m = b.selection.mount(dir, &[&x, &y]).unwrap();
        let path = dir.join("0.pack");
        let extra = dir.join("alias");
        match action {
            0 => fs::remove_file(&path).unwrap(),
            1 => {
                let f = fs::OpenOptions::new().write(true).open(&path).unwrap();
                f.write_all_at(b"wrong", 0).unwrap();
                f.set_modified(std::time::SystemTime::UNIX_EPOCH).unwrap();
            }
            2 => {
                fs::rename(&path, &extra).unwrap();
                symlink(&extra, &path).unwrap();
            }
            3 => fs::hard_link(&path, &extra).unwrap(),
            _ => {
                fs::rename(&path, &extra).unwrap();
                fs::write(&path, &b.packs[0]).unwrap();
            }
        }
        assert!(m.point(24, 200, Select::Latest).is_err());
        assert!(m.retry(24, 100, &image.bindings[0].1).is_err());
        assert!(m.audit().is_err());
        assert!(b.selection.mount(dir, &[&x, &y]).is_err());
        assert_eq!(book.attest(dir, 0).is_ok(), action == 4);
    }
}
