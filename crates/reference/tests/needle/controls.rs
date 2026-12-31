//! Explicit controls: three full origins share one pack; private per-source and dense fold.
use super::codec::Capsule;
use super::fold::fold_arena;
use super::format::{MembershipPage, PageKind, Slot, Suffix, suffix_of};
use super::gate::{Gate, Meter};
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, submit_group};
use super::store::{Phase, Store};
use super::support::{capsule, high_for, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

fn batch_rows(
    assigned: &[Capsule],
    m: &mut Meter,
    store: &Store,
    gate: &Gate,
    writer: &mut super::gate::Writer,
) -> super::route::SubmitResult {
    submit_group(store, gate, writer, assigned, Interrupt::None, m).unwrap()
}

pub fn run(root: &Path) -> (Meter, Meter, Value) {
    let dir = root.join("shared");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let scope = 1u8;
    let high = high_for(scope, 0x2222);
    let mut rows: Vec<Capsule> = Vec::new();
    let mut tag = 1u64;
    for batch in 0..9u64 {
        let group: Vec<Capsule> = (0..8u64)
            .map(|i| {
                let v = (batch * 8 + i + 1) * 100;
                capsule(scope, name_for(scope, 0x2222, &suffix_value(v)), tag + i)
            })
            .collect();
        let res = batch_rows(&group, &mut m, &store, &gate, &mut writer);
        assert_eq!(res.ordinal, (batch + 1) * 8);
        rows.extend(group);
        tag += 8;
    }
    assert_eq!(rows.len(), 72);
    let fold1 = fold_arena(&store, &gate, &mut writer, high, Interrupt::None, &mut m).unwrap();
    assert_eq!(fold1.kind, super::route::Kind::Fold);
    let route = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    assert_eq!((route.base.len(), route.packs.len()), (3, 0));
    let mut full_pages = Vec::new();
    let mut saved = Vec::new();
    for (idx, base) in route.base.iter().enumerate() {
        let page = store
            .read_page(high, &base.page, PageKind::Base, Phase::Derivation, &mut m)
            .unwrap();
        assert_eq!(page.slots.len(), 24, "full origin page {idx}");
        full_pages.push((base.page, page));
        saved.push(fs::read(store.path(&base.page.pin(high))).unwrap());
    }
    let mut fresh = Vec::new();
    for (idx, (_, page)) in full_pages.iter().enumerate() {
        let mut counter = u64::from_be_bytes(page.slots[0].suffix[5..].try_into().unwrap()) + 1;
        let suffix: Suffix = loop {
            let candidate = suffix_value(counter);
            if page.find(&candidate).is_none() && route.select_base(&candidate) == idx {
                break candidate;
            }
            counter += 1;
        };
        fresh.push(capsule(
            scope,
            name_for(scope, 0x2222, &suffix),
            tag + idx as u64,
        ));
    }
    tag += fresh.len() as u64;
    let before_mixed = m.clone();
    let mixed = submit_group(&store, &gate, &mut writer, &fresh, Interrupt::None, &mut m).unwrap();
    let mixed_delta = m.diff(&before_mixed);
    assert_eq!(mixed.kind, super::route::Kind::Append);
    assert_eq!(
        (
            mixed.stats.inputs,
            mixed.stats.distinct_sources,
            mixed.stats.new_rules,
            mixed.stats.new_pages
        ),
        (3, 3, 3, 1)
    );
    assert_eq!(
        (mixed_delta.page_writes, mixed_delta.page_write_bytes),
        (1, 512)
    );
    let dest = mixed.stats.dest_page;
    let route2 = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    assert_eq!(route2.packs.len(), 1);
    assert_eq!(route2.packs[0].id, dest);
    let pack = store
        .read_page(
            high,
            &route2.packs[0],
            PageKind::Pack,
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    assert_eq!(pack.slots.len(), 3);
    let rules = store
        .read_rule(high, &route2, Phase::Derivation, &mut m)
        .unwrap();
    let shared_rules: Vec<_> = rules.rules.iter().filter(|r| r.dest == dest).collect();
    assert_eq!(shared_rules.len(), 3);
    let mut sources: Vec<u32> = shared_rules.iter().map(|r| r.source).collect();
    sources.sort_unstable();
    sources.dedup();
    assert_eq!(sources.len(), 3);
    for (idx, base) in route.base.iter().enumerate() {
        let page = store
            .read_page(high, &base.page, PageKind::Base, Phase::Derivation, &mut m)
            .unwrap();
        assert_eq!(page.slots.len(), 24);
        assert_eq!(
            fs::read(store.path(&base.page.pin(high))).unwrap(),
            saved[idx]
        );
    }
    rows.extend(fresh.clone());
    let reader = store.open_reader(&gate, &mut oracle).unwrap();
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut oracle)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
        let rev = lookup_ordinal(&store, &gate, &reader, idx as u64 + 1, &mut oracle).unwrap();
        assert!(same(&rev, row));
    }
    let private_dir = root.join("private");
    fs::create_dir_all(&private_dir).unwrap();
    let mut private_writes = 0u64;
    let mut private_bytes = 0u64;
    let mut private_readback = 0u64;
    for (idx, row) in fresh.iter().enumerate() {
        let page = MembershipPage::new(
            PageKind::Pack,
            high,
            vec![Slot {
                suffix: suffix_of(&row.name),
                position: 73 + idx as u64,
            }],
        )
        .unwrap();
        let raw = page.encode().unwrap();
        let path = private_dir.join(format!("private-{idx}.bin"));
        fs::write(&path, raw).unwrap();
        let back = fs::read(&path).unwrap();
        assert_eq!(back, raw);
        private_writes += 1;
        private_bytes += raw.len() as u64;
        private_readback += back.len() as u64;
    }
    let tape_before = fs::read(dir.join("tape.bin")).unwrap();
    let before_dense = m.clone();
    let dense = fold_arena(&store, &gate, &mut writer, high, Interrupt::None, &mut m).unwrap();
    let dense_delta = m.diff(&before_dense);
    assert_eq!(dense.kind, super::route::Kind::Fold);
    assert_eq!(dense.stats.fold_members, 75);
    assert_eq!(
        (dense.stats.fold_old_pages, dense.stats.fold_new_pages),
        (4, 4)
    );
    assert_eq!(
        (dense_delta.page_writes, dense_delta.page_write_bytes),
        (4, 2048)
    );
    assert_eq!(dense_delta.tape_writes, 0);
    assert_eq!(fs::read(dir.join("tape.bin")).unwrap(), tape_before);
    let route3 = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    assert_eq!(
        (route3.base.len(), route3.packs.len(), route3.rule_count),
        (4, 0, 0)
    );
    let last = store
        .read_page(
            high,
            &route3.base[3].page,
            PageKind::Base,
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    assert_eq!(last.slots.len(), 3);
    let reader = store.open_reader(&gate, &mut oracle).unwrap();
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut oracle)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
    }
    let value = json!({
        "shared_page_control": {
            "full_source_pages": 3,
            "each_source_page_slots": 24,
            "distinct_sources": mixed.stats.distinct_sources,
            "rules_sharing_dest": shared_rules.len(),
            "shared_dest_pages": 1,
            "shared_page_entries": pack.slots.len(),
            "source_bytes_unchanged": true,
            "mixed_delta": mixed_delta,
            "mixed_stats": mixed.stats,
            "dest_page_id": dest,
        },
        "private_control": {
            "pages": private_writes,
            "page_bytes": private_bytes,
            "readback_bytes": private_readback,
            "slots_used": 3,
            "unused_slots": 3 * (24 - 1),
            "mixed_page_savings": private_writes - 1,
            "mixed_byte_savings": private_bytes - 512,
        },
        "dense_control": {
            "members": dense.stats.fold_members,
            "old_pages": dense.stats.fold_old_pages,
            "new_base_pages": dense.stats.fold_new_pages,
            "dense_delta": dense_delta,
            "dense_stats": dense.stats,
            "tape_bytes_unchanged": true,
            "last_page_slots": last.slots.len(),
        },
        "rows_verified": rows.len(),
        "a_fresh_tag": tag,
        "oracle": oracle,
        "work": m,
    });
    (m, oracle, value)
}
