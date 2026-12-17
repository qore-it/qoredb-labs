use super::*;
use rustix::io::Errno;
use std::os::unix::fs::symlink;

fn payload(len: usize) -> Vec<u8> {
    (0..len).map(|index| (index % 251) as u8).collect()
}

fn write_store(dir: &Path, bytes: &[u8]) {
    fs::create_dir(dir).unwrap();
    fs::write(dir.join(crate::STORE_FILE), bytes).unwrap();
}

#[test]
fn check_rejects_source_replacement_and_truncation() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = payload(8192);

    let replaced = tmp.path().join("replaced");
    write_store(&replaced, &bytes);
    let catalog = Catalog::pin(&replaced).unwrap();
    catalog.check().unwrap();
    let replacement = replaced.join("replacement");
    fs::write(&replacement, payload(4096)).unwrap();
    fs::rename(&replacement, replaced.join(crate::STORE_FILE)).unwrap();
    assert!(catalog.check().is_err());
    assert!(catalog.fork(tmp.path()).is_err());

    let truncated = tmp.path().join("truncated");
    write_store(&truncated, &bytes);
    let catalog = Catalog::pin(&truncated).unwrap();
    let handle = OpenOptions::new()
        .write(true)
        .open(truncated.join(crate::STORE_FILE))
        .unwrap();
    handle.set_len(17).unwrap();
    assert!(catalog.check().is_err());
}

#[test]
fn pin_refuses_alias_hardlink_and_symlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = payload(1024);

    let hard = tmp.path().join("hard");
    write_store(&hard, &bytes);
    let alias = tmp.path().join("alias.qdb");
    fs::hard_link(hard.join(crate::STORE_FILE), &alias).unwrap();
    assert!(Catalog::pin(&hard).is_err());
    fs::remove_file(&alias).unwrap();
    assert!(Catalog::pin(&hard).is_ok());

    let watched = tmp.path().join("watched");
    write_store(&watched, &bytes);
    let pinned = Catalog::pin(&watched).unwrap();
    let extra = tmp.path().join("extra.qdb");
    fs::hard_link(watched.join(crate::STORE_FILE), &extra).unwrap();
    assert!(pinned.check().is_err());

    let linked = tmp.path().join("linked");
    write_store(&linked, &bytes);
    let real = tmp.path().join("real.qdb");
    fs::rename(linked.join(crate::STORE_FILE), &real).unwrap();
    symlink(&real, linked.join(crate::STORE_FILE)).unwrap();
    assert!(Catalog::pin(&linked).is_err());

    let real_dir = tmp.path().join("real_dir");
    write_store(&real_dir, &bytes);
    let dir_alias = tmp.path().join("dir_alias");
    symlink(&real_dir, &dir_alias).unwrap();
    assert!(Catalog::pin(&dir_alias).is_err());
    assert!(Catalog::pin(&real_dir).is_ok());
}

#[test]
fn selected_validates_ids_and_uses_only_canonical_view_names() {
    let root = Path::new("/tmp/qoredb-root");
    assert_eq!(selected(root, None).unwrap(), root.join("view"));
    let id = "0123456789abcdef0123456789abcdef";
    assert_eq!(
        selected(root, Some(id)).unwrap(),
        root.join(format!("view-{id}"))
    );
    assert_eq!(
        selected(root, Some("00000000000000000000000000000000")).unwrap(),
        root.join("view-00000000000000000000000000000000")
    );
    for bad in [
        "",
        "view",
        "0123456789abcdef0123456789abcde",
        "0123456789abcdef0123456789abcdef0",
        "0123456789ABCDEF0123456789abcdef",
        "0123456789abcdef0123456789abcdeg",
        "0123456789abcdef0123456789abcde/",
        "../0123456789abcdef0123456789ab",
        "view-0123456789abcdef0123456789abcdef",
    ] {
        assert!(selected(root, Some(bad)).is_err(), "{bad}");
    }
}

#[test]
fn fork_creates_isolated_private_view_without_overwriting() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = payload(70_000);
    let source = tmp.path().join("source");
    write_store(&source, &bytes);
    let existing = tmp.path().join("view");
    fs::create_dir(&existing).unwrap();
    fs::write(existing.join("keep"), b"untouched").unwrap();

    let mut catalog = Catalog::pin(&source).unwrap();
    let fork = catalog.fork(tmp.path()).unwrap();
    assert_eq!(fork.id.len(), 32);
    assert!(
        fork.id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
    assert_eq!(fork.dir, tmp.path().join(format!("view-{}", fork.id)));
    assert_eq!(selected(tmp.path(), Some(&fork.id)).unwrap(), fork.dir);
    assert_eq!(selected(tmp.path(), None).unwrap(), existing);
    assert_eq!(fork.bytes, bytes.len() as u64);
    assert_eq!(fs::read(fork.dir.join(crate::STORE_FILE)).unwrap(), bytes);
    fork.binding.check().unwrap();
    assert_eq!(fs::read(existing.join("keep")).unwrap(), b"untouched");
    assert_eq!(fork.dir.metadata().unwrap().mode() & 0o077, 0);
    assert_eq!(
        fs::metadata(fork.dir.join(crate::STORE_FILE))
            .unwrap()
            .mode()
            & 0o077,
        0
    );

    let source_meta = fs::metadata(source.join(crate::STORE_FILE)).unwrap();
    let fork_meta = fs::metadata(fork.dir.join(crate::STORE_FILE)).unwrap();
    assert_ne!(
        (source_meta.dev(), source_meta.ino()),
        (fork_meta.dev(), fork_meta.ino())
    );

    let mut changed = bytes.clone();
    changed[7] ^= 0xff;
    let mut handle = OpenOptions::new()
        .write(true)
        .open(source.join(crate::STORE_FILE))
        .unwrap();
    handle.write_all(&changed).unwrap();
    handle
        .set_modified(std::time::SystemTime::UNIX_EPOCH)
        .unwrap();
    assert_eq!(fs::read(fork.dir.join(crate::STORE_FILE)).unwrap(), bytes);
    fork.binding.check().unwrap();
    assert!(catalog.fork(tmp.path()).is_err());
    catalog.after_write().unwrap();

    let next = catalog.fork(tmp.path()).unwrap();
    assert_ne!(next.id, fork.id);
    assert_ne!(next.dir, fork.dir);
    next.binding.check().unwrap();
}

#[test]
fn fork_clones_or_falls_back_and_reports_other_errors() {
    let tmp = tempfile::tempdir().unwrap();
    let bytes = payload(33_333);
    let source = tmp.path().join("source");
    write_store(&source, &bytes);
    let catalog = Catalog::pin(&source).unwrap();

    let real = catalog.fork(tmp.path()).unwrap();
    assert_eq!(real.bytes, bytes.len() as u64);
    assert_eq!(fs::read(real.dir.join(crate::STORE_FILE)).unwrap(), bytes);
    real.binding.check().unwrap();

    for error in [Errno::OPNOTSUPP, Errno::NOTTY] {
        super::CLONE_ERROR.set(Some(error));
        let fallback = catalog.fork(tmp.path()).unwrap();
        assert!(!fallback.cloned);
        assert_eq!(fallback.bytes, bytes.len() as u64);
        assert_eq!(
            fs::read(fallback.dir.join(crate::STORE_FILE)).unwrap(),
            bytes
        );
        fallback.binding.check().unwrap();
        assert_eq!(super::CLONE_ERROR.take(), None);
    }

    let views = || {
        fs::read_dir(tmp.path())
            .unwrap()
            .filter_map(std::result::Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().starts_with("view-"))
            .count()
    };
    let before = views();
    super::CLONE_ERROR.set(Some(Errno::IO));
    assert!(catalog.fork(tmp.path()).is_err());
    assert_eq!(super::CLONE_ERROR.take(), None);
    assert_eq!(views(), before);
    catalog.check().unwrap();
    let recovered = catalog.fork(tmp.path()).unwrap();
    recovered.binding.check().unwrap();
}
