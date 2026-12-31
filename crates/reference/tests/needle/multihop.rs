//! Multi-hop key, false-edge diversion of nonmembers and fold preservation.
use super::codec::Capsule;
use super::fold::fold_arena;
use super::format::{Rule, Suffix, suffix_of};
use super::gate::Meter;
use super::lookup::{Resident, lookup_name};
use super::route::{Interrupt, submit, submit_group};
use super::store::{Phase, Store};
use super::support::{capsule, check_all, high_for, name_for, same, suffix_value};
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::path::Path;

fn find_suffix<F: Fn(&Suffix) -> bool>(
    live: &BTreeSet<Suffix>,
    start: u64,
    ok: F,
) -> (u64, Suffix) {
    for counter in start..start + 8_000_000 {
        let suffix = suffix_value(counter);
        if !live.contains(&suffix) && ok(&suffix) {
            return (counter, suffix);
        }
    }
    panic!("no suffix found from {start}");
}

pub fn run(root: &Path) -> (Meter, Meter, Value) {
    let dir = root.join("multihop");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let scope = 1u8;
    let high = high_for(scope, 0x3333);
    let mut rows: Vec<Capsule> = Vec::new();
    let mut live: BTreeSet<Suffix> = BTreeSet::new();
    let base: Vec<Capsule> = (1..=4u64)
        .map(|i| capsule(scope, name_for(scope, 0x3333, &suffix_value(i * 100)), i))
        .collect();
    submit_group(&store, &gate, &mut writer, &base, Interrupt::None, &mut m).unwrap();
    for row in &base {
        live.insert(suffix_of(&row.name));
    }
    rows.extend(base);
    let (_, s1) = find_suffix(&live, 5_000_000, |_| true);
    let k1 = capsule(scope, name_for(scope, 0x3333, &s1), 5);
    submit(&store, &gate, &mut writer, &k1, Interrupt::None, &mut m).unwrap();
    rows.push(k1);
    live.insert(s1);
    let route1 = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    let rules1 = store
        .read_rule(high, &route1, Phase::Derivation, &mut m)
        .unwrap();
    assert_eq!(rules1.rules.len(), 1);
    let rule1: Rule = rules1.rules[0];
    assert_eq!((rule1.source, rule1.dest), (1, 2));
    let (_, s2) = find_suffix(&live, 10_000_000, |s| rule1.matches(s));
    let k2 = capsule(scope, name_for(scope, 0x3333, &s2), 6);
    submit(&store, &gate, &mut writer, &k2, Interrupt::None, &mut m).unwrap();
    rows.push(k2);
    live.insert(s2);
    let route2 = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    let rules2 = store
        .read_rule(high, &route2, Phase::Derivation, &mut m)
        .unwrap();
    assert_eq!(rules2.rules.len(), 2);
    let rule2: Rule = rules2.rules[1];
    assert_eq!((rule2.source, rule2.dest), (2, 3));
    assert!(rule2.source == rule1.dest);
    let (_, s3) = find_suffix(&live, 20_000_000, |s| rule1.matches(s) && rule2.matches(s));
    let k3 = capsule(scope, name_for(scope, 0x3333, &s3), 7);
    submit(&store, &gate, &mut writer, &k3, Interrupt::None, &mut m).unwrap();
    rows.push(k3);
    live.insert(s3);
    let route3 = store
        .read_route(
            high,
            &gate.route_pin(high).unwrap(),
            Phase::Derivation,
            &mut m,
        )
        .unwrap();
    let rules3 = store
        .read_rule(high, &route3, Phase::Derivation, &mut m)
        .unwrap();
    assert_eq!(rules3.rules.len(), 3);
    let rule3: Rule = rules3.rules[2];
    assert_eq!((rule3.source, rule3.dest), (3, 4));
    assert_eq!((route3.base.len(), route3.packs.len()), (1, 3));
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let warm = Resident::load(&store, reader, high, Phase::Cold, &mut m).unwrap();
    let skipped = [route3.base[0].page, route3.packs[0], route3.packs[1]]
        .map(|pin| store.path(&pin.pin(high)));
    for path in &skipped {
        std::fs::rename(path, path.with_extension("off")).unwrap();
    }
    let before = m.clone();
    let hit3 = warm.find(&store, scope, &k3.name, &mut m).unwrap().unwrap();
    assert!(same(&hit3, &k3));
    let hop3 = m.diff(&before);
    assert_eq!(hop3.edge_hops, 3);
    assert_eq!(
        (hop3.route_reads, hop3.rule_reads, hop3.page_reads),
        (0, 0, 1)
    );
    assert_eq!(warm.find(&store, scope, &k1.name, &mut m), Err("miss-page"));
    for path in &skipped {
        std::fs::rename(path.with_extension("off"), path).unwrap();
    }
    assert!(m.max_edge_hops >= 3);
    let before = m.clone();
    let hit2 = lookup_name(&store, &gate, &reader, scope, &k2.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(same(&hit2, &k2));
    let hop2 = m.diff(&before);
    assert_eq!(hop2.edge_hops, 2);
    let before = m.clone();
    let hit1 = lookup_name(&store, &gate, &reader, scope, &k1.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(same(&hit1, &k1));
    let hop1 = m.diff(&before);
    assert_eq!(hop1.edge_hops, 1);
    let (_, false1) = find_suffix(&live, 30_000_000, |s| rule1.matches(s) && !rule2.matches(s));
    let before = m.clone();
    let negative1 = lookup_name(
        &store,
        &gate,
        &reader,
        scope,
        &name_for(scope, 0x3333, &false1),
        &mut m,
    )
    .unwrap();
    assert!(negative1.is_none());
    let false1_delta = m.diff(&before);
    assert_eq!(false1_delta.edge_hops, 1);
    assert_eq!(false1_delta.tape_reads, 0);
    let (_, false2) = find_suffix(&live, 40_000_000, |s| {
        rule1.matches(s) && rule2.matches(s) && !rule3.matches(s)
    });
    let before = m.clone();
    let negative2 = lookup_name(
        &store,
        &gate,
        &reader,
        scope,
        &name_for(scope, 0x3333, &false2),
        &mut m,
    )
    .unwrap();
    assert!(negative2.is_none());
    let false2_delta = m.diff(&before);
    assert_eq!(false2_delta.edge_hops, 2);
    assert_eq!(false2_delta.tape_reads, 0);
    for seen in [&hop2, &hop1, &false1_delta, &false2_delta] {
        assert_eq!(seen.page_reads, 1);
    }
    let terminal = &skipped[2];
    std::fs::rename(terminal, terminal.with_extension("off")).unwrap();
    assert_eq!(
        warm.find(&store, scope, &name_for(scope, 0x3333, &false2), &mut m),
        Err("miss-page")
    );
    std::fs::rename(terminal.with_extension("off"), terminal).unwrap();
    fold_arena(&store, &gate, &mut writer, high, Interrupt::None, &mut m).unwrap();
    assert_eq!(
        warm.find(&store, scope, &k3.name, &mut m),
        Err("stale-selector")
    );
    check_all(&store, &gate, &rows, &mut oracle).unwrap();
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let before = m.clone();
    let hit3 = lookup_name(&store, &gate, &reader, scope, &k3.name, &mut m)
        .unwrap()
        .unwrap();
    assert!(same(&hit3, &k3));
    let fold_hop = m.diff(&before);
    assert_eq!(fold_hop.edge_hops, 0);
    let route4 = store
        .read_route(high, &gate.route_pin(high).unwrap(), Phase::Lookup, &mut m)
        .unwrap();
    assert_eq!(
        (route4.base.len(), route4.packs.len(), route4.rule_count),
        (1, 0, 0)
    );
    let value = json!({
        "rules": [
            {"source": rule1.source, "dest": rule1.dest, "coordinate": rule1.coordinate()},
            {"source": rule2.source, "dest": rule2.dest, "coordinate": rule2.coordinate()},
            {"source": rule3.source, "dest": rule3.dest, "coordinate": rule3.coordinate()},
        ],
        "multi_hop_key": {"hops": hop3.edge_hops, "hit": true, "delta": hop3},
        "withheld_intermediates":skipped.len(),"missing_negative_terminal_refused":true,
        "second_key_hops": hop2.edge_hops,
        "first_key_hops": hop1.edge_hops,
        "false_edge_negative": {
            "one_hop": {"hops": false1_delta.edge_hops, "tape_reads": false1_delta.tape_reads, "negative": true},
            "two_hop": {"hops": false2_delta.edge_hops, "tape_reads": false2_delta.tape_reads, "negative": true},
        },
        "after_fold": {
            "hops": fold_hop.edge_hops,
            "hit": true,
            "base_pages": route4.base.len(),
            "packs": route4.packs.len(),
            "rules": route4.rule_count,
            "positions_unchanged": true,
        },
        "rows_verified": rows.len(),
        "oracle": oracle,
        "work": m,
    });
    (m, oracle, value)
}
