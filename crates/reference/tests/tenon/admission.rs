//! Ninth reservation/submit refusal, release underflow and group cap.
use super::codec::Capsule;
use super::gate::Meter;
use super::lookup::lookup_name;
use super::route::{Interrupt, build_batch, submit, submit_group};
use super::store::{Store, release, reserve};
use super::support::{capsule, name_for, suffix_value};
use serde_json::{Value, json};
use std::path::Path;

pub fn run(root: &Path) -> (Meter, Value) {
    let dir = root.join("admission");
    let mut m = Meter::default();
    let adm = Store::create(&dir, &mut m).unwrap();
    let gate = adm.gate.clone();
    let mut writer = adm.open_writer(&gate, &mut m).unwrap();
    reserve(&adm, &gate, &mut writer, 8, &mut m).unwrap();
    assert_eq!(gate.reserved(), 8);
    let before = m.clone();
    assert_eq!(
        reserve(&adm, &gate, &mut writer, 1, &mut m).unwrap_err(),
        "ninth"
    );
    let ninth_reserve = m.diff(&before);
    assert_eq!(
        (
            ninth_reserve.pivot_write_bytes,
            ninth_reserve.tape_write_bytes
        ),
        (0, 0)
    );
    let ninth_row = capsule(1, name_for(0x7777_7777, suffix_value(90)), 1);
    let before = m.clone();
    assert_eq!(
        submit(
            &adm,
            &gate,
            &mut writer,
            &ninth_row,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "ninth"
    );
    let ninth_submit = m.diff(&before);
    assert_eq!(
        (
            ninth_submit.pivot_write_bytes,
            ninth_submit.tape_write_bytes
        ),
        (0, 0)
    );
    let group: Vec<Capsule> = (90..99)
        .map(|v| capsule(1, name_for(0x8888_8888, suffix_value(v)), v))
        .collect();
    assert_eq!(
        submit_group(&adm, &gate, &mut writer, &group, Interrupt::None, &mut m).unwrap_err(),
        "group cap"
    );
    assert_eq!(
        release(&adm, &gate, &mut writer, 9, &mut m).unwrap_err(),
        "reserve underflow"
    );
    release(&adm, &gate, &mut writer, 1, &mut m).unwrap();
    assert_eq!(gate.reserved(), 7);
    assert_eq!(
        build_batch(&adm, &gate, &group[..2], &mut m).unwrap_err(),
        "ninth"
    );
    assert_eq!(
        submit_group(
            &adm,
            &gate,
            &mut writer,
            &group[..2],
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "ninth"
    );
    let res = submit(
        &adm,
        &gate,
        &mut writer,
        &ninth_row,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!((res.ordinal, gate.reserved()), (1, 7));
    assert_eq!(
        release(&adm, &gate, &mut writer, 8, &mut m).unwrap_err(),
        "reserve underflow"
    );
    let reader = adm.open_reader(&gate, &mut m).unwrap();
    assert!(
        lookup_name(&adm, &gate, &reader, 1, &ninth_row.name, &mut m)
            .unwrap()
            .is_some()
    );
    (
        m.clone(),
        json!({
            "reserved_at_eight": 8,
            "ninth_reserve_delta": ninth_reserve,
            "ninth_submit_delta": ninth_submit,
            "group_cap_refused": true,
            "release_underflow_refused": true,
            "release_one": 7,
            "submit_after_release": res.ordinal,
            "reserved_after_submit": gate.reserved(),
            "work": m,
        }),
    )
}

pub fn capacity(root: &Path) -> Value {
    use super::format::{B, MAX_GROUP, MAX_LEAVES};
    let dir = root.join("limits");
    let mut m = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let g = &store.gate;
    let mut writer = store.open_writer(g, &mut m).unwrap();
    let mut rows = vec![];
    for n in 0..MAX_LEAVES {
        let fresh = (0..B)
            .map(|i| {
                let id = (n * B + i) as u64 + 1;
                capsule(1, name_for(1, suffix_value(id)), id)
            })
            .collect::<Vec<_>>();
        assert!(fresh.len() <= MAX_GROUP);
        let result = submit_group(&store, g, &mut writer, &fresh, Interrupt::None, &mut m).unwrap();
        rows.extend(fresh);
        assert_eq!(result.ordinal, rows.len() as u64);
    }
    let prior = g.generation();
    let last = g.through();
    let before = m.clone();
    let extra = capsule(1, name_for(1, suffix_value(last + 1)), last + 1);
    assert_eq!(
        submit(&store, g, &mut writer, &extra, Interrupt::None, &mut m).unwrap_err(),
        "leaf cap"
    );
    assert_eq!(prior, g.generation());
    let diff = m.diff(&before);
    assert_eq!(
        (diff.pivot_writes, diff.residual_writes, diff.tape_writes),
        (0, 0, 0)
    );
    let unrelated = capsule(1, name_for(2, suffix_value(last + 1)), last + 1);
    let result = submit(&store, g, &mut writer, &unrelated, Interrupt::None, &mut m).unwrap();
    assert_eq!(result.ordinal, last + 1);
    rows.push(unrelated);
    let (opened, _) = Store::open(&dir, g, &mut m).unwrap();
    let mut oracle = Meter::default();
    super::support::check_all(&opened, g, &rows, &mut oracle).unwrap();
    json!({"last_in_owner":last,"refused":last+1,"next_prefix_ordinal":result.ordinal,
        "verified":rows.len(),"work":m,"oracle":oracle})
}
