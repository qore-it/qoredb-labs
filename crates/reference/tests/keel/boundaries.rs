use super::*;
use qoredb_reference::next::{IndexLayout, Layout};

fn first_file(dir: &Path) -> std::path::PathBuf {
    fs::read_dir(dir)
        .unwrap()
        .map(|f| f.unwrap().path())
        .find(|p| p.extension().is_some_and(|ext| ext == "bin"))
        .unwrap()
}

#[test]
fn missing_copy_is_detected_and_can_be_replaced_without_renumbering() {
    for mode in [IndexLayout::Loose, IndexLayout::Paired, IndexLayout::Darn] {
        repair_and_refuse(mode);
    }
}

fn repair_and_refuse(mode: IndexLayout) {
    let dir = tempfile::tempdir().unwrap();
    let layout = Layout {
        home: dir.path().join("ssd"),
        replica: dir.path().join("second"),
        online: dir.path().join("objects"),
    };
    let mut db = Engine::create_with_index(layout.clone(), mode).unwrap();
    assert!(matches!(Engine::open_at(layout.clone()), Err(Error::Busy)));
    let pin = db.pin("main", None).unwrap();
    let row = input(&pin, 3);
    let result = db.transact(&pin, &row.request).unwrap();
    drop(db);
    let swapped = Layout {
        home: layout.home.clone(),
        replica: layout.online.clone(),
        online: layout.replica.clone(),
    };
    assert!(matches!(Engine::open_at(swapped), Err(Error::Corrupt(_))));
    let primary = first_file(&layout.home.join("hot"));
    fs::write(&primary, b"bad body").unwrap();
    let mut db = Engine::open_at(layout.clone()).unwrap();
    assert_eq!(db.decision(1).unwrap(), result);
    assert!(db.work().fallback_reads >= 2);
    assert!(db.verify_pack(1).is_err());
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    drop(db);
    let mut db = Engine::open_at(layout.clone()).unwrap();
    db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    assert!(!primary.exists());
    db.verify_pack(1).unwrap();
    let mirror = first_file(&layout.replica);
    fs::remove_file(&mirror).unwrap();
    assert_eq!(db.transact(&pin, &row.request).unwrap(), result);
    db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    db.verify_pack(1).unwrap();
    fs::remove_file(first_file(&layout.online)).unwrap();
    fs::remove_file(first_file(&layout.replica)).unwrap();
    assert!(matches!(
        db.outcome("main", &row.request.request_id),
        Err(Error::Corrupt(_))
    ));
    assert!(matches!(
        db.transact(&pin, &row.request),
        Err(Error::NeedsRecovery)
    ));
    drop(db);
    assert!(Engine::open_at(layout).is_err());
}

#[test]
fn unavailable_earlier_body_is_not_scanned_for_later_retries_or_new_ids() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("db");
    let mut db = Engine::create(&home).unwrap();
    let base = db.pin("main", None).unwrap();
    let a = input(&base, 1);
    let b = input(&base, 2);
    db.transact(&base, &a.request).unwrap();
    let p = first_file(&home.join("hot"));
    let r = first_file(&home.join("replica"));
    let after = db.transact(&base, &b.request).unwrap();
    drop(db);
    for path in [p, r] {
        fs::remove_file(path).unwrap();
    }
    let mut db = Engine::open(&home).unwrap();
    assert_eq!(db.transact(&base, &b.request).unwrap(), after);
    let count = db.work().pack_reads;
    assert_eq!(db.outcome("main", "fresh").unwrap(), None);
    assert_eq!(db.work().pack_reads, count);
    assert!(db.transact(&base, &a.request).is_err());
    assert!(matches!(
        db.outcome("main", "fresh"),
        Err(Error::NeedsRecovery)
    ));
}

#[test]
fn corrupted_required_index_refuses_instead_of_absence() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("db");
    let mut db = Engine::create(&home).unwrap();
    let base = db.pin("main", None).unwrap();
    db.transact(&base, &input(&base, 1).request).unwrap();
    for entry in fs::read_dir(home.join("index")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "bin") {
            fs::write(path, b"invalid").unwrap();
        }
    }
    assert!(db.outcome("main", "absent").is_err());
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    drop(db);
    assert!(Engine::open(&home).is_err());
}

#[test]
fn cursor_and_consumer_boundaries_are_durable() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("db");
    let mut db = Engine::create(&home).unwrap();
    let start = db.subscribe("worker").unwrap();
    let pin = db.pin("main", None).unwrap();
    let group = (1..=8).map(|i| input(&pin, i)).collect::<Vec<_>>();
    db.transact_batch(&group).unwrap();
    let one = db.deliver("worker", 1).unwrap();
    let two = db.deliver("worker", 2).unwrap();
    assert_eq!(db.acknowledge(&two).unwrap().after, 2);
    assert!(db.acknowledge(&one).is_err());
    let mut future = start;
    future.after = 9;
    assert!(db.replay(future, 1).is_err());
    assert!(db.replay(start, 0).is_err());
    let another = Engine::create(dir.path().join("other")).unwrap();
    assert!(db.replay(another.beginning().unwrap(), 2).is_err());
    drop(db);
    let mut db = Engine::open(home).unwrap();
    assert_eq!(db.subscribe("worker").unwrap().after, 2);
    let delivery = db.deliver("worker", 6).unwrap();
    assert_eq!(delivery.items()[0].position, 3);
    db.acknowledge(&delivery).unwrap();
    assert!(db.deliver("worker", 2).unwrap().items().is_empty());
}
