//! Generation 2: the learner promoted as member 0 after the loss of voter 0.

use std::fs;

use qoredb::quorum::{Leader, Replica};

use super::cluster::{Net, boot, commit, next_term, promote, view, write};
use super::harness::{Pilot, digest_file};
use crate::backup::{capture, restore, verify};

#[test]
fn a_promoted_learner_is_sealed_and_restored_as_member_zero() {
    let pilot = Pilot::new("promoted");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 4);

    let (next, through) = promote(&root, config);
    assert_eq!(next.generation, 2);
    assert_eq!(through, head);

    // The retired member is still on disk: the generation is stale and the
    // package is refused before anything is written.
    let stale = pilot.path().join("stale-package");
    let error = capture(&root, next, &head, &stale).unwrap_err();
    assert!(error.contains("stale generation"), "{error}");
    assert!(!stale.exists(), "a stale generation produced a package");

    // A generation-1 seal of a generation-2 root is refused too: the surviving
    // voters already carry generation 2, so no member set can be sealed from it.
    let wrong = pilot.path().join("wrong-generation");
    let error = capture(&root, config, &head, &wrong).unwrap_err();
    assert!(
        error.contains("stale generation") || error.contains("different configuration"),
        "{error}"
    );
    assert!(!wrong.exists());

    fs::remove_dir_all(root.join("0")).unwrap();

    // Continue the promoted quorum with the donor offline.
    let member0 = Replica::open(&root.join("learner"), next, 0).unwrap();
    let left = Replica::open(&root.join("1"), next, 1).unwrap();
    let right = Replica::open(&root.join("2"), next, 2).unwrap();
    let mut leader = Leader::elect(next, 1, Net::from_replicas([member0, left, right])).unwrap();
    assert_eq!(leader.head().slot, head.slot);
    for id in 0..2 {
        let base = view(&leader);
        leader.commit(&write(base, 20 + id)).unwrap();
    }
    let head = leader.head().clone();
    drop(leader);

    let package = pilot.path().join("package");
    let seal = capture(&root, next, &head, &package).unwrap();
    assert_eq!(seal.config, next);
    assert_eq!(seal.head, head);
    assert_eq!(seal.members.len(), 3);
    assert_eq!(seal.stores, 12);
    assert_eq!(
        seal.members
            .iter()
            .map(|member| (member.name.as_str(), member.member, member.voter))
            .collect::<Vec<_>>(),
        vec![("learner", 0, true), ("1", 1, true), ("2", 2, true)]
    );

    verify(&package, &seal).unwrap();
    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();
    assert!(!restored.join("0").exists(), "a retired member reappeared");
    for member in &seal.members {
        for store in &member.stores {
            let path = restored
                .join(&member.name)
                .join(&store.name)
                .join("store.qdb");
            assert_eq!(digest_file(&path), store.sha256);
        }
    }

    let term = next_term(&seal);
    let mut leader = Leader::elect(
        next,
        term,
        Net::open(&restored, next, ["learner", "1", "2"]),
    )
    .unwrap();
    assert_eq!(leader.head().slot, head.slot);
    let base = view(&leader);
    leader
        .commit(&write(base, 80))
        .expect("restored quorum commits");
    drop(leader);

    let reopened = Replica::open(&restored.join("learner"), next, 0).unwrap();
    assert_eq!(reopened.snapshot().unwrap().head.slot, head.slot + 1);
    assert_eq!(reopened.snapshot().unwrap().member, 0);
}

#[test]
fn a_generation_one_root_without_generation_two_shape_stays_sealed() {
    let pilot = Pilot::new("no-learner");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 2);

    // Removing the learner is not a generation change and must not be sealed.
    fs::remove_dir_all(root.join("learner")).unwrap();
    let error = capture(&root, config, &head, &pilot.path().join("package")).unwrap_err();
    assert!(error.contains("member set"), "{error}");
    assert!(!pilot.path().join("package").exists());
}
