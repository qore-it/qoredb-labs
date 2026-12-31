use super::super::*;
use crate::next::{Encoding, Engine, IndexLayout, Placement, crash};

fn seeded(tmp: &tempfile::TempDir) -> Layout {
    let layout = Layout::local(tmp.path().join("db"));
    crash::seed(&layout.home, IndexLayout::Paired);
    layout
}

#[test]
fn abandoned_slots_do_not_resurface_under_the_same_revision() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = seeded(&tmp);
    crash::interrupt_as(&layout.home, "staged", "append");
    let mut db = Engine::open(&layout.home).unwrap();
    assert_eq!(db.info().unwrap().revision, 1);
    assert_eq!(db.index_pairs(), 3);
    // Only one of the paths staged by the lost transaction is redone.
    db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
    assert_eq!(db.info().unwrap().revision, 2);
    drop(db);
    let mut db = Engine::open(&layout.home).unwrap();
    for i in 0..7 {
        assert!(db.outcome("main", &format!("req/{i}")).unwrap().is_none());
    }
    let cut = db.pin("main", None).unwrap();
    assert_eq!(db.get(&cut, "k1").unwrap(), None);
    assert_eq!(db.verify_pack(1).unwrap().placement, Placement::Online);
    let rows = crash::growth(&db);
    db.transact_batch(&rows).unwrap();
    assert!(db.index_pairs() > WIDTH);
    assert!(db.outcome("main", "req/1").unwrap().is_none());
}

#[test]
fn verified_non_root_change_required_before_discarding_the_journal() {
    for index in [IndexLayout::Paired, IndexLayout::Darn] {
        damaged_child(index);
    }
}

fn damaged_child(index: IndexLayout) {
    let tmp = tempfile::tempdir().unwrap();
    let layout = Layout::local(tmp.path().join("db"));
    crash::seed(&layout.home, index);
    crash::interrupt_as(&layout.home, "selected", "append");
    // Splitting state replaces pair 2, adds a second leaf at 3 and
    // a new parent at 4. The clean tip route never visits this leaf.
    let bank = 6;
    let file = existing(&layout, 0, true).unwrap();
    let mut header_bytes = [0; HEADER];
    file.read_exact_at(&mut header_bytes, offset(bank)).unwrap();
    assert_eq!(&header_bytes[16..24], &2u64.to_le_bytes());
    assert_eq!(&header_bytes[24..32], &bank.to_le_bytes());
    let mut saved = [0; 12];
    file.read_exact_at(&mut saved, offset(bank) + HEADER as u64)
        .unwrap();
    file.write_all_at(&[0; 12], offset(bank) + HEADER as u64)
        .unwrap();
    assert!(matches!(
        Engine::open(&layout.home),
        Err(Error::Corrupt("index bank digest"))
    ));
    assert!(layout.home.join("PENDING").exists());
    file.write_all_at(&saved, offset(bank) + HEADER as u64)
        .unwrap();
    file.sync_all().unwrap();
    let mut db = Engine::open(&layout.home).unwrap();
    assert_eq!(db.work().recovered_switches, 1);
    assert_eq!(db.work().index_retired, 3);
    assert!(db.work().index_retired_bytes > 0);
    assert_eq!(db.index_pairs(), 5);
    assert_eq!(db.verify_pack(8).unwrap().decisions, 8);
}

#[test]
fn interrupted_growth_cleans_only_new_extents() {
    for index in [IndexLayout::Paired, IndexLayout::Darn] {
        for stage in ["extent-created", "staged", "selected"] {
            let tmp = tempfile::tempdir().unwrap();
            let layout = Layout::local(tmp.path().join("db"));
            crash::seed(&layout.home, index);
            crash::interrupt_as(&layout.home, stage, "grow");
            assert!(path(&layout, 1).exists());
            let mut db = Engine::open(&layout.home).unwrap();
            let selected = stage == "selected";
            if !selected {
                assert_eq!(db.work().retired_files, 3);
                assert!(db.work().retired_bytes > EXTENT_BYTES);
            }
            assert_eq!(path(&layout, 1).exists(), selected);
            assert_eq!(db.index_pairs() > WIDTH, selected);
            assert_eq!(db.info().unwrap().decisions, if selected { 9 } else { 1 });
            assert_eq!(db.verify_pack(1).unwrap().decisions, 1);
            let group = crash::growth(&db);
            let outcomes = db.transact_batch(&group).unwrap();
            assert_eq!(db.work().switches, u64::from(!selected));
            assert_eq!(outcomes.len(), 8);
            let cut = db.pin("main", None).unwrap();
            let last = db.get(&cut, "lots/7/255").unwrap().unwrap();
            assert_eq!(last.id.transaction, 9);
            assert_eq!(last.id.ordinal, 255);
            assert_eq!(db.verify_pack(9).unwrap().decisions, 8);
            drop(db);
            let mut reopened = Engine::open(&layout.home).unwrap();
            assert_eq!(reopened.get(&cut, "lots/7/255").unwrap(), Some(last));
        }
    }
}

#[test]
fn retained_request_root_is_required_before_removing_prior_data() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = seeded(&tmp);
    crash::interrupt_as(&layout.home, "selected", "move");
    let file = existing(&layout, 0, true).unwrap();
    let mut saved = [0; HEADER];
    file.read_exact_at(&mut saved, offset(2)).unwrap();
    file.write_all_at(&[0; HEADER], offset(2)).unwrap();
    assert!(Engine::open(&layout.home).is_err());
    let old = layout.home.join("hot/0000000000000001-00000000.bin");
    assert!(old.exists() && layout.home.join("PENDING").exists());
    file.write_all_at(&saved, offset(2)).unwrap();
    file.sync_all().unwrap();
    let mut db = Engine::open(&layout.home).unwrap();
    assert_eq!(db.verify_pack(1).unwrap().placement, Placement::Online);
    assert!(!old.exists() && !layout.home.join("PENDING").exists());
    assert_eq!(db.work().index_retired, 1);
    assert_eq!(db.work().retired_files, 2);
}

#[test]
fn metadata_only_switch_and_interrupted_retirement() {
    for stage in ["before-index-sync", "selected", "before-ack"] {
        let tmp = tempfile::tempdir().unwrap();
        let layout = seeded(&tmp);
        crash::interrupt_as(&layout.home, stage, "consumer");
        let mut db = Engine::open(&layout.home).unwrap();
        let selected = stage != "before-index-sync";
        assert_eq!(db.info().unwrap().consumers, u64::from(selected));
        assert_eq!(db.subscribe("recovered").unwrap().after, 0);
        assert_eq!(db.work().switches, u64::from(!selected));
        assert_eq!(db.index_pairs(), 3);
        assert_eq!(db.deliver("recovered", 8).unwrap().items().len(), 1);
    }
}

#[test]
fn missing_selected_extent_never_means_a_miss() {
    let tmp = tempfile::tempdir().unwrap();
    let layout = seeded(&tmp);
    let mut db = Engine::open(&layout.home).unwrap();
    std::fs::remove_file(path(&layout, 0)).unwrap();
    assert!(db.outcome("main", "unknown").is_err());
    assert!(matches!(db.info(), Err(Error::NeedsRecovery)));
    drop(db);
    assert!(Engine::open(&layout.home).is_err());
}
