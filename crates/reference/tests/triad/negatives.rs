use super::{
    history,
    index::{self, Scope},
    read::*,
};
use std::{
    fs,
    os::unix::fs::{PermissionsExt, symlink},
    path::Path,
};

fn replace(path: &Path, bytes: &[u8]) {
    fs::remove_file(path).unwrap();
    fs::write(path, bytes).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o400)).unwrap();
}

#[test]
fn a_local_proof_does_not_establish_complete_coverage() {
    let h = history::build();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path();
    let scope = Scope {
        main: h.main.store_id,
        side: h.side.branch_id,
    };
    let (base, hot, _) = index::build(&h, p, false);
    let (recent, tail, _) = index::build(&h, p, true);
    let mut plan = Selection {
        epoch: 1,
        domain: scope.main.to_string(),
        branch: scope.side.to_string(),
        base,
        custody: Custody::Inline(hot),
        tail: Some((recent.clone(), tail)),
    };
    plan.stage(p);
    plan.install(p);
    let gate = Gate::initial(scope, &plan);
    let selected = Home::open(p, p, &gate, 0).unwrap();
    let q = Query {
        key: "r0/0001".into(),
        side: false,
        at: 32,
    };
    let mut w = Charges::default();
    let ticket = selected.resolve(&gate, &q, &mut w).unwrap().unwrap();
    let held = selected.fetch(&gate, ticket, &mut w).unwrap();
    assert_eq!(
        selected
            .finish(&gate, &held)
            .unwrap()
            .version
            .id
            .transaction,
        27
    );
    let path = p.join("tail.idx");
    let old = fs::read(&path).unwrap();
    let omitted = index::omit_winner(&h, p, &q.key);
    let wrong = fs::read(p.join("incomplete.idx")).unwrap();
    assert!(wrong.len() < old.len());
    let mut padded = wrong.clone();
    padded.resize(old.len(), 0);
    replace(&path, &padded);
    assert!(selected.finish(&gate, &held).is_err());
    assert!(selected.rebind(&gate, &held, &mut w).is_err());
    assert!(selected.point(&gate, &q, &mut w).is_err());
    assert!(Home::open(p, p, &gate, 0).is_err());
    replace(&path, &wrong);
    assert_eq!(omitted.events, recent.events);
    assert_eq!(omitted.decisions, recent.decisions);
    plan.tail.as_mut().unwrap().0 = omitted;
    plan.stage(p);
    plan.install(p);
    assert!(Home::open(p, p, &gate, 0).is_err());
    // Weaken the control deliberately: bless the incomplete root itself.
    let weak = Gate::initial(scope, &plan);
    let incomplete = Home::open(p, p, &weak, 0).unwrap();
    let stale = incomplete.point(&weak, &q, &mut w).unwrap().unwrap();
    assert_eq!(stale.version.id.transaction, 18);
    assert!(incomplete.rebind(&weak, &held, &mut w).is_err());
    let saved = p.join("saved.idx");
    fs::rename(&path, &saved).unwrap();
    symlink(&saved, &path).unwrap();
    assert!(Home::open(p, p, &weak, 0).is_err());
    assert!(incomplete.point(&weak, &q, &mut w).is_err());
}

pub(super) fn lost_storage(home: &Path, dir: &Path, gate: &Gate, q: &Query, target: &Path) {
    let mounted = Home::open(home, dir, gate, 15).unwrap();
    let mut w = Charges::default();
    let ticket = mounted.resolve(gate, q, &mut w).unwrap().unwrap();
    let delayed = mounted.resolve(gate, q, &mut w).unwrap().unwrap();
    let held = mounted.fetch(gate, ticket, &mut w).unwrap();
    let expected = mounted.finish(gate, &held).unwrap();
    let away = dir.with_file_name("lost");
    fs::rename(dir, &away).unwrap();
    assert!(mounted.finish(gate, &held).is_err());
    assert!(mounted.rebind(gate, &held, &mut w).is_err());
    assert!(Home::open(home, dir, gate, 15).is_err());
    fs::rename(away, dir).unwrap();
    // Restoring the same pathname and inode does not renew the grant.
    assert!(mounted.finish(gate, &held).is_err());
    assert!(Home::attach(home, dir, gate, 15, mounted.archive.as_ref()).is_err());
    let fresh = Home::open(home, dir, gate, 15).unwrap();
    assert!(fresh.fetch(gate, delayed, &mut w).is_err());
    assert!(fresh.finish(gate, &held).is_err());
    assert_eq!(fresh.rebind(gate, &held, &mut w).unwrap(), expected);
    let current = fresh.resolve(gate, q, &mut w).unwrap().unwrap();
    let pending = fresh.fetch(gate, current, &mut w).unwrap();
    let mut bytes = fs::read(target).unwrap();
    *bytes.last_mut().unwrap() ^= 1;
    replace(target, &bytes);
    assert!(fresh.finish(gate, &pending).is_err());
    assert!(fresh.point(gate, q, &mut w).is_err());
    assert!(Home::open(home, dir, gate, 15).is_err());
}
