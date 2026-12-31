//! Admission cap, repeated local folds with an unrelated arena withheld, scopes and extremes.
use super::codec::Capsule;
use super::fold::fold_arena;
use super::format::{MAX_BATCH, PageKind, Rule, Suffix, name_of, suffix_of};
use super::gate::Meter;
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, build_batch, publish_proposal, submit, submit_group};
use super::store::{Phase, Store, release, reserve};
use super::support::{capsule, check_all, high_for, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

fn no_writes(delta: &Meter) -> bool {
    delta.route_write_bytes == 0
        && delta.rule_write_bytes == 0
        && delta.page_write_bytes == 0
        && delta.tape_write_bytes == 0
        && delta.retired_files == 0
}

fn admission(root: &Path, m: &mut Meter) -> Value {
    let dir = root.join("admission");
    let adm = Store::create(&dir, m).unwrap();
    let gate = adm.gate.clone();
    let mut writer = adm.open_writer(&gate, m).unwrap();
    reserve(&adm, &gate, &mut writer, 8, m).unwrap();
    assert_eq!(gate.reserved(), 8);
    let before = m.clone();
    assert_eq!(
        reserve(&adm, &gate, &mut writer, 1, m).unwrap_err(),
        "ninth"
    );
    let ninth_reserve = m.diff(&before);
    assert!(no_writes(&ninth_reserve));
    let ninth_row = capsule(1, name_for(1, 0x7777, &suffix_value(90)), 1);
    let before = m.clone();
    assert_eq!(
        submit(&adm, &gate, &mut writer, &ninth_row, Interrupt::None, m).unwrap_err(),
        "ninth"
    );
    let ninth_submit = m.diff(&before);
    assert!(no_writes(&ninth_submit));
    let group: Vec<Capsule> = (90..99)
        .map(|v| capsule(1, name_for(1, 0x8888, &suffix_value(v)), v))
        .collect();
    assert_eq!(
        submit_group(&adm, &gate, &mut writer, &group, Interrupt::None, m).unwrap_err(),
        "group cap"
    );
    assert_eq!(
        release(&adm, &gate, &mut writer, 9, m).unwrap_err(),
        "reserve underflow"
    );
    release(&adm, &gate, &mut writer, 1, m).unwrap();
    assert_eq!(gate.reserved(), 7);
    assert_eq!(
        submit_group(&adm, &gate, &mut writer, &group[..2], Interrupt::None, m).unwrap_err(),
        "ninth"
    );
    let res = submit(&adm, &gate, &mut writer, &ninth_row, Interrupt::None, m).unwrap();
    assert_eq!((res.ordinal, gate.reserved()), (1, 7));
    assert_eq!(
        release(&adm, &gate, &mut writer, 8, m).unwrap_err(),
        "reserve underflow"
    );
    let reader = adm.open_reader(&gate, m).unwrap();
    let hit = lookup_name(&adm, &gate, &reader, 1, &ninth_row.name, m)
        .unwrap()
        .unwrap();
    assert!(same(&hit, &ninth_row));
    json!({
        "batch_cap": MAX_BATCH,
        "reserved_at_eight": 8,
        "ninth_reserve": ninth_reserve,
        "ninth_submit": ninth_submit,
        "group_cap_refused": true,
        "release_underflow_refused": true,
        "submit_after_release": res.ordinal,
        "reserved_after_submit": gate.reserved(),
    })
}

fn scope_and_extreme(root: &Path, m: &mut Meter) -> Value {
    let mut scope = Meter::default();
    let dir1 = root.join("scopes");
    let s1 = Store::create(&dir1, &mut scope).unwrap();
    let g1 = s1.gate.clone();
    let mut w1 = s1.open_writer(&g1, &mut scope).unwrap();
    let suffix = suffix_value(777);
    let row1 = capsule(1, name_for(1, 0x5555, &suffix), 1);
    let row2 = capsule(2, row1.name, 2);
    submit(&s1, &g1, &mut w1, &row1, Interrupt::None, &mut scope).unwrap();
    submit(&s1, &g1, &mut w1, &row2, Interrupt::None, &mut scope).unwrap();
    assert_eq!(suffix_of(&row1.name), suffix_of(&row2.name));
    let reader = s1.open_reader(&g1, &mut scope).unwrap();
    let a = lookup_name(&s1, &g1, &reader, 1, &row1.name, &mut scope)
        .unwrap()
        .unwrap();
    let b = lookup_name(&s1, &g1, &reader, 2, &row2.name, &mut scope)
        .unwrap()
        .unwrap();
    assert!(same(&a, &row1) && same(&b, &row2));
    let arena1 = high_for(1, 0x5555);
    let arena2 = super::format::high_of(2, &row1.name);
    let pin2 = g1.route_pin(arena2).unwrap();
    let raw2 = fs::read(s1.path(&pin2)).unwrap();
    fold_arena(&s1, &g1, &mut w1, arena1, Interrupt::None, &mut scope).unwrap();
    assert_eq!(g1.route_pin(arena2), Some(pin2.clone()));
    assert_eq!(fs::read(s1.path(&pin2)).unwrap(), raw2);
    let reader = s1.open_reader(&g1, &mut scope).unwrap();
    let a = lookup_name(&s1, &g1, &reader, 1, &row1.name, &mut scope)
        .unwrap()
        .unwrap();
    let b = lookup_name(&s1, &g1, &reader, 2, &row2.name, &mut scope)
        .unwrap()
        .unwrap();
    assert!(same(&a, &row1) && same(&b, &row2));

    let mut extreme = Meter::default();
    let dir2 = root.join("extremes");
    let s2 = Store::create(&dir2, &mut extreme).unwrap();
    let g2 = s2.gate.clone();
    let mut w2 = s2.open_writer(&g2, &mut extreme).unwrap();
    let high = [2, 255, 255, 255];
    let zero: Suffix = [0u8; 13];
    let ones: Suffix = [0xffu8; 13];
    let first = capsule(2, name_of(high, &zero), 1);
    let second = capsule(2, name_of(high, &ones), 2);
    assert_eq!(second.name, [255; 16]);
    submit_group(
        &s2,
        &g2,
        &mut w2,
        &[first, second],
        Interrupt::None,
        &mut extreme,
    )
    .unwrap();
    let all_zero = capsule(2, [0; 16], 3);
    submit(&s2, &g2, &mut w2, &all_zero, Interrupt::None, &mut extreme).unwrap();
    assert_eq!(name_of(high, &zero)[..3], high[1..]);
    let reader = s2.open_reader(&g2, &mut extreme).unwrap();
    for row in [first, second, all_zero] {
        let got = lookup_name(&s2, &g2, &reader, 2, &row.name, &mut extreme)
            .unwrap()
            .unwrap();
        assert!(same(&got, &row));
    }
    fold_arena(&s2, &g2, &mut w2, high, Interrupt::None, &mut extreme).unwrap();
    let reader = s2.open_reader(&g2, &mut extreme).unwrap();
    for row in [first, second, all_zero] {
        let got = lookup_name(&s2, &g2, &reader, 2, &row.name, &mut extreme)
            .unwrap()
            .unwrap();
        assert!(same(&got, &row));
    }
    let max_rule = Rule::from_coordinate(1, 2, 336, 336).unwrap();
    assert_eq!(max_rule.coeff, 113_568);
    assert!(Rule::from_coordinate(1, 2, 337, 0).is_err());
    let route = s2
        .read_route(
            high,
            &g2.route_pin(high).unwrap(),
            Phase::Lookup,
            &mut extreme,
        )
        .unwrap();
    let page = s2
        .read_page(
            high,
            &route.base[0].page,
            PageKind::Base,
            Phase::Lookup,
            &mut extreme,
        )
        .unwrap();
    assert_eq!(page.slots.len(), 2);
    assert_eq!(page.slots[0].suffix, zero);
    assert_eq!(page.slots[1].suffix, ones);
    let value = json!({
        "equal_suffix_bytes": 13,
        "equal_suffix_scopes": {"scope1": true, "scope2": true, "fold_one_keeps_other": true},
        "equal_full_id_distinct_scopes":row1.name==row2.name && a.position!=b.position,
        "extreme_arena": super::format::arena_hex(high),
        "zero_suffix_rank": 0,
        "all_one_suffix_rank": 1,
        "max_rule_coefficient": max_rule.coeff,
        "invalid_coordinate_refused": true,
        "extreme_work": extreme,
    });
    m.merge(&scope);
    m.merge(&extreme);
    value
}

pub fn run(root: &Path) -> (Meter, Meter, Value) {
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let admission_value = admission(root, &mut m);
    let scopes_value = scope_and_extreme(root, &mut m);

    let dir = root.join("rebase");
    let mut store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let arena = high_for(1, 0x5555);
    let other = high_for(2, 0x5555);
    let mut rows: Vec<Capsule> = Vec::new();
    for batch in 0..6u64 {
        let group: Vec<Capsule> = (0..5u64)
            .map(|i| {
                let v = (batch * 5 + i + 1) * 100;
                capsule(1, name_for(1, 0x5555, &suffix_value(v)), batch * 5 + i + 1)
            })
            .collect();
        submit_group(&store, &gate, &mut writer, &group, Interrupt::None, &mut m).unwrap();
        rows.extend(group);
    }
    assert_eq!(rows.len(), 30);
    let other_rows: Vec<Capsule> = (0..5u64)
        .map(|i| {
            let v = (i + 1) * 100 + 50;
            capsule(2, name_for(2, 0x5555, &suffix_value(v)), 31 + i)
        })
        .collect();
    submit_group(
        &store,
        &gate,
        &mut writer,
        &other_rows,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    rows.extend(other_rows.clone());
    let other_pin = gate.route_pin(other).unwrap();
    let other_route = store
        .read_route(other, &other_pin, Phase::Lookup, &mut m)
        .unwrap();
    let other_paths: Vec<_> = std::iter::once(other_pin.clone())
        .chain(std::iter::once(other_route.rule_pin()))
        .chain(
            other_route
                .base
                .iter()
                .map(|b| b.page.pin(other))
                .chain(other_route.packs.iter().map(|p| p.pin(other))),
        )
        .collect();
    let other_saved: Vec<Vec<u8>> = other_paths
        .iter()
        .map(|p| fs::read(store.path(p)).unwrap())
        .collect();
    let tape_before = fs::read(dir.join("tape.bin")).unwrap();
    let tape_seals_before = fs::read(dir.join("tape.seal")).unwrap();
    store.withheld.insert(other);
    let withheld_before = m.withheld_reads;
    let folds_before = m.folds_completed;
    let fold_deltas: Vec<Meter> = (0..2)
        .map(|_| {
            let before = m.clone();
            fold_arena(&store, &gate, &mut writer, arena, Interrupt::None, &mut m).unwrap();
            m.diff(&before)
        })
        .collect();
    let lag = capsule(1, name_for(1, 0x5555, &suffix_value(900_001)), 100);
    let lag_prop = build_batch(&store, &gate, std::slice::from_ref(&lag), &mut m).unwrap();
    let before = m.clone();
    fold_arena(&store, &gate, &mut writer, arena, Interrupt::None, &mut m).unwrap();
    let third_delta = m.diff(&before);
    assert_eq!(m.folds_completed - folds_before, 3);
    assert_eq!(m.withheld_reads, withheld_before);
    assert_eq!(fs::read(dir.join("tape.bin")).unwrap(), tape_before);
    assert_eq!(fs::read(dir.join("tape.seal")).unwrap(), tape_seals_before);
    let before = m.clone();
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &lag_prop,
            std::slice::from_ref(&lag),
            Interrupt::None,
            &mut m,
        )
        .unwrap_err(),
        "old-proposal"
    );
    let lag_stale_delta = m.diff(&before);
    assert!(no_writes(&lag_stale_delta));
    let reader = store.open_reader(&gate, &mut oracle).unwrap();
    for row in &rows[..30] {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut oracle)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
    }
    let replay = submit(
        &store,
        &gate,
        &mut writer,
        &rows[0],
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert!(replay.replay && replay.ordinal == 1);
    let ordinal_other = lookup_ordinal(&store, &gate, &reader, 31, &mut oracle).unwrap();
    assert!(same(&ordinal_other, &other_rows[0]));
    let before = m.clone();
    assert_eq!(
        lookup_name(&store, &gate, &reader, 2, &other_rows[0].name, &mut m).unwrap_err(),
        "withheld"
    );
    let withheld_delta = m.diff(&before);
    assert_eq!(withheld_delta.withheld_reads, 1);
    store.withheld.clear();
    assert_eq!(gate.route_pin(other), Some(other_pin.clone()));
    for (pin, saved) in other_paths.iter().zip(other_saved.iter()) {
        assert_eq!(&fs::read(store.path(pin)).unwrap(), saved);
    }
    let reader = store.open_reader(&gate, &mut oracle).unwrap();
    for (idx, row) in rows.iter().enumerate() {
        let got = lookup_name(&store, &gate, &reader, row.scope, &row.name, &mut oracle)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
        assert_eq!(got.position, idx as u64 + 1);
    }
    let res = submit(&store, &gate, &mut writer, &lag, Interrupt::None, &mut m).unwrap();
    assert_eq!(res.ordinal, rows.len() as u64 + 1);
    rows.push(lag);
    let tape_after_lag = fs::read(dir.join("tape.bin")).unwrap();
    assert_eq!(tape_after_lag.len(), rows.len() * 96);
    assert_eq!(tape_after_lag[..tape_before.len()], tape_before);
    fold_arena(&store, &gate, &mut writer, arena, Interrupt::None, &mut m).unwrap();
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    let route = store
        .read_route(
            arena,
            &gate.route_pin(arena).unwrap(),
            Phase::Lookup,
            &mut oracle,
        )
        .unwrap();
    assert_eq!(route.base.len(), 2);
    assert_eq!(route.packs.len(), 0);
    assert_eq!(route.rule_count, 0);
    let mut cuts_ok = true;
    for (i, base) in route.base.iter().enumerate() {
        let page = store
            .read_page(
                arena,
                &base.page,
                PageKind::Base,
                Phase::Lookup,
                &mut oracle,
            )
            .unwrap();
        cuts_ok &= page.slots[0].suffix == base.cut;
        if i > 0 {
            cuts_ok &= route.base[i - 1].cut < base.cut;
        }
        assert!(page.slots.windows(2).all(|w| w[0].suffix < w[1].suffix));
    }
    assert!(cuts_ok);
    let summary = json!({
        "admission": admission_value,
        "scopes_extremes": scopes_value,
        "repeated_folds": {
            "arena": "015555",
            "folds_while_other_withheld": 3,
            "folds_completed_total": m.folds_completed - folds_before,
            "fold_deltas": fold_deltas,
            "third_delta": third_delta,
            "other_arena_withheld": true,
            "other_reads_during_folds": 0,
            "other_route_pin_unchanged": true,
            "other_files_unchanged": true,
            "other_ordinal_replay_while_withheld": true,
            "withheld_lookup_delta": withheld_delta,
            "old_proposal_refused": "old-proposal",
            "old_proposal_delta": lag_stale_delta,
            "lagging_replay": {"replay": true, "ordinal": 1},
            "tape_bytes_unchanged": true,
            "answer_positions_unchanged": true,
            "final_base_pages": route.base.len(),
            "final_packs": route.packs.len(),
            "final_rules": route.rule_count,
            "cuts_recomputed": cuts_ok,
            "rows_verified": rows.len(),
        },
        "oracle": oracle,
        "work": m,
    });
    (m, oracle, summary)
}
