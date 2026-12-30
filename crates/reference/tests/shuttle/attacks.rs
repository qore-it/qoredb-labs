//! Re-sealed wrong member, ordinal and route plans rejected before selection.
use super::checks::{capsule, config, content_eq, delta, seq_name};
use super::files::{Meter, Store, journal_path, load_leaf, selector_get};
use super::format::{LeafData, Slot, name_seal, ord_seal};
use super::lookup::lookup;
use super::route::Plan;
use super::update::{Interrupt, publish_plan, stage_plan, submit};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

fn restage(store: &Store, before: &super::format::Selector, plan: &mut Plan, m: &mut Meter) {
    let ids: BTreeSet<u32> = plan.changes.iter().map(|c| c.leaf).collect();
    for id in ids {
        let old_desc = before.leaves.iter().find(|d| d.id == id).unwrap().clone();
        let mut data: LeafData = load_leaf(&store.dir, &old_desc, m).unwrap();
        for c in plan.changes.iter().filter(|c| c.leaf == id) {
            let slot = usize::from(c.slot);
            if c.lane == 0 {
                let mut name = [0u8; 16];
                name.copy_from_slice(c.after_value());
                let ordinal = data.slots[slot].map_or(0, |s| s.ordinal);
                data.slots[slot] = Some(Slot { name, ordinal });
            } else {
                let ordinal = u64::from_le_bytes(c.after[..8].try_into().unwrap());
                let name = data.slots[slot].map_or([0u8; 16], |s| s.name);
                data.slots[slot] = Some(Slot { name, ordinal });
            }
        }
        let desc = data.desc().unwrap();
        let target = plan.after.leaves.iter_mut().find(|d| d.id == id).unwrap();
        *target = desc;
    }
}

fn find_change(plan: &Plan, slot: u8, lane: u8) -> usize {
    plan.changes
        .iter()
        .position(|c| c.slot == slot && c.lane == lane)
        .unwrap()
}

pub(super) fn run(root: &Path) -> (Meter, Value) {
    let dir = root.join("attacks");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let (mut writer, _) = config(&store, &gate, &mut m);
    let a = capsule(seq_name(1, 10), 10);
    submit(&store, &gate, &mut writer, &a, Interrupt::None, &mut m).unwrap();
    let (before, before_digest) = store.selector(&mut m).unwrap();
    let b = capsule(seq_name(1, 20), 20);
    let base = stage_plan(&store, &gate, &writer, &b, &mut m).unwrap();
    let leaf_id = base.changes[0].leaf;
    let slot = base.changes[0].slot;
    let scope = before.leaves[0].scope;

    let mut wrong = base.clone();
    let name_i = find_change(&wrong, slot, 0);
    let ord_i = find_change(&wrong, slot, 1);
    let bad_name = seq_name(1, 30);
    wrong.changes[name_i].after[..16].copy_from_slice(&bad_name);
    wrong.changes[name_i].after_seal = name_seal(scope, leaf_id, slot, &bad_name);
    let ordinal = u64::from_le_bytes(wrong.changes[ord_i].after[..8].try_into().unwrap());
    wrong.changes[ord_i].after_seal = ord_seal(scope, leaf_id, slot, &bad_name, ordinal);
    restage(&store, &before, &mut wrong, &mut m);
    let before_m = m.clone();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &wrong,
            &b,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "wrong-interval"
    );
    let d = delta(&m, &before_m);
    assert_eq!(
        (
            d.data_write_bytes,
            d.tape_write_bytes,
            d.directory_write_bytes
        ),
        (0, 0, 0)
    );
    assert_eq!(selector_get(&dir, &mut m).unwrap().1, before_digest);
    assert!(!journal_path(&dir).exists());

    let mut position = base.clone();
    let ord_i = find_change(&position, slot, 1);
    position.changes[ord_i].after[..8].copy_from_slice(&999u64.to_le_bytes());
    position.changes[ord_i].after_seal = ord_seal(scope, leaf_id, slot, &b.name, 999);
    restage(&store, &before, &mut position, &mut m);
    let before_m = m.clone();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &position,
            &b,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "wrong-interval"
    );
    let d = delta(&m, &before_m);
    assert_eq!(
        (
            d.data_write_bytes,
            d.tape_write_bytes,
            d.directory_write_bytes
        ),
        (0, 0, 0)
    );
    assert_eq!(selector_get(&dir, &mut m).unwrap().1, before_digest);
    assert!(!journal_path(&dir).exists());

    let mut route = base.clone();
    route.after.leaves[0].cut = seq_name(1, 5);
    let before_m = m.clone();
    assert_eq!(
        publish_plan(
            &store,
            &gate,
            &mut writer,
            &route,
            &b,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "wrong-route"
    );
    let d = delta(&m, &before_m);
    assert_eq!(
        (
            d.data_write_bytes,
            d.tape_write_bytes,
            d.directory_write_bytes
        ),
        (0, 0, 0)
    );
    assert_eq!(selector_get(&dir, &mut m).unwrap().1, before_digest);
    assert!(!journal_path(&dir).exists());

    let result = submit(&store, &gate, &mut writer, &b, Interrupt::None, &mut m).unwrap();
    assert_eq!((result.ordinal, result.replay), (2, false));
    let reader = store.open_reader(&gate, &mut m).unwrap();
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &b.name, &mut m)
            .unwrap()
            .unwrap(),
        &b
    ));
    assert!(content_eq(
        &lookup(&store, &gate, &reader, &a.name, &mut m)
            .unwrap()
            .unwrap(),
        &a
    ));
    (
        m,
        json!({
            "wrong_member_rejected": true,
            "wrong_position_rejected": true,
            "wrong_route_rejected": true,
            "restaged_seals": true,
            "writes_before_selection": 0,
            "clean_after_rejections": true,
        }),
    )
}
