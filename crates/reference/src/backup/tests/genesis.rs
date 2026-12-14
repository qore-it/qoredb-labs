//! Generation 1: three voters plus the fresh learner.

use std::fs;

use qoredb::quorum::Replica;

use super::cluster::{Net, boot, commit, next_term, view, write};
use super::harness::{Pilot, Row, digest_file, tree};
use crate::backup::{SEAL_SCHEMA, capture, restore, verify};

#[test]
fn genesis_package_round_trips_through_capture_verify_and_fresh_restore() {
    let pilot = Pilot::new("genesis");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 4);

    let package = pilot.path().join("package");
    let seal = capture(&root, config, &head, &package).unwrap();
    assert_eq!(seal.schema, SEAL_SCHEMA);
    assert_eq!(seal.config, config);
    assert_eq!(seal.head, head);
    assert_eq!(seal.stores, seal.members.len() * 4);
    assert_eq!(seal.members.len(), 4);
    assert!(seal.bytes > 0);
    assert_eq!(seal.sha256.len(), 64);
    assert_eq!(
        seal.members
            .iter()
            .map(|member| (member.name.as_str(), member.member, member.voter))
            .collect::<Vec<_>>(),
        vec![
            ("0", 0, true),
            ("1", 1, true),
            ("2", 2, true),
            ("learner", 3, false),
        ]
    );
    for member in &seal.members {
        if member.voter {
            assert_eq!(member.head, head);
        } else {
            assert_eq!(member.term, 0);
        }
        for store in &member.stores {
            assert!(store.bytes > 0);
            assert_eq!(store.sha256.len(), 64);
        }
    }
    assert!(seal.costs.transactions > 0);

    // Verification is read-only everywhere: neither the package nor its parent
    // changes, so a scratch copy is used for every opened store.
    let before = tree(pilot.path());
    verify(&package, &seal).unwrap();
    assert_eq!(
        before,
        tree(pilot.path()),
        "verification wrote to the evidence"
    );

    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();
    for member in &seal.members {
        for store in &member.stores {
            let path = restored
                .join(&member.name)
                .join(&store.name)
                .join("store.qdb");
            assert_eq!(
                digest_file(&path),
                store.sha256,
                "{}/{}/{}",
                member.name,
                store.name,
                ""
            );
        }
    }

    // The restored quorum re-captures to the identical seal: the package, not the
    // evidence, is the authority for what was written, and restore is repeatable.
    let again = pilot.path().join("repackage");
    let recaptured = capture(&restored, config, &seal.head, &again).unwrap();
    assert_eq!(recaptured, seal);
    let second = pilot.path().join("restored-again");
    restore(&package, &seal, &second).unwrap();
    let strip = |rows: Vec<Row>| -> Vec<(String, u64, String)> {
        rows.into_iter()
            .map(|(path, len, digest, _)| (path, len, digest))
            .collect()
    };
    assert_eq!(strip(tree(&restored)), strip(tree(&second)));

    // The restored copy is a closed quorum of the sealed generation, not a peer
    // of the original: a fresh term is needed to serve it again.
    let term = next_term(&seal);
    let mut leader =
        qoredb::quorum::Leader::elect(config, term, Net::open(&restored, config, ["0", "1", "2"]))
            .unwrap();
    assert_eq!(leader.head().slot, head.slot);
    let base = view(&leader);
    leader
        .commit(&write(base, 90))
        .expect("restored quorum commits");
    drop(leader);

    let reopened = Replica::open(&restored.join("0"), config, 0).unwrap();
    assert_eq!(reopened.snapshot().unwrap().head.slot, head.slot + 1);
}

#[test]
fn capture_refuses_a_stale_head_and_a_wrong_generation() {
    let pilot = Pilot::new("stale-head");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 2);

    let mut stale = head.clone();
    stale.slot += 1;
    let package = pilot.path().join("stale");
    let error = capture(&root, config, &stale, &package).unwrap_err();
    assert!(error.contains("head"), "{error}");
    assert!(!package.exists());

    let promoted = qoredb::quorum::Config {
        generation: 2,
        ..config
    };
    let other = pilot.path().join("generation");
    let error = capture(&root, promoted, &head, &other).unwrap_err();
    assert!(error.contains("stale generation"), "{error}");
    assert!(!other.exists());
}

#[test]
fn a_package_holds_only_the_complete_quorum_stores() {
    let pilot = Pilot::new("layout");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 1);
    let package = pilot.path().join("package");
    let seal = capture(&root, config, &head, &package).unwrap();

    let mut entries: Vec<String> = fs::read_dir(&package)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    entries.sort();
    assert_eq!(entries, vec!["members"]);
    for member in &seal.members {
        let dir = package.join("members").join(&member.name);
        let mut stores: Vec<String> = fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        stores.sort();
        assert_eq!(stores, vec!["data", "ledger", "view"]);
        let mut data: Vec<String> = fs::read_dir(dir.join("data"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        data.sort();
        assert_eq!(data, vec!["a", "b"]);
        for store in &member.stores {
            let mut files: Vec<String> = fs::read_dir(dir.join(&store.name))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            files.sort();
            assert_eq!(files, vec!["manifest.json", "store.qdb"]);
        }
    }
}
