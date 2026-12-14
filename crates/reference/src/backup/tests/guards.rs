//! Fail-closed checks: changed seal, tamper, swapped store, changed member,
//! mixed domains, incompleteness and an interrupted transfer.

use std::fs;
use std::path::Path;

use qoredb::quorum::{Config, Design, Failure, Leader, Replica};

use super::cluster::{Net, boot, commit, view, write};
use super::harness::Pilot;
use crate::backup::{capture, restore, verify};

fn sealed(pilot: &Pilot) -> (std::path::PathBuf, crate::backup::Seal, Config) {
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 3);
    let package = pilot.path().join("package");
    let seal = capture(&root, config, &head, &package).unwrap();
    (package, seal, config)
}

fn copy_store(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for file in ["manifest.json", "store.qdb"] {
        fs::copy(from.join(file), to.join(file)).unwrap();
    }
}

#[test]
fn a_changed_seal_or_an_unsupported_schema_is_refused() {
    let pilot = Pilot::new("seal-change");
    let (package, seal, _) = sealed(&pilot);

    let mut digest = seal.clone();
    digest.sha256 = "0".repeat(64);
    let error = verify(&package, &digest).unwrap_err();
    assert!(error.contains("digest"), "{error}");

    let mut head = seal.clone();
    head.head.slot += 1;
    let error = verify(&package, &head).unwrap_err();
    assert!(error.contains("sealed field"), "{error}");

    let mut bytes = seal.clone();
    bytes.bytes += 1;
    assert!(verify(&package, &bytes).is_err());

    let mut stores = seal.clone();
    stores.stores -= 1;
    assert!(verify(&package, &stores).is_err());

    let mut costs = seal.clone();
    costs.costs.events += 1;
    assert!(verify(&package, &costs).is_err());

    let mut schema = seal.clone();
    schema.schema = "qoredb-reference/backup-seal/v2".into();
    let error = verify(&package, &schema).unwrap_err();
    assert!(error.contains("unsupported seal schema"), "{error}");

    let mut json = serde_json::to_value(&seal).unwrap();
    json["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<crate::backup::Seal>(json).is_err());
    assert!(serde_json::from_str::<crate::backup::Seal>("{}").is_err());
}

#[test]
fn a_tampered_payload_or_missing_store_is_refused_before_publication() {
    let pilot = Pilot::new("tamper");
    let (package, seal, _) = sealed(&pilot);

    let victim = package.join("members/1/view/store.qdb");
    let mut bytes = fs::read(&victim).unwrap();
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0x5a;
    fs::write(&victim, bytes).unwrap();

    let error = verify(&package, &seal).unwrap_err();
    assert!(error.contains("verify member 1 view"), "{error}");

    let destination = pilot.path().join("restored");
    let error = restore(&package, &seal, &destination).unwrap_err();
    assert!(error.contains("verify member 1 view"), "{error}");
    assert!(!destination.exists(), "failed restore published a tree");
}

#[test]
fn incomplete_or_extended_package_layout_is_refused() {
    let pilot = Pilot::new("incomplete");
    let (package, seal, _) = sealed(&pilot);

    fs::remove_dir_all(package.join("members/2/data/a")).unwrap();
    let error = verify(&package, &seal).unwrap_err();
    assert!(
        error.contains("store package") || error.contains("data"),
        "{error}"
    );
    assert!(restore(&package, &seal, &pilot.path().join("restored")).is_err());
    assert!(!pilot.path().join("restored").exists());

    // An extra entry is never ignored, at any depth.
    let pilot = Pilot::new("extra");
    let (package, seal, _) = sealed(&pilot);
    fs::write(package.join("members/0/notes.txt"), b"extra").unwrap();
    assert!(verify(&package, &seal).is_err());

    let pilot = Pilot::new("extra-store");
    let (package, seal, _) = sealed(&pilot);
    fs::write(package.join("members/0/ledger/notes.txt"), b"extra").unwrap();
    assert!(verify(&package, &seal).is_err());
}

#[test]
fn a_restored_root_with_a_swapped_or_changed_store_cannot_be_recaptured() {
    let pilot = Pilot::new("swapped");
    let (package, seal, config) = sealed(&pilot);
    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();

    // Swapping the two body stores keeps every identity but breaks the member.
    let member = restored.join("1");
    fs::rename(member.join("data/a"), member.join("data/temp")).unwrap();
    fs::rename(member.join("data/b"), member.join("data/a")).unwrap();
    fs::rename(member.join("data/temp"), member.join("data/b")).unwrap();
    let swapped = pilot.path().join("swapped-package");
    let error = capture(&restored, config, &seal.head, &swapped).unwrap_err();
    assert!(!swapped.exists(), "swapped store produced a package");
    let text = error.to_lowercase();
    assert!(
        text.contains("corrupt") || text.contains("stale") || text.contains("volume"),
        "{error}"
    );
}

#[test]
fn a_changed_member_identity_is_refused() {
    let pilot = Pilot::new("changed-member");
    let (package, seal, config) = sealed(&pilot);
    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();

    let ledger = restored.join("1/ledger");
    fs::remove_dir_all(&ledger).unwrap();
    fs::create_dir(&ledger).unwrap();
    fs::copy(
        restored.join("2/ledger/store.qdb"),
        ledger.join("store.qdb"),
    )
    .unwrap();
    let error = capture(&restored, config, &seal.head, &pilot.path().join("p2")).unwrap_err();
    assert!(
        error.contains("member id") || error.contains("reused") || error.contains("stale"),
        "{error}"
    );
    assert!(!pilot.path().join("p2").exists());

    let pilot = Pilot::new("lost-store");
    let (package, seal, config) = sealed(&pilot);
    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();
    fs::remove_dir_all(restored.join("2/view")).unwrap();
    let error = capture(&restored, config, &seal.head, &pilot.path().join("p3")).unwrap_err();
    assert!(
        error.contains("member 2") || error.contains("entry"),
        "{error}"
    );
}

#[test]
fn a_store_from_another_domain_is_refused() {
    let pilot = Pilot::new("mixed-domain");
    let (package, seal, _) = sealed(&pilot);

    let other_root = pilot.path().join("other-domain");
    let other = boot(&other_root);
    let other_head = commit(
        Net::open(&other_root, other, ["0", "1", "2"]),
        other,
        1,
        1,
        2,
    );
    let other_package = pilot.path().join("other-package");
    let other_seal = capture(&other_root, other, &other_head, &other_package).unwrap();
    assert_ne!(other_seal.config.domain, seal.config.domain);

    let target = package.join("members/1/view");
    fs::remove_dir_all(&target).unwrap();
    copy_store(&other_package.join("members/1/view"), &target);
    let error = verify(&package, &seal).unwrap_err();
    assert!(error.contains("foreign domain"), "{error}");
    assert!(restore(&package, &seal, &pilot.path().join("restored")).is_err());
}

#[test]
fn unsupported_designs_and_generations_are_refused() {
    let pilot = Pilot::new("unsupported");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let head = commit(Net::open(&root, config, ["0", "1", "2"]), config, 1, 1, 1);

    for design in [Design::Detached, Design::Participant] {
        let bad = Config { design, ..config };
        let error = capture(&root, bad, &head, &pilot.path().join("pkg")).unwrap_err();
        assert!(error.contains("unsupported design"), "{error}");
    }
    let bad = Config {
        generation: 3,
        ..config
    };
    let error = capture(&root, bad, &head, &pilot.path().join("pkg")).unwrap_err();
    assert!(error.contains("unsupported generation"), "{error}");
    let placed = Config {
        placement: [1, 1, 2],
        ..config
    };
    let error = capture(&root, placed, &head, &pilot.path().join("pkg")).unwrap_err();
    assert!(error.contains("distinct failure domains"), "{error}");
    assert!(!pilot.path().join("pkg").exists());
}

#[test]
fn destinations_must_be_fresh_and_disjoint() {
    let pilot = Pilot::new("paths");
    let (package, seal, _) = sealed(&pilot);

    let existing = pilot.path().join("existing");
    fs::create_dir(&existing).unwrap();
    let error = restore(&package, &seal, &existing).unwrap_err();
    assert!(error.contains("already exists"), "{error}");

    let inside = package.join("restored");
    let error = restore(&package, &seal, &inside).unwrap_err();
    assert!(error.contains("lies inside"), "{error}");
    assert!(!inside.exists());

    let restored = pilot.path().join("restored");
    restore(&package, &seal, &restored).unwrap();
    let nested = restored.join("package");
    let error = capture(&restored, seal.config, &seal.head, &nested).unwrap_err();
    assert!(error.contains("lies inside"), "{error}");
    let error = capture(&restored, seal.config, &seal.head, &package).unwrap_err();
    assert!(error.contains("already exists"), "{error}");
}

#[test]
fn a_live_quorum_cannot_be_captured() {
    let pilot = Pilot::new("live");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let net = Net::open(&root, config, ["0", "1", "2"]);
    let mut leader = Leader::elect(config, 1, net).unwrap();
    let base = view(&leader);
    leader.commit(&write(base, 1)).unwrap();
    let head = leader.head().clone();

    let package = pilot.path().join("package");
    let error = capture(&root, config, &head, &package).unwrap_err();
    assert!(
        error.to_lowercase().contains("store is open"),
        "a live store was copied: {error}"
    );
    assert!(!package.exists(), "a live quorum produced a package");
    drop(leader);
}

#[test]
fn an_unlearned_ballot_leaves_the_quorum_open_and_unsealed() {
    let pilot = Pilot::new("pending");
    let root = pilot.path().join("domain");
    let config = boot(&root);
    let net = Net::open(&root, config, ["0", "1", "2"]).with_learn(0);
    let mut leader = Leader::elect(config, 1, net.clone()).unwrap();
    let head = leader.head().clone();
    let base = view(&leader);
    assert_eq!(leader.commit(&write(base, 5)), Err(Failure::Unknown));
    drop(leader);
    let members = net.members();
    assert!(
        members
            .iter()
            .all(|member: &Replica| member.snapshot().unwrap().pending.is_some())
    );
    drop(members);

    let package = pilot.path().join("package");
    let error = capture(&root, config, &head, &package).unwrap_err();
    assert!(error.contains("not closed"), "{error}");
    assert!(!package.exists(), "an open quorum produced a package");
}
