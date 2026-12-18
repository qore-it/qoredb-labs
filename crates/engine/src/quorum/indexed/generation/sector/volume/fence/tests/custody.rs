use super::super::custody::{Policy, Verified};
use super::*;

fn replace(tmp: &Path, owner: &Owner, g: &Grant, i: usize, r: usize, policy: Policy) -> Verified {
    let path = tmp.join(format!("{i}/{r}.pack"));
    let built = owner.rebuild(g, i, r).unwrap();
    assert_eq!(built.bytes(), fs::read(&path).unwrap());
    assert!(!built.donors().contains(&r));
    let stage = tempfile::tempdir().unwrap();
    let file = stage.path().join("spare");
    sealed(&file, built.bytes());
    assert!(absent(owner, g).unwrap());
    let ticket = owner.isolate(g, built).unwrap();
    assert!(absent(owner, g).is_err());
    fs::rename(file, path).unwrap();
    owner.readback(ticket, policy).unwrap()
}

#[test]
fn repeated_repairs_retain_coverage_and_move_the_verified_file() {
    let (tmp, digest) = files();
    let (owner, mut grant) = pin(&digest).bind(tmp.path(), &[0, 0], true, false).unwrap();
    for policy in [Policy::Full, Policy::Live] {
        for role in 0..5 {
            let i = role % 2;
            let old = owner.identity(&grant, i, role).unwrap();
            let ready = replace(tmp.path(), &owner, &grant, i, role, policy);
            let new = ready.identity().unwrap();
            assert_ne!(old, new);
            let bytes = ready.read_bytes();
            assert_eq!(
                bytes.iter().filter(|b| **b != 0).count(),
                if policy == Policy::Full { 3 } else { 1 }
            );
            assert_eq!(
                bytes[role] as u64,
                fs::metadata(tmp.path().join(format!("{i}/{role}.pack")))
                    .unwrap()
                    .len()
            );
            assert!(absent(&owner, &grant).is_err());
            let next = owner.install(ready).unwrap();
            assert!(absent(&owner, &grant).is_err());
            grant = next;
            assert_eq!(owner.identity(&grant, i, role).unwrap(), new);
            let hit = owner
                .point(&grant, 0, 1537, Select::Latest, Access::Sector)
                .unwrap();
            assert_eq!(
                hit.selection
                    .document
                    .unwrap()
                    .previous
                    .unwrap()
                    .transaction,
                1513
            );
        }
    }
    mode(&tmp.path().join("0/4.pack"), 0o600);
    assert!(absent(&owner, &grant).is_err());
}

#[test]
fn rejoin_only_the_missing_role_and_never_change_key_copy() {
    let (tmp, digest) = files();
    let (owner, grant) = pin(&digest)
        .bind(tmp.path(), &[3, 12], false, false)
        .unwrap();
    for (i, r) in [(0, 0), (0, 1), (0, 2), (1, 4), (1, 5), (2, 0)] {
        assert!(owner.rebuild(&grant, i, r).is_err());
    }
    assert_eq!(owner.watches().unwrap(), 12);
    let ready = replace(tmp.path(), &owner, &grant, 1, 2, Policy::Live);
    let next = owner.install(ready).unwrap();
    assert_eq!(owner.watches().unwrap(), 13);
    assert!(owner.identity(&next, 1, 3).is_err());
    assert!(owner.identity(&next, 1, 2).is_ok());
    assert!(owner.identity(&next, 0, 0).is_err());
    assert!(absent(&owner, &next).unwrap());
    let full = owner.withdraw(&next, 1).unwrap();
    let result = owner.renew(full).unwrap();
    assert!(absent(&owner, &result.grant).unwrap());
}

#[test]
fn retained_and_rebuilt_files_are_covered_on_both_sides_of_readback() {
    for (n, path) in [
        "1/0.keys", "1/0.root", "1/0.pack", "1/3.pack", "0/0.pack", "1/4.pack",
    ]
    .iter()
    .enumerate()
    {
        for after in [false, true] {
            if !after && n == 5 {
                continue;
            }
            let (tmp, digest) = files();
            let (owner, g) = pin(&digest).bind(tmp.path(), &[0, 0], true, false).unwrap();
            let b = owner.rebuild(&g, 1, 4).unwrap();
            let stage = tempfile::tempdir().unwrap();
            let file = stage.path().join("spare");
            sealed(&file, b.bytes());
            let t = owner.isolate(&g, b).unwrap();
            fs::rename(file, tmp.path().join("1/4.pack")).unwrap();
            let touch = || {
                let p = tmp.path().join(path);
                mode(&p, 0o600);
                mode(&p, 0o400);
            };
            if after {
                let proof = owner.readback(t, Policy::Live).unwrap();
                touch();
                assert!(owner.install(proof).is_err());
            } else {
                touch();
                assert!(owner.readback(t, Policy::Live).is_err());
            }
            assert!(matches!(absent(&owner, &g), Err(Failure::Unavailable)));
        }
    }
}

#[test]
fn a_stage_is_not_a_grant_and_neither_can_cross_restart() {
    let (tmp, digest) = files();
    let selected = pin(&digest);
    let (owner, g) = selected.bind(tmp.path(), &[0, 0], true, false).unwrap();
    let b = owner.rebuild(&g, 1, 0).unwrap();
    let g = owner.rotate(&g).unwrap();
    assert!(owner.isolate(&g, b).is_err());
    let proof = replace(tmp.path(), &owner, &g, 0, 2, Policy::Live);
    drop(owner);
    let (next, fresh) = selected.bind(tmp.path(), &[0, 0], true, false).unwrap();
    let live = replace(tmp.path(), &next, &fresh, 0, 2, Policy::Live);
    assert!(next.install(proof).is_err());
    let issued = next.install(live).unwrap();
    assert!(absent(&next, &issued).unwrap());
    assert!(absent(&next, &g).is_err());
}
