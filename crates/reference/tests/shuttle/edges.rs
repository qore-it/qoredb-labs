//! Full-domain IDs, the price witness, pinned recovery and real capacity.
use super::{
    checks::{capsule, content_eq},
    codec::Capsule,
    files::{Meter, Store, leaf_path, selector_path, tape_path, tape_seal_path},
    format::{self, Answer, B, MAX_LEAVES},
    lookup::{lookup_ordinal, scoped},
    update::{Interrupt, submit},
};
use serde_json::{Value, json};
use std::{fs, path::Path};

fn row(scope: u8, x: u128, tag: u64) -> Capsule {
    let mut cap = capsule(x.to_be_bytes(), tag);
    cap.scope = scope;
    cap
}

fn recheck(store: &Store, rows: &[Capsule], oracle: &mut Meter) {
    let gate = &store.gate;
    let reader = store.open_reader(gate, oracle).unwrap();
    for (i, cap) in rows.iter().enumerate() {
        let hit = scoped(store, gate, &reader, cap.scope, &cap.name, oracle)
            .unwrap()
            .unwrap();
        assert!(content_eq(&hit, cap));
        assert_eq!(hit.position, i as u64 + 1);
        assert_eq!(
            lookup_ordinal(store, gate, &reader, hit.position, oracle),
            Ok(hit)
        );
    }
}

fn price_path(dir: &Path) -> Value {
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(dir, &mut m).unwrap();
    let g = &store.gate;
    let mut writer = store.open_writer(g, &mut m).unwrap();
    let mut rows = vec![];
    for x in (1..=32u128).map(|x| 10 * x).chain([325, 85]) {
        let a = row(1, x, x as u64);
        submit(&store, g, &mut writer, &a, Interrupt::None, &mut m).unwrap();
        rows.push(a);
    }
    let occupancy = |m: &mut Meter| {
        store
            .selector(m)
            .unwrap()
            .0
            .leaves
            .iter()
            .map(|l| l.count)
            .collect::<Vec<_>>()
    };
    assert_eq!(occupancy(&mut oracle), [8, 1, 8, 8, 8, 1]);
    let before = m.clone();
    let mut verified = 0;
    for x in 171..=178 {
        let c = row(1, x, x as u64);
        let result = submit(&store, g, &mut writer, &c, Interrupt::None, &mut m).unwrap();
        let expected = if x < 178 { (0, 2) } else { (2, 0) };
        assert_eq!(
            (result.stats.carry_left, result.stats.carry_right),
            expected
        );
        assert_eq!(result.validation.touched.len(), 3);
        rows.push(c);
        recheck(&store, &rows, &mut oracle);
        verified += rows.len();
    }
    let delta = m.diff(&before);
    assert_eq!(delta.data_write_bytes, 8 * 3 * 24);
    assert_eq!(delta.data_writes, 8 * 3 * 2);
    assert_eq!(occupancy(&mut oracle), [8, 2, 8, 8, 8, 8]);
    json!({"carry_updates":8,"right_ties":7,"left_only":1,"rechecked":verified,
        "changes":delta,"work":m,"oracle":oracle})
}

fn extremes(dir: &Path) -> Value {
    let mut m = Meter::default();
    let store = Store::create(dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let g = &gate;
    let mut w = store.open_writer(g, &mut m).unwrap();
    let mut rows = vec![];
    for scope in [2, 1] {
        for x in [0, u128::MAX, 1 << 127, 1] {
            let cap = row(scope, x, rows.len() as u64 + 1);
            let prior = fs::read(selector_path(dir)).unwrap();
            submit(&store, g, &mut w, &cap, Interrupt::None, &mut m).unwrap();
            let selected = fs::read(selector_path(dir)).unwrap();
            fs::write(selector_path(dir), prior).unwrap();
            assert_eq!(Store::open(dir, g, &mut m).unwrap_err(), "selector pin");
            fs::write(selector_path(dir), selected).unwrap();
            rows.push(cap);
        }
    }
    drop(store);
    let (store, _) = Store::open(dir, g, &mut m).unwrap();
    let mut oracle = Meter::default();
    recheck(&store, &rows, &mut oracle);
    let reader = store.open_reader(g, &mut m).unwrap();
    let mut data = fs::read(tape_path(dir)).unwrap();
    let saved = data.clone();
    let mut seals = fs::read(tape_seal_path(dir)).unwrap();
    let prior = seals.clone();
    data[17] ^= 1;
    let tape: &[u8; 96] = data[..96].try_into().unwrap();
    assert_ne!(Answer::decode(tape).unwrap().intent, rows[0].intent);
    seals[..32].copy_from_slice(&format::tape_seal(1, tape));
    fs::write(tape_path(dir), data).unwrap();
    fs::write(tape_seal_path(dir), seals).unwrap();
    assert_eq!(
        lookup_ordinal(&store, g, &reader, 1, &mut m),
        Err("tape block")
    );
    assert_eq!(
        scoped(&store, g, &reader, 2, &rows[0].name, &mut m),
        Err("tape block")
    );
    let c = row(1, 22, 9);
    assert_eq!(
        submit(&store, g, &mut w, &c, Interrupt::None, &mut m).unwrap_err(),
        "tape block"
    );
    fs::write(tape_path(dir), saved).unwrap();
    fs::write(tape_seal_path(dir), prior).unwrap();
    let path = leaf_path(dir, 1);
    let old = fs::read(&path).unwrap();
    fs::remove_file(&path).unwrap();
    assert!(scoped(&store, g, &reader, 2, &rows[0].name, &mut m).is_err());
    assert!(content_eq(
        &lookup_ordinal(&store, g, &reader, 1, &mut m).unwrap(),
        &rows[0]
    ));
    fs::write(path, old).unwrap();
    recheck(&store, &rows, &mut oracle);
    json!({"same_names_two_scopes":4,"rollback_refusals":8,"zero_and_max":true,
        "resealed_tape_refused":true,"independent_replay":true,"work":m,"oracle":oracle})
}

fn limit(dir: &Path) -> Value {
    let mut m = Meter::default();
    let store = Store::create(dir, &mut m).unwrap();
    let g = &store.gate;
    let mut w = store.open_writer(g, &mut m).unwrap();
    let max = (B * MAX_LEAVES) as u64;
    for i in 1..=max {
        let c = row(1, u128::from(i), i);
        assert_eq!(
            submit(&store, g, &mut w, &c, Interrupt::None, &mut m)
                .unwrap()
                .ordinal,
            i
        );
    }
    let before = m.clone();
    let next = row(1, u128::MAX, max + 1);
    assert_eq!(
        submit(&store, g, &mut w, &next, Interrupt::None, &mut m).unwrap_err(),
        "leaf cap"
    );
    assert_eq!(m.directory_writes, before.directory_writes);
    assert_eq!(m.journal_write_bytes, before.journal_write_bytes);
    assert_eq!(m.tape_writes, before.tape_writes);
    let reader = store.open_reader(g, &mut m).unwrap();
    for i in [1, max] {
        assert!(content_eq(
            &lookup_ordinal(&store, g, &reader, i, &mut m).unwrap(),
            &row(1, u128::from(i), i)
        ));
    }
    json!({"last":max,"first_refused":max+1,"work":m})
}

pub fn check(base: &Path) -> Value {
    json!({"pitch":price_path(&base.join("pitch")),"scope":extremes(&base.join("scoped")),
        "capacity":limit(&base.join("limit"))})
}
