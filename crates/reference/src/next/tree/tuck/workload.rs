//! Matched baseline workload for Tuck on one generated Keel store.
//!
//! `index` must be Paired or Darn; its default bank-write policy is used.
//! `observe(phase, head, capture)` runs after every publication with the
//! writes staged by that publication and all selected index reads since the
//! previous observation. Phase 0 replays Darn's 771 decisions in 260
//! publications plus one separate read-only pending-delivery observation
//! (empty `writes`). Phase 1 adds 257 publications of three decisions with
//! six 93-byte puts each over 18 keys spread 41 apart modulo 771. Returns
//! the cumulative `Engine::work()` snapshots after phase 0 and phase 1.
//! Capture is disabled before reopen and history/pin/retry checks.

use super::Capture;
use crate::next::{
    Decision, Engine, Error, Head, IndexLayout, Layout, Pin, Submission, Work, clasp::Mode,
    disk::digest, skein::Policy,
};

include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/weft/input.rs"));

pub(in crate::next::tree) fn replay(
    index: IndexLayout,
    observe: impl FnMut(usize, &Head, Capture),
) -> [Work; 2] {
    configured(index, Mode::Original, observe, |_, _| ()).0
}

pub(in crate::next::tree) fn configured<T>(
    index: IndexLayout,
    mode: Mode,
    observe: impl FnMut(usize, &Head, Capture),
    audit: impl FnOnce(&mut Engine, Vec<Decision>) -> T,
) -> ([Work; 2], T) {
    with_packs(index, mode, Policy::Off, observe, audit)
}

pub(in crate::next::tree) fn with_packs<T>(
    index: IndexLayout,
    mode: Mode,
    policy: Policy,
    observe: impl FnMut(usize, &Head, Capture),
    audit: impl FnOnce(&mut Engine, Vec<Decision>) -> T,
) -> ([Work; 2], T) {
    run_in(
        index,
        mode,
        policy,
        |root| Engine::create_with_index(Layout::local(root), index).unwrap(),
        observe,
        audit,
    )
}

pub(in crate::next::tree) fn run_in<T>(
    index: IndexLayout,
    mode: Mode,
    policy: Policy,
    create: impl FnOnce(&std::path::Path) -> Engine,
    mut observe: impl FnMut(usize, &Head, Capture),
    audit: impl FnOnce(&mut Engine, Vec<Decision>) -> T,
) -> ([Work; 2], T) {
    assert!(
        matches!(index, IndexLayout::Paired | IndexLayout::Darn),
        "Tuck baseline requires Paired or Darn"
    );
    let workspace = tempfile::tempdir().unwrap();
    let root = workspace.path().join("tuck");
    let mut db = create(&root);
    db.disk.skein = policy;
    db.disk.clasp = mode;
    let mut history = Vec::new();
    assert_eq!(db.index_layout(), index);
    assert_eq!(db.index_pairs(), 0);
    let original = db.pin("main", None).unwrap();

    let mut first_two = Vec::new();
    let mut first = None;
    let mut phase0_last = None;
    let mut early_pin = None;
    let mut fork_pin = None;
    let mut advanced = None;
    let mut latest = None;

    db.disk.capture = Some(Default::default());
    let mut switch = |db: &mut Engine, phase: usize| {
        let capture = std::mem::take(db.disk.capture.as_mut().unwrap());
        observe(phase, &db.head, capture);
    };

    let mut position = 0u64;
    for pack in 0..257u64 {
        let group: Vec<_> = (1..=3).map(|j| input(&original, 3 * pack + j)).collect();
        let result = db.transact_batch(&group).unwrap();
        assert_eq!(result.len(), 3);
        for (row, item) in result.iter().zip(&group) {
            position += 1;
            assert_eq!(row.position, position);
            assert_eq!(row.outcome.sequence, Some(row.position));
            assert_eq!(row.outcome.request_id, item.request.request_id);
            assert_eq!(row.events.len(), item.request.mutations.len());
            assert_eq!(
                row.intent,
                digest(&serde_json::to_vec(&(&item.base, &item.request)).unwrap())
            );
            history.push(row.clone());
            if position <= 2 {
                first_two.push(row.clone());
            }
            if position == 1 {
                first = Some((item.clone(), row.clone()));
            }
            if position == 771 {
                phase0_last = Some((item.clone(), row.clone()));
            }
        }
        switch(&mut db, 0);
        if pack == 0 {
            let early = db.pin("main", Some(2)).unwrap();
            let side = db.fork("fork", &early).unwrap();
            switch(&mut db, 0);
            db.subscribe("billing").unwrap();
            switch(&mut db, 0);
            let start = db.deliver("billing", 1).unwrap();
            let next = db.acknowledge(&start).unwrap();
            assert_eq!(next.after, 1);
            switch(&mut db, 0);
            early_pin = Some(early);
            fork_pin = Some(side);
            advanced = Some(next);
        }
    }
    assert_eq!(position, 771);
    let pending = db.deliver("billing", 5).unwrap();
    let pending_items = pending.items().to_vec();
    let pending_cursor = pending.cursor();
    switch(&mut db, 0);
    let growth = db.work();
    assert_eq!(growth.switches, 260);
    if policy.widths() == [3] {
        assert_eq!(growth.index_writes, 3837);
        assert_eq!(growth.index_reads, 8823);
    }

    for group_index in 0..257u64 {
        let base = db.pin("main", None).unwrap();
        let mut group = Vec::with_capacity(3);
        for tx in 0..3u64 {
            let mut mutations = Vec::with_capacity(6);
            for j in tx * 6..tx * 6 + 6 {
                let key = 1 + (group_index + 41 * j) % 771;
                let payload = update_payload(group_index, key);
                mutations.push(put(&format!("inventory/{key:04}"), &payload));
            }
            group.push(Submission {
                base: base.clone(),
                request: TransactionRequest {
                    request_id: format!("update/{group_index:03}/{tx:02}"),
                    conditions: vec![],
                    mutations,
                },
            });
        }
        let result = db.transact_batch(&group).unwrap();
        assert_eq!(result.len(), 3);
        for (row, item) in result.iter().zip(&group) {
            position += 1;
            assert_eq!(row.position, position);
            assert_eq!(row.outcome.sequence, Some(row.position));
            assert_eq!(row.outcome.request_id, item.request.request_id);
            assert_eq!(row.events.len(), 6);
            assert_eq!(
                row.intent,
                digest(&serde_json::to_vec(&(&item.base, &item.request)).unwrap())
            );
            history.push(row.clone());
            if group_index == 256 && position == 1542 {
                latest = Some((item.clone(), row.clone()));
            }
        }
        switch(&mut db, 1);
    }
    assert_eq!(position, 1542);
    let second = db.work();
    assert_eq!(second.switches - growth.switches, 257);
    db.disk.capture = None;

    let (first_sub, first_dec) = first.unwrap();
    let (phase0_last_sub, phase0_last_dec) = phase0_last.unwrap();
    let (latest_sub, latest_dec) = latest.unwrap();
    let old_0001 = first_two[0].events[0].clone();
    let old_0002 = first_two[1].events[0].clone();
    let early = early_pin.unwrap();
    let side = fork_pin.unwrap();
    let advanced = advanced.unwrap();

    drop(db);
    let mut db = Engine::open(&root).unwrap();
    db.disk.skein = policy;
    db.disk.clasp = mode;
    assert_eq!(db.index_layout(), index);
    assert_eq!(db.decision(1).unwrap(), first_dec);
    assert_eq!(db.decision(latest_dec.position).unwrap(), latest_dec);
    assert_eq!(
        db.outcome("main", &first_dec.outcome.request_id).unwrap(),
        Some(first_dec.clone())
    );
    assert_eq!(
        db.outcome("main", &latest_dec.outcome.request_id).unwrap(),
        Some(latest_dec.clone())
    );
    assert_eq!(
        db.transact(&first_sub.base, &first_sub.request).unwrap(),
        first_dec
    );
    assert_eq!(
        db.transact(&phase0_last_sub.base, &phase0_last_sub.request)
            .unwrap(),
        phase0_last_dec
    );
    assert_eq!(
        db.transact(&latest_sub.base, &latest_sub.request).unwrap(),
        latest_dec
    );
    for sub in [&first_sub, &phase0_last_sub, &latest_sub] {
        let mut changed = sub.request.clone();
        changed.mutations[0].event_time = Some(501);
        assert!(matches!(
            db.transact(&sub.base, &changed),
            Err(Error::RequestConflict)
        ));
    }
    assert_eq!(db.subscribe("billing").unwrap(), advanced);
    let delivery = db.deliver("billing", 5).unwrap();
    assert_eq!(delivery.items(), pending_items.as_slice());
    assert_eq!(delivery.cursor(), pending_cursor);
    for pin in [&early, &side] {
        assert_eq!(
            db.get(pin, "inventory/0001").unwrap().as_ref(),
            Some(&old_0001)
        );
        assert_eq!(
            db.get(pin, "inventory/0002").unwrap().as_ref(),
            Some(&old_0002)
        );
        assert_eq!(db.get(pin, "inventory/0003").unwrap(), None);
        assert_eq!(db.feed(pin, 0, 5).unwrap(), first_two);
    }
    ([growth, second], audit(&mut db, history))
}

fn update_payload(group: u64, key: u64) -> String {
    let mut value = format!("item {key} group {group}");
    value.extend(std::iter::repeat_n('0', 93 - value.len()));
    assert_eq!(value.len(), 93);
    value
}
