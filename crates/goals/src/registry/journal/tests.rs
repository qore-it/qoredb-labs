use std::fs::{self, File};
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::sync::{Arc, Barrier};
use std::thread;

use tempfile::tempdir;

use super::*;
use crate::GoalError;
use crate::canonical::sha256_hex;

fn canonical(tag: &str) -> Vec<u8> {
    format!("{{\"event\":\"{tag}\"}}\n").into_bytes()
}

fn names(path: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(path)
        .unwrap()
        .map(|item| item.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

fn failed() -> GoalError {
    GoalError::Invalid("rejected by parent".into())
}

#[test]
fn append_head_chain_and_stale_refusals() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("ledger");
    assert!(matches!(read(&ledger), Err(GoalError::NotFound(_))));
    assert!(append(&ledger, "not-a-digest", |_| Err(failed())).is_err());
    assert!(append(&ledger, &"A".repeat(64), |_| Err(failed())).is_err());
    assert!(append(&ledger, &"a".repeat(63), |_| Err(failed())).is_err());
    assert!(!ledger.exists());

    let first = canonical("one");
    let head1 = append(&ledger, "empty", |entries| {
        assert!(entries.is_empty());
        Ok(first.clone())
    })
    .unwrap();
    assert_eq!(head1, sha256_hex(&first));
    assert_eq!(read(&ledger).unwrap(), vec![first.clone()]);
    assert_eq!(names(&ledger), vec!["00000001.json"]);

    assert!(append(&ledger, "empty", |_| panic!("stale callback")).is_err());
    assert!(append(&ledger, &"0".repeat(64), |_| panic!("wrong callback")).is_err());
    assert_eq!(read(&ledger).unwrap(), vec![first.clone()]);

    let second = canonical("two");
    let head2 = append(&ledger, &head1, |entries| {
        assert_eq!(entries, std::slice::from_ref(&first));
        Ok(second.clone())
    })
    .unwrap();
    assert_eq!(head2, sha256_hex(&second));
    assert_eq!(read(&ledger).unwrap(), vec![first.clone(), second.clone()]);
    assert_eq!(names(&ledger), vec!["00000001.json", "00000002.json"]);

    assert!(append(&ledger, &head2, |_| Err(failed())).is_err());
    assert_eq!(read(&ledger).unwrap(), vec![first, second]);
    assert_eq!(names(&ledger), vec!["00000001.json", "00000002.json"]);
}

#[test]
fn empty_existing_dir_is_valid_head_without_init() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("ledger");
    fs::create_dir(&ledger).unwrap();
    assert!(read(&ledger).unwrap().is_empty());
    assert!(names(&ledger).is_empty());

    let first = canonical("first");
    let head = append(&ledger, "empty", |entries| {
        assert!(entries.is_empty());
        Ok(first.clone())
    })
    .unwrap();
    assert_eq!(head, sha256_hex(&first));
    assert_eq!(read(&ledger).unwrap(), vec![first]);
}

#[test]
fn fresh_creation_requires_existing_parent_and_cleans_failure() {
    let tmp = tempdir().unwrap();
    let missing_parent = tmp.path().join("missing").join("ledger");
    assert!(append(&missing_parent, "empty", |_| Ok(canonical("x"))).is_err());
    assert!(!tmp.path().join("missing").exists());

    let fresh = tmp.path().join("fresh");
    assert!(append(&fresh, "empty", |_| Err(failed())).is_err());
    assert!(!fresh.exists());

    let ledger = tmp.path().join("existing-file");
    fs::write(&ledger, b"not a directory\n").unwrap();
    assert!(read(&ledger).is_err());
    assert!(append(&ledger, "empty", |_| panic!("file callback")).is_err());
    assert_eq!(fs::read(&ledger).unwrap(), b"not a directory\n");
}

#[test]
fn single_writer_lock_and_reader_fail_closed() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("ledger");
    fs::create_dir(&ledger).unwrap();
    let first = canonical("one");
    let head = append(&ledger, "empty", |_| Ok(first.clone())).unwrap();

    let writer = open_dir(&ledger).unwrap();
    assert!(writer.try_lock().is_ok());
    assert!(read(&ledger).is_err());
    let error = append(&ledger, &head, |_| Ok(canonical("blocked"))).unwrap_err();
    assert!(error.to_string().contains("locked"));
    assert_eq!(names(&ledger), vec!["00000001.json"]);
    drop(writer);
    assert_eq!(read(&ledger).unwrap(), vec![first.clone()]);

    let reader = open_dir(&ledger).unwrap();
    assert!(reader.try_lock_shared().is_ok());
    assert_eq!(read(&ledger).unwrap(), vec![first.clone()]);
    assert!(append(&ledger, &head, |_| Ok(canonical("blocked"))).is_err());
    assert_eq!(names(&ledger), vec!["00000001.json"]);
    drop(reader);

    let second = canonical("two");
    let next = append(&ledger, &head, |_| Ok(second.clone())).unwrap();
    assert_eq!(next, sha256_hex(&second));
    assert_eq!(read(&ledger).unwrap(), vec![first, second]);
}

#[test]
fn lock_lifetime_is_independent_of_inherited_descriptors() {
    let tmp = tempdir().unwrap();
    let dir = open_dir(tmp.path()).unwrap();
    let lock = acquire_exclusive(&dir, tmp.path()).unwrap();
    let inherited = dir.try_clone().unwrap();
    assert!(read(tmp.path()).is_err());
    drop(lock);
    drop(dir);
    assert!(read(tmp.path()).unwrap().is_empty());
    drop(inherited);
}

#[test]
fn concurrent_writers_publish_exactly_once() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("ledger");
    fs::create_dir(&ledger).unwrap();
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let ledger = ledger.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                let entry = canonical(&format!("worker-{index}"));
                barrier.wait();
                let result = append(&ledger, "empty", |entries| {
                    assert!(entries.is_empty());
                    Ok(entry)
                });
                result.map(|head| (head, canonical(&format!("worker-{index}"))))
            })
        })
        .collect();
    let mut winners = Vec::new();
    for handle in handles {
        if let Ok((head, entry)) = handle.join().unwrap() {
            assert_eq!(head, sha256_hex(&entry));
            winners.push(entry);
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(read(&ledger).unwrap(), winners);
    assert_eq!(names(&ledger), vec!["00000001.json"]);
}

#[test]
fn concurrent_fresh_creation_publishes_exactly_once() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("fresh-ledger");
    let barrier = Arc::new(Barrier::new(8));
    let handles: Vec<_> = (0..8)
        .map(|index| {
            let ledger = ledger.clone();
            let barrier = Arc::clone(&barrier);
            thread::spawn(move || {
                let entry = canonical(&format!("fresh-{index}"));
                barrier.wait();
                let result = append(&ledger, "empty", |entries| {
                    assert!(entries.is_empty());
                    Ok(entry)
                });
                result.map(|head| (head, canonical(&format!("fresh-{index}"))))
            })
        })
        .collect();
    let mut winners = Vec::new();
    for handle in handles {
        if let Ok((head, entry)) = handle.join().unwrap() {
            assert_eq!(head, sha256_hex(&entry));
            winners.push(entry);
        }
    }
    assert_eq!(winners.len(), 1);
    assert_eq!(read(&ledger).unwrap(), winners);
    assert_eq!(names(&ledger), vec!["00000001.json"]);
    assert_eq!(names(tmp.path()), vec!["fresh-ledger"]);
}

#[test]
fn first_entry_is_never_visible_uncommitted_and_never_replaces_a_competing_ledger() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("history");
    let attempt = append(&ledger, "empty", |_| {
        assert!(!ledger.exists());
        append(&ledger, "empty", |_| Ok(canonical("other")))?;
        Ok(canonical("mine"))
    });
    assert!(attempt.is_err());
    assert_eq!(names(tmp.path()), vec!["history"]);
    assert_eq!(read(&ledger).unwrap(), vec![canonical("other")]);
}

#[test]
fn refuses_bad_layouts_names_types_and_links() {
    let tmp = tempdir().unwrap();

    let real = tmp.path().join("real");
    fs::create_dir(&real).unwrap();
    let alias = tmp.path().join("alias");
    symlink(&real, &alias).unwrap();
    assert!(read(&alias).is_err());
    assert!(read(&alias.join("")).is_err());
    assert!(read(&alias.join(".")).is_err());
    assert!(append(&alias, "empty", |_| panic!("symlink callback")).is_err());

    let extra = tmp.path().join("extra");
    fs::create_dir(&extra).unwrap();
    fs::write(extra.join("marker"), b"x\n").unwrap();
    assert!(read(&extra).is_err());

    let gap = tmp.path().join("gap");
    fs::create_dir(&gap).unwrap();
    fs::write(gap.join("00000001.json"), b"{}\n").unwrap();
    fs::write(gap.join("00000003.json"), b"{}\n").unwrap();
    assert!(read(&gap).is_err());

    for (counter, bad) in ["00000000.json", "1.json", "000000001.json"]
        .iter()
        .enumerate()
    {
        let dir = tmp.path().join(format!("bad-{counter}"));
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join(bad), b"{}\n").unwrap();
        assert!(read(&dir).is_err(), "accepted {bad}");
    }

    let link_dir = tmp.path().join("link");
    fs::create_dir(&link_dir).unwrap();
    let target = tmp.path().join("target.json");
    fs::write(&target, b"{}\n").unwrap();
    symlink(&target, link_dir.join("00000001.json")).unwrap();
    assert!(read(&link_dir).is_err());

    let hard_dir = tmp.path().join("hard");
    fs::create_dir(&hard_dir).unwrap();
    let external = tmp.path().join("external.json");
    fs::write(&external, b"{}\n").unwrap();
    fs::hard_link(&external, hard_dir.join("00000001.json")).unwrap();
    assert!(read(&hard_dir).is_err());

    let subdir = tmp.path().join("subdir");
    fs::create_dir(&subdir).unwrap();
    fs::create_dir(subdir.join("00000001.json")).unwrap();
    assert!(read(&subdir).is_err());

    let no_newline = tmp.path().join("no-newline");
    fs::create_dir(&no_newline).unwrap();
    fs::write(no_newline.join("00000001.json"), b"{}").unwrap();
    assert!(read(&no_newline).is_err());

    assert!(parse_entry_name("00004096.json").is_ok());
    assert!(parse_entry_name("00004097.json").is_err());
}

#[test]
fn enforces_entry_and_total_read_bounds() {
    let tmp = tempdir().unwrap();

    let oversized = tmp.path().join("oversized");
    fs::create_dir(&oversized).unwrap();
    let mut bytes = vec![b' '; MAX_ENTRY_BYTES];
    bytes.push(b'\n');
    fs::write(oversized.join("00000001.json"), &bytes).unwrap();
    assert!(read(&oversized).is_err());

    let total = tmp.path().join("total");
    fs::create_dir(&total).unwrap();
    let full = {
        let mut value = vec![0u8; MAX_ENTRY_BYTES - 1];
        value.push(b'\n');
        value
    };
    for sequence in 1..=256usize {
        let mut file = File::create(total.join(format!("{sequence:08}.json"))).unwrap();
        file.seek(SeekFrom::Start((MAX_ENTRY_BYTES - 1) as u64))
            .unwrap();
        file.write_all(b"\n").unwrap();
    }
    let head = sha256_hex(&full);
    let error = append(&total, &head, |_| Ok(canonical("overflow"))).unwrap_err();
    assert!(error.to_string().contains("total byte bound"));
    assert_eq!(names(&total).len(), 256);

    fs::write(total.join("00000257.json"), b"{}\n").unwrap();
    let error = read(&total).unwrap_err();
    assert!(error.to_string().contains("total byte bound"));
}

#[test]
fn rejects_invalid_callback_output_without_spurious_files() {
    let tmp = tempdir().unwrap();
    let fresh = tmp.path().join("bad-output");
    assert!(append(&fresh, "empty", |_| Ok(b"{}".to_vec())).is_err());
    assert!(!fresh.exists());

    let oversized = tmp.path().join("bad-size");
    let mut bytes = vec![b' '; MAX_ENTRY_BYTES];
    bytes.push(b'\n');
    assert!(append(&oversized, "empty", |_| Ok(bytes)).is_err());
    assert!(!oversized.exists());

    let empty = tmp.path().join("bad-empty");
    assert!(append(&empty, "empty", |_| Ok(Vec::new())).is_err());
    assert!(!empty.exists());
}

#[test]
fn publish_no_clobber_preserves_existing_and_removes_temp() {
    let tmp = tempdir().unwrap();
    let ledger = tmp.path().join("ledger");
    fs::create_dir(&ledger).unwrap();
    let dir = open_dir(&ledger).unwrap();
    let original = b"{\"old\":true}\n";
    fs::write(ledger.join("00000001.json"), original).unwrap();

    let error = publish(&dir, "00000001.json", 1, b"{\"new\":true}\n").unwrap_err();
    assert!(error.to_string().contains("already exists"));
    assert_eq!(fs::read(ledger.join("00000001.json")).unwrap(), original);
    assert_eq!(names(&ledger), vec!["00000001.json"]);

    publish(&dir, "00000002.json", 2, b"{\"two\":true}\n").unwrap();
    assert_eq!(
        fs::read(ledger.join("00000002.json")).unwrap(),
        b"{\"two\":true}\n"
    );
    assert_eq!(names(&ledger), vec!["00000001.json", "00000002.json"]);
}
