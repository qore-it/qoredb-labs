//! Cross both global limits by ordinary admissions. Keep this stress
//! separate from the 107-row compatibility and cost measurements.
use super::{
    fold::fold_arena,
    gate::Meter,
    route::{Interrupt, submit_group},
    store::Store,
    support::{capsule, check_all, high_for, name_for, suffix_value},
    tamper::no_write,
};
use serde_json::{Value, json};
use std::path::Path;

pub fn run(root: &Path) -> Value {
    let dir = root.join("capacity");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = &store.gate;
    let mut writer = store.open_writer(gate, &mut m).unwrap();
    let mut rows = vec![];
    let key = |i: u16, j: u64| capsule(1, name_for(1, i, &suffix_value(j)), u64::from(i) * 100 + j);
    for i in 0..63 {
        let row = key(i, 0);
        submit_group(&store, gate, &mut writer, &[row], Interrupt::None, &mut m).unwrap();
        rows.push(row);
        if i >= 16 {
            continue;
        }
        let mut next = 1;
        // 60 packets, four of them doubletons, in each of 16 arenas.
        for packet in 0..60 {
            let len = if packet < 4 { 2 } else { 1 };
            let batch = (next..next + len).map(|j| key(i, j)).collect::<Vec<_>>();
            submit_group(&store, gate, &mut writer, &batch, Interrupt::None, &mut m).unwrap();
            rows.extend(batch);
            next += len;
        }
    }
    assert_eq!(gate.footprint(), (1023, 1024));
    let mut denied = vec![];
    for (i, j, msg) in [
        (16, 1, "global rules"),
        (63, 0, ""),
        (16, 1, "global pages"),
        (64, 0, "arena cap"),
    ] {
        let row = key(i, j);
        let generation = gate.generation();
        let before = m.clone();
        let result = submit_group(&store, gate, &mut writer, &[row], Interrupt::None, &mut m);
        if msg.is_empty() {
            assert_eq!(result.unwrap().ordinal, rows.len() as u64 + 1);
            rows.push(row);
            assert_eq!(gate.footprint(), (1024, 1024));
        } else {
            let err = result.unwrap_err();
            assert_eq!(err, msg);
            assert!(no_write(&m.diff(&before)));
            assert_eq!(gate.generation(), generation);
            assert!(!gate.dirty());
            denied.push(err);
        }
        assert_eq!(gate.through(), rows.len() as u64);
    }
    fold_arena(
        &store,
        gate,
        &mut writer,
        high_for(1, 0),
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(gate.footprint(), (966, 960));
    let retry = key(16, 1);
    let accepted =
        submit_group(&store, gate, &mut writer, &[retry], Interrupt::None, &mut m).unwrap();
    rows.push(retry);
    assert_eq!(accepted.ordinal, rows.len() as u64);
    assert_eq!(gate.footprint(), (967, 961));
    let (opened, _) = Store::open(&dir, gate, &mut m).unwrap();
    let mut oracle = Meter::default();
    check_all(&opened, gate, &rows, &mut oracle).unwrap();
    json!({"refused":denied,"replayed":rows.len(),"after_fold":gate.footprint(),
        "last":accepted.ordinal,"work":m,"oracle":oracle})
}
