use super::*;
use crate::next::{Encoding, Engine, IndexLayout, Placement};
use qoredb::{Mutation, Operation, TransactionRequest};
use std::fs;
mod recovery;
mod stale;

fn pin(id: u64) -> Blob {
    Blob {
        lane: Lane::Index,
        revision: 2,
        id,
        bytes: 64,
        digest: "0".repeat(64),
    }
}

#[test]
fn first_pair_last_pair_and_extent_boundaries() {
    assert_eq!(offset(0), 0);
    assert_eq!(offset(1), BANK);
    assert_eq!(extent(2 * WIDTH - 1), 0);
    assert_eq!(offset(2 * WIDTH - 1) + BANK, EXTENT_BYTES);
    assert_eq!(extent(2 * WIDTH), 1);
    assert_eq!(offset(2 * WIDTH), 0);
    let mut n = CAPACITY - 1;
    assert!(address(&mut n, Some(&pin(u64::MAX))).is_err());
    assert_eq!(address(&mut n, None).unwrap(), u64::MAX - 1);
    assert!(matches!(address(&mut n, None), Err(Error::Limit(_))));
    assert_eq!(address(&mut n, Some(&pin(u64::MAX - 1))).unwrap(), u64::MAX);
    assert_eq!(address(&mut n, Some(&pin(u64::MAX))).unwrap(), u64::MAX - 1);
    assert_eq!(n, CAPACITY);
    assert_eq!(offset(u64::MAX) + BANK, EXTENT_BYTES);
}

#[test]
fn envelope_cannot_be_swapped_or_extended() {
    let id = StoreId([3; 16]);
    let raw = vec![7; BANK as usize - HEADER];
    let mut p = pin(3);
    let full = frame(id, p.revision, p.id, raw.clone()).unwrap();
    assert_eq!(full.len() as u64, BANK);
    p.bytes = BANK;
    assert!(frame(id, 2, 3, vec![0; raw.len() + 1]).is_err());
    assert!(frame(id, 2, 3, vec![]).is_err());
    assert!(unframe(StoreId([2; 16]), &p, full.clone()).is_err());
    for i in [0, 16, 24, 28, 32] {
        let mut bad = full.clone();
        bad[i] ^= 1;
        assert!(unframe(id, &p, bad).is_err());
    }
    assert_eq!(unframe(id, &p, full).unwrap(), raw);
}

#[test]
fn address_size_accounts_for_internal_pages() {
    fn tree_pages(mut n: u64) -> u64 {
        let mut total = 0;
        while n > 0 {
            n = n.div_ceil(16);
            total += n;
            if n == 1 {
                break;
            }
        }
        total
    }
    // Grant full packs, perfectly dense pages and the entire state tree for free.
    let minimum = |n: u64| tree_pages(n) + tree_pages(n.div_ceil(8));
    assert_eq!(minimum(28_633_115_200), 1 << 31);
    assert_eq!(minimum(28_633_115_201), (1 << 31) + 1);
    assert_eq!(minimum(3_586_439_360_000), 268_982_952_011);
    assert_eq!(minimum(17_994_439_360_000), 1_349_582_952_011);
}

#[test]
fn sparse_high_extent_uses_the_whole_bank_id() {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("db");
    let mut db = seed(&home);
    let old = db.decision(1).unwrap();
    let domain = db.head.domain;
    // These two slots have identical low 32 bits. Exercise the actual
    // positioned I/O and identity checks, not a simulated store of this size.
    let high = 1u64 << 32;
    for id in [high, u64::MAX] {
        let mut p = pin(id);
        let raw = frame(domain, p.revision, id, vec![42; 100]).unwrap();
        p.bytes = raw.len() as u64;
        p.digest = digest(&raw);
        let file = File::create_new(path(&db.disk.layout, extent(id))).unwrap();
        file.set_len(EXTENT_BYTES).unwrap();
        file.write_all_at(&raw, offset(id)).unwrap();
        file.sync_all().unwrap();
        assert!(read(&mut db.disk, &p, id / 2).is_err());
        let result = read(&mut db.disk, &p, id / 2 + 1).unwrap();
        assert_eq!(unframe(domain, &p, result).unwrap(), vec![42; 100]);
    }
    assert_eq!(db.decision(1).unwrap(), old);
}

fn seed(home: &std::path::Path) -> Engine {
    let mut db = Engine::create_with_index(Layout::local(home), IndexLayout::Paired).unwrap();
    let base = db.pin("main", None).unwrap();
    let req = TransactionRequest {
        request_id: "first".into(),
        conditions: vec![],
        mutations: vec![Mutation {
            entity: "one".into(),
            event_time: None,
            operation: Operation::Put {
                payload: "value".into(),
            },
        }],
    };
    db.transact(&base, &req).unwrap();
    assert_eq!(db.index_pairs(), 3);
    db
}

#[test]
fn relocation_preserves_other_trees_and_toggles_only_the_selected_pair() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("db");
    let mut db = seed(&home);
    let original = db.head.clone();
    let p = path(&db.disk.layout, 0);
    let file = existing(&db.disk.layout, 0, true).unwrap();
    // Initial roots for these single-page trees are 0, 2 and 4.
    let mut others = vec![0; 4 * BANK as usize];
    file.read_exact_at(&mut others, offset(2)).unwrap();
    for i in 1..=9 {
        let before = db.work();
        db.relocate(1, Placement::Online, Encoding::Framed).unwrap();
        assert_eq!(db.head.requests, original.requests);
        assert_eq!(db.head.state, original.state);
        assert_eq!(db.index_pairs(), 3);
        assert_eq!(db.work().index_syncs - before.index_syncs, 1);
        assert_eq!(db.work().index_dir_syncs, before.index_dir_syncs);
        assert_eq!(db.work().index_created, 1);
        let mut h = [0; HEADER];
        file.read_exact_at(&mut h, offset(i % 2)).unwrap();
        assert_eq!(&h[16..24], &db.head.revision.to_le_bytes());
        let mut now = vec![0; others.len()];
        file.read_exact_at(&mut now, offset(2)).unwrap();
        assert_eq!(now, others);
    }
    assert_eq!(p.metadata().unwrap().len(), EXTENT_BYTES);
    file.write_all_at(&[85], offset(0)).unwrap();
    drop(db);
    let mut db = Engine::open(&home).unwrap();
    assert_eq!(db.decision(1).unwrap().position, 1);
    file.write_all_at(&[85, 99, 11], offset(1) + HEADER as u64)
        .unwrap();
    assert!(db.decision(1).is_err());
    drop(db);
    assert!(Engine::open(&home).is_err());
}

#[test]
fn unselected_file_blocks_first_allocation_without_becoming_owned() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("db");
    let mut engine = Engine::create_with_index(Layout::local(&home), IndexLayout::Paired).unwrap();
    let path = path(&engine.disk.layout, 0);
    fs::write(&path, b"unrelated file").unwrap();
    assert!(matches!(
        engine.subscribe("blocked"),
        Err(Error::OutcomeUnknown(_))
    ));
    assert!(matches!(engine.info(), Err(Error::NeedsRecovery)));
    drop(engine);
    let engine = Engine::open(&home).unwrap();
    assert_eq!(engine.info().unwrap().consumers, 0);
    assert_eq!(fs::read(path).unwrap(), b"unrelated file");
    assert!(!home.join("PENDING").exists());
}
