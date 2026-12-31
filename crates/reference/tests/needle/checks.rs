//! Ordinary 107-decision run, stale miss, shared scopes, retries and cold refill.
use super::codec::Capsule;
use super::data;
use super::format::{
    MAX_ARENAS, MAX_RULES, MAX_TOTAL_PAGES, MAX_TOTAL_RULES, Result, Suffix, arena_hex, suffix_of,
};
use super::gate::Meter;
use super::lookup::{Resident, lookup_name};
use super::route::{Interrupt, submit};
use super::store::{Phase, Store};
use super::support::{check_all, high_for, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

fn heads_at(rows: &[Capsule], n: usize) -> (u64, u64) {
    let max = |scope| {
        rows[..n]
            .iter()
            .filter(|r| r.scope == scope)
            .map(|r| u64::from_le_bytes(r.origin[16..24].try_into().unwrap()))
            .max()
            .unwrap()
    };
    (max(1), max(2))
}

fn limits_value(store: &Store, gate: &super::gate::Gate, m: &mut Meter) -> Result<Value> {
    let mut per_arena = Vec::new();
    let mut total_pages = 0usize;
    let mut total_rules = 0usize;
    for arena in gate.arenas() {
        let pin = gate.route_pin(arena).ok_or("missing route")?;
        let route = store.read_route(arena, &pin, Phase::Lookup, m)?;
        let rules = store.read_rule(arena, &route, Phase::Lookup, m)?;
        let live = route.live_pages();
        total_pages += live;
        total_rules += rules.rules.len();
        per_arena.push(json!({
            "arena": arena_hex(arena),
            "base_pages": route.base.len(),
            "packs": route.packs.len(),
            "live_pages": live,
            "rules": rules.rules.len(),
            "remaining_base_pages": super::format::MAX_BASE_PAGES - route.base.len(),
            "remaining_pages": super::format::MAX_PAGES - live,
            "remaining_rules": MAX_RULES - rules.rules.len(),
            "next_page": route.next_page,
            "generation": route.generation,
        }));
    }
    let arenas = per_arena.len();
    assert_eq!(gate.footprint(), (total_pages as u16, total_rules as u16));
    Ok(json!({
        "per_arena": per_arena,
        "global": {
            "arenas_used": arenas,
            "remaining_arenas": MAX_ARENAS - arenas,
            "total_live_pages": total_pages,
            "remaining_total_pages": MAX_TOTAL_PAGES - total_pages,
            "total_rules": total_rules,
            "remaining_total_rules": MAX_TOTAL_RULES - total_rules,
        },
    }))
}

pub fn ordinary(
    root: &Path,
    rows: &[Capsule],
    fixture: &data::Fixture,
    heads: (u64, u64),
) -> (Meter, Meter, Meter, Value) {
    let dir = root.join("ordinary");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let mut cold = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let mut peak = 0u64;
    for (idx, row) in rows[..51].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (idx as u64 + 1, false));
    }
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let pending = rows[51];
    let cached = Resident::load(
        &store,
        reader,
        super::format::capsule_arena(&pending).unwrap(),
        Phase::Lookup,
        &mut oracle,
    )
    .unwrap();
    assert!(
        cached
            .find(&store, pending.scope, &pending.name, &mut oracle)
            .unwrap()
            .is_none()
    );
    assert_eq!(
        (heads_at(rows, 51), heads_at(rows, 52), heads),
        (heads, heads, heads)
    );
    assert_eq!((pending.events, pending.conflict), (0, [0; 5]));
    let look = lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m).unwrap();
    assert!(look.is_none());
    let before_52 = m.replacement_overlap_bytes;
    let res = submit(
        &store,
        &gate,
        &mut writer,
        &pending,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!((res.ordinal, res.replay), (52, false));
    peak = peak.max(m.replacement_overlap_bytes - before_52);
    assert_eq!(
        cached.find(&store, pending.scope, &pending.name, &mut oracle),
        Err("stale-selector")
    );
    drop(cached);
    assert_eq!(
        lookup_name(&store, &gate, &reader, pending.scope, &pending.name, &mut m),
        Err("stale-selector")
    );
    assert_eq!(
        lookup_name(&store, &gate, &reader, rows[0].scope, &rows[0].name, &mut m),
        Err("stale-selector")
    );
    let after = store.open_reader(&gate, &mut m).unwrap();
    let got = lookup_name(&store, &gate, &after, pending.scope, &pending.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(same(&got, &pending));
    for (offset, row) in rows[52..].iter().enumerate() {
        let before = m.replacement_overlap_bytes;
        let res = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        peak = peak.max(m.replacement_overlap_bytes - before);
        assert_eq!((res.ordinal, res.replay), (offset as u64 + 53, false));
    }
    let updates = m.clone();
    assert_eq!(updates.route_write_bytes, updates.route_readback_bytes);
    assert_eq!(updates.rule_write_bytes, updates.rule_readback_bytes);
    assert_eq!(updates.page_write_bytes, updates.page_readback_bytes);
    assert_eq!(updates.tape_write_bytes, updates.tape_readback_bytes);
    assert_eq!(
        store.tape_lengths().unwrap(),
        (rows.len() as u64, rows.len() as u64)
    );
    assert_eq!(
        fs::metadata(dir.join("tape.bin")).unwrap().len(),
        rows.len() as u64 * 96
    );
    assert_eq!(
        fs::metadata(dir.join("tape.seal")).unwrap().len(),
        rows.len() as u64 * 32
    );
    check_all(&store, &gate, rows, &mut oracle).unwrap();
    let final_reader = store.open_reader(&gate, &mut oracle).unwrap();
    for row in rows {
        let got = lookup_name(
            &store,
            &gate,
            &final_reader,
            row.scope,
            &row.name,
            &mut oracle,
        )
        .unwrap()
        .unwrap();
        assert!(same(&got, row));
    }
    let mut shared = 0u64;
    let mut by_suffix: BTreeMap<Suffix, (Option<Capsule>, Option<Capsule>)> = BTreeMap::new();
    for row in rows {
        let entry = by_suffix.entry(suffix_of(&row.name)).or_default();
        if row.scope == 1 {
            entry.0 = Some(*row);
        } else {
            entry.1 = Some(*row);
        }
    }
    for (left, right) in by_suffix.values().filter_map(|(a, b)| Some(((*a)?, (*b)?))) {
        assert_eq!(suffix_of(&left.name), suffix_of(&right.name));
        let a = lookup_name(
            &store,
            &gate,
            &final_reader,
            left.scope,
            &left.name,
            &mut oracle,
        )
        .unwrap()
        .unwrap();
        let b = lookup_name(
            &store,
            &gate,
            &final_reader,
            right.scope,
            &right.name,
            &mut oracle,
        )
        .unwrap()
        .unwrap();
        assert!(same(&a, &left) && same(&b, &right));
        shared += 1;
    }
    assert_eq!(shared as usize, fixture.shared_ids);
    let before = m.clone();
    let absent = name_for(1, 0, &suffix_value(0xffff_ffff_ffff_0001));
    assert!(rows.iter().all(|r| r.name != absent));
    assert_eq!(
        lookup_name(&store, &gate, &final_reader, 1, &absent, &mut m).unwrap(),
        None
    );
    let absent2 = name_for(2, 0, &suffix_value(0xffff_ffff_ffff_0002));
    assert!(rows.iter().all(|r| r.name != absent2));
    assert_eq!(
        lookup_name(&store, &gate, &final_reader, 2, &absent2, &mut m).unwrap(),
        None
    );
    let empty_arena = high_for(1, 0x1234);
    let empty_name = name_for(1, 0x1234, &suffix_value(77));
    let before_empty = m.clone();
    assert_eq!(
        lookup_name(&store, &gate, &final_reader, 1, &empty_name, &mut m).unwrap(),
        None
    );
    let empty_delta = m.diff(&before_empty);
    assert_eq!(
        (
            empty_delta.route_reads,
            empty_delta.page_reads,
            empty_delta.tape_reads
        ),
        (0, 0, 0)
    );
    let negative_delta = m.diff(&before);
    assert_eq!(negative_delta.tape_reads, 0);
    assert_eq!(negative_delta.page_reads, 2);
    assert!(gate.route_pin(empty_arena).is_none());
    let before = m.clone();
    let mut retries = 0u64;
    let mut refused = 0u64;
    for row in rows {
        let mut changed = *row;
        changed.intent[0] ^= 1;
        assert_eq!(
            submit(
                &store,
                &gate,
                &mut writer,
                &changed,
                Interrupt::None,
                &mut m
            )
            .unwrap_err(),
            "changed-intent"
        );
        refused += 1;
        let replay = submit(&store, &gate, &mut writer, row, Interrupt::None, &mut m).unwrap();
        assert!(replay.replay && replay.ordinal == row.position);
        retries += 1;
    }
    assert_eq!(
        (retries, refused),
        (fixture.exact_retries as u64, fixture.changed_refused as u64)
    );
    let retry_delta = m.diff(&before);
    assert_eq!(
        (
            retry_delta.route_write_bytes,
            retry_delta.rule_write_bytes,
            retry_delta.page_write_bytes,
            retry_delta.tape_write_bytes,
            retry_delta.retired_files
        ),
        (0, 0, 0, 0, 0)
    );
    let retained = gate.retained();
    let limit = limits_value(&store, &gate, &mut oracle).unwrap();
    drop(store);
    let (cold_store, recovery) = Store::open(&dir, &gate, &mut cold).unwrap();
    assert_eq!(recovery, super::gate::Recovery::Clean);
    assert_eq!(
        cold.cold_refill_reads + cold.page_reads + cold.tape_reads,
        0
    );
    let cold_reader = cold_store.open_reader(&gate, &mut cold).unwrap();
    let mut cache = BTreeMap::new();
    for arena in gate.arenas() {
        cache.insert(
            arena,
            Resident::load(&cold_store, cold_reader, arena, Phase::Cold, &mut cold).unwrap(),
        );
    }
    let refill = cold.clone();
    for row in rows {
        let view = &cache[&super::format::capsule_arena(row).unwrap()];
        let got = view
            .find(&cold_store, row.scope, &row.name, &mut cold)
            .unwrap()
            .unwrap();
        assert!(same(&got, row));
        assert_eq!(got.position, row.position);
    }
    let hits = cold.diff(&refill);
    assert_eq!(
        (
            hits.route_reads,
            hits.rule_reads,
            hits.page_reads,
            hits.tape_reads
        ),
        (0, 0, 107, 107)
    );
    let before = cold.clone();
    for (scope, name) in [(1, absent), (2, absent2)] {
        let view = &cache[&super::format::high_of(scope, &name)];
        assert!(
            view.find(&cold_store, scope, &name, &mut cold)
                .unwrap()
                .is_none()
        );
    }
    let misses = cold.diff(&before);
    assert_eq!(
        (
            misses.route_reads,
            misses.rule_reads,
            misses.page_reads,
            misses.tape_reads
        ),
        (0, 0, 2, 0)
    );
    let summary = json!({
        "rows": rows.len(),
        "negatives": 2,
        "empty_arena_delta": empty_delta,
        "negative_delta": negative_delta,
        "shared_suffixes_across_scopes": shared,
        "heads": {"main": heads.0, "side": heads.1},
        "stale_miss_decision": 52,
        "stale_miss_then_hit": true,
        "old_reader_refused_after_52": true,
        "retries": retries,
        "changed_intents_refused": refused,
        "retry_delta": retry_delta,
        "peak_replacement_overlap_bytes": peak,
        "limits": limit,
        "binding": {
            "arenas": retained.arenas,
            "selected_pins_per_arena_max": retained.selected_pins_per_arena_max,
            "answer_seals": retained.tape_pins,
            "rules_copied": 0,
        },
        "retained": retained,
        "cold_refill": refill,
        "warm_hits":hits,"warm_misses":misses,
        "oracle": oracle,
        "ordinary_work": m,
    });
    (m, oracle, cold, summary)
}
