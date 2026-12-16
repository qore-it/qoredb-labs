//! Malformed controls and every deviation the verifier must refuse.

use super::super::{Object, Plan, build, check::split};
use super::support::{allocated, fixture, hex, sample, sha, tier};
use std::fs;
use std::path::Path;

type Case = (&'static str, Box<dyn Fn(&Path)>, bool);

#[test]
fn malformed_control_inventories_are_rejected() {
    let control = sample();
    let counts = [2usize, 3];
    let root = control.root.path();
    assert!(build(&control.inv, root, &counts, 3).is_err());
    assert!(build(&control.inv, root, &counts, 7).is_err());
    assert!(build(&control.inv, root, &[], 4).is_err());
    assert!(build(&control.inv, root, &[2, 4], 4).is_err());
    assert!(build(&control.inv, root, &[0, 5], 4).is_err());
    assert!(build(&control.inv, root, &[257, 0], 4).is_err());
    assert!(build(&control.inv, root, &[1], 4).is_err());
    assert!(build(&control.inv, &root.join("absent"), &counts, 4).is_err());

    let mut wrong_name = sample();
    wrong_name.inv.objects[0].0 = "zz.qpk".into();
    assert!(build(&wrong_name.inv, wrong_name.root.path(), &counts, 4).is_err());
    let mut wrong_slot = sample();
    wrong_slot.inv.code_slots[0][0] = (wrong_slot.inv.code_slots[0][0] + 2) % 8;
    assert!(build(&wrong_slot.inv, wrong_slot.root.path(), &counts, 4).is_err());
    let mut wrong_length = sample();
    wrong_length.inv.sizes[2].1 += 1;
    assert!(build(&wrong_length.inv, wrong_length.root.path(), &counts, 4).is_err());
    let mut wrong_frames = sample();
    wrong_frames.inv.sizes[0].0 += 1;
    assert!(build(&wrong_frames.inv, wrong_frames.root.path(), &counts, 4).is_err());

    let digest = hex(&sha(&control.raw[0]));
    let slot = control.inv.code_slots[0][2];
    let path = root.join(format!("slot-{slot}/{digest}.q42"));
    let row = fs::read(&path).unwrap();
    let mut bad = row.clone();
    bad[0] ^= 1;
    fs::write(&path, &bad).unwrap();
    assert!(build(&control.inv, root, &counts, 4).is_err(), "xor parity");
    fs::write(&path, &row).unwrap();
    let alias = root.join(format!("slot-{}/alias.q42", slot));
    fs::hard_link(&path, &alias).unwrap();
    assert!(build(&control.inv, root, &counts, 4).is_err(), "hard link");
    fs::remove_file(&alias).unwrap();
    let link = root.join(format!("slot-{}/link.q42", slot));
    std::os::unix::fs::symlink(&path, &link).unwrap();
    fs::remove_file(&path).unwrap();
    fs::rename(&link, &path).unwrap();
    assert!(build(&control.inv, root, &counts, 4).is_err(), "symlink");
    fs::remove_file(&path).unwrap();
    fs::write(&path, &row).unwrap();
    assert!(build(&control.inv, root, &counts, 4).is_ok());
}

#[test]
fn verify_rejects_every_deviation_from_the_expected_media() {
    let control = sample();
    let plan = build(&control.inv, control.root.path(), &[2, 3], 5).unwrap();
    let pristine = tier(&plan);
    assert_eq!(
        plan.verify(pristine.path()).unwrap(),
        allocated(pristine.path())
    );
    let slots = plan.links.len();
    let some = plan.files.keys().next().unwrap().clone();
    let (slot, _) = split(&some).unwrap();
    let other = plan
        .files
        .keys()
        .find(|path| split(path).unwrap().0 != slot)
        .unwrap()
        .clone();

    let cases: Vec<Case> = vec![
        ("pristine", Box::new(|_| {}), false),
        (
            "extra file",
            Box::new(|root: &Path| {
                fs::write(root.join("slot-0/stray.q42"), b"x").unwrap();
            }),
            true,
        ),
        (
            "changed byte",
            Box::new({
                let path = some.clone();
                move |root: &Path| {
                    let file = root.join(&path);
                    let mut bytes = fs::read(&file).unwrap();
                    bytes[0] ^= 1;
                    fs::write(&file, bytes).unwrap();
                }
            }),
            true,
        ),
        (
            "truncated",
            Box::new({
                let path = some.clone();
                move |root: &Path| {
                    let file = root.join(&path);
                    let bytes = fs::read(&file).unwrap();
                    fs::write(&file, &bytes[..bytes.len() - 1]).unwrap();
                }
            }),
            true,
        ),
        (
            "missing",
            Box::new({
                let path = some.clone();
                move |root: &Path| fs::remove_file(root.join(&path)).unwrap()
            }),
            true,
        ),
        (
            "hard link",
            Box::new({
                let path = some.clone();
                let other = other.clone();
                move |root: &Path| {
                    fs::remove_file(root.join(&path)).unwrap();
                    fs::hard_link(root.join(&other), root.join(&path)).unwrap();
                }
            }),
            true,
        ),
        (
            "symlink",
            Box::new({
                let path = some.clone();
                let other = other.clone();
                move |root: &Path| {
                    fs::remove_file(root.join(&path)).unwrap();
                    std::os::unix::fs::symlink(root.join(&other), root.join(&path)).unwrap();
                }
            }),
            true,
        ),
        (
            "extra root entry",
            Box::new(|root: &Path| {
                fs::create_dir(root.join("stray")).unwrap();
            }),
            true,
        ),
        (
            "missing slot",
            Box::new(move |root: &Path| {
                fs::remove_dir_all(root.join(format!("slot-{}", slots - 1))).unwrap();
            }),
            true,
        ),
        (
            "domain marker",
            Box::new(|root: &Path| {
                fs::write(root.join("domain.json"), b"{\"schema\":\"x\"}").unwrap();
            }),
            false,
        ),
    ];
    for (label, mutate, fails) in cases {
        let root = tier(&plan);
        mutate(root.path());
        assert_eq!(plan.verify(root.path()).is_err(), fails, "{label}");
    }
}

#[test]
fn verify_rechecks_digest_and_parity_not_only_the_written_bytes() {
    let control = fixture(&[(vec![16], false)]);
    let counts = [1usize];
    for groups in [4usize, 5, 6] {
        let plan = build(&control.inv, control.root.path(), &counts, groups).unwrap();
        let k = groups - 2;
        let roles = plan.roles[0].clone();
        for (role, &slot) in roles.iter().enumerate() {
            let relative = plan
                .files
                .keys()
                .find(|path| split(path).unwrap().0 == slot)
                .unwrap()
                .clone();
            let mut tampered = Plan {
                files: plan.files.clone(),
                links: plan.links.clone(),
                roles: plan.roles.clone(),
                group_bytes: plan.group_bytes,
                point_bytes: plan.point_bytes,
                point_reads: plan.point_reads,
                file_units: plan.file_units.clone(),
                counts: plan.counts.clone(),
                objects: plan
                    .objects
                    .iter()
                    .map(|object| Object {
                        digest: object.digest,
                        length: object.length,
                    })
                    .collect(),
            };
            tampered.files.get_mut(&relative).unwrap()[0] ^= 1;
            let root = tier(&tampered);
            let expected = if role >= k { "parity" } else { "digest" };
            assert!(
                tampered.verify(root.path()).is_err(),
                "{groups}/{role} {expected}"
            );
        }
    }
}
