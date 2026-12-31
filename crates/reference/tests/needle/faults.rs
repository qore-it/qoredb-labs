//! Permissions, stale publishers/dead evidence and orchestration of fault probes.
use super::codec::Capsule;
use super::gate::Meter;
use super::lookup::{lookup_name, lookup_ordinal};
use super::route::{Interrupt, build_batch, publish_proposal, submit, submit_group};
use super::store::{Phase, Store};
use super::support::{capsule, high_for, name_for, suffix_value};
use super::tamper::no_write;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

pub fn run(root: &Path) -> (Meter, Meter, Value) {
    let dir = root.join("faults");
    let mut m = Meter::default();
    let mut oracle = Meter::default();
    let store = Store::create(&dir, &mut m).unwrap();
    let gate = store.gate.clone();
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    let scope = 1u8;
    let high = high_for(scope, 0x4444);
    let mut rows: Vec<Capsule> = Vec::new();
    let mut tag = 1u64;
    let base: Vec<Capsule> = (0..3u64)
        .map(|i| {
            capsule(
                scope,
                name_for(scope, 0x4444, &suffix_value(1 + i)),
                tag + i,
            )
        })
        .collect();
    submit_group(&store, &gate, &mut writer, &base, Interrupt::None, &mut m).unwrap();
    rows.extend(base);
    tag += 3;
    for v in [11u64, 12] {
        let row = capsule(scope, name_for(scope, 0x4444, &suffix_value(v)), tag);
        submit(&store, &gate, &mut writer, &row, Interrupt::None, &mut m).unwrap();
        rows.push(row);
        tag += 1;
    }
    let reader = store.open_reader(&gate, &mut m).unwrap();
    let perm_row = capsule(scope, name_for(scope, 0x4444, &suffix_value(21)), tag);
    let prepared = build_batch(&store, &gate, std::slice::from_ref(&perm_row), &mut m).unwrap();
    gate.revoke().unwrap();
    assert_eq!(
        build_batch(&store, &gate, &[perm_row], &mut m).unwrap_err(),
        "denied"
    );
    let (reopened, _) = Store::open(&dir, &gate, &mut m).unwrap();
    assert_eq!(reopened.open_reader(&gate, &mut m).unwrap_err(), "denied");
    assert_eq!(store.open_reader(&gate, &mut m).unwrap_err(), "denied");
    assert_eq!(store.open_writer(&gate, &mut m).unwrap_err(), "denied");
    assert_eq!(
        lookup_name(&store, &gate, &reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "old-owner"
    );
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut writer,
            &perm_row,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &prepared,
            std::slice::from_ref(&perm_row),
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-owner"
    );
    gate.regrant().unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "old-owner"
    );
    let mut writer = store.open_writer(&gate, &mut m).unwrap();
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut writer,
            &prepared,
            std::slice::from_ref(&perm_row),
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-proposal"
    );
    let res = submit(
        &store,
        &gate,
        &mut writer,
        &perm_row,
        Interrupt::None,
        &mut m,
    )
    .unwrap();
    assert_eq!(res.ordinal, tag);
    rows.push(perm_row);
    tag += 1;

    let mut stale_writer = writer;
    let mut current = store.open_writer(&gate, &mut m).unwrap();
    let stale_row = capsule(scope, name_for(scope, 0x4444, &suffix_value(31)), tag);
    let stale_prop = build_batch(&store, &gate, std::slice::from_ref(&stale_row), &mut m).unwrap();
    let extra = capsule(scope, name_for(scope, 0x4444, &suffix_value(32)), tag + 1);
    submit(&store, &gate, &mut current, &extra, Interrupt::None, &mut m).unwrap();
    rows.push(extra);
    tag += 2;
    let before = m.clone();
    assert_eq!(
        submit(
            &store,
            &gate,
            &mut stale_writer,
            &stale_row,
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "stale-writer"
    );
    let stale_delta = m.diff(&before);
    assert!(no_write(&stale_delta));
    assert_eq!(
        publish_proposal(
            &store,
            &gate,
            &mut current,
            &stale_prop,
            std::slice::from_ref(&stale_row),
            Interrupt::None,
            &mut m
        )
        .unwrap_err(),
        "old-proposal"
    );
    let current_reader = store.open_reader(&gate, &mut m).unwrap();
    let route_pin = gate.route_pin(high).unwrap();
    let route = store
        .read_route(high, &route_pin, Phase::Lookup, &mut m)
        .unwrap();
    let page_path = store.path(&route.base[0].page.pin(high));
    let saved_page = fs::read(&page_path).unwrap();
    let off = page_path.with_extension("off");
    fs::rename(&page_path, &off).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-page"
    );
    assert!(lookup_ordinal(&store, &gate, &current_reader, 1, &mut m).is_ok());
    fs::rename(&off, &page_path).unwrap();
    let mut bad = saved_page.clone();
    bad[10] ^= 1;
    fs::write(&page_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "page-proof"
    );
    fs::write(&page_path, &saved_page).unwrap();
    let rule_path = store.path(&route.rule_pin());
    let saved_rule = fs::read(&rule_path).unwrap();
    fs::rename(&rule_path, rule_path.with_extension("off")).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-rules"
    );
    fs::rename(rule_path.with_extension("off"), &rule_path).unwrap();
    let mut bad = saved_rule.clone();
    bad[0] ^= 1;
    fs::write(&rule_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "rule-proof"
    );
    fs::write(&rule_path, &saved_rule).unwrap();
    let route_path = store.path(&route_pin);
    let saved_route = fs::read(&route_path).unwrap();
    fs::rename(&route_path, route_path.with_extension("off")).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "miss-route"
    );
    fs::rename(route_path.with_extension("off"), &route_path).unwrap();
    let mut bad = saved_route.clone();
    bad[0] ^= 1;
    fs::write(&route_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "route-proof"
    );
    fs::write(&route_path, &saved_route).unwrap();
    let tape_path = dir.join("tape.bin");
    let seal_path = dir.join("tape.seal");
    let saved_tape = fs::read(&tape_path).unwrap();
    let saved_seals = fs::read(&seal_path).unwrap();
    let mut bad = saved_tape.clone();
    bad[0] ^= 1;
    fs::write(&tape_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "tape-seal"
    );
    assert_eq!(
        lookup_ordinal(&store, &gate, &current_reader, 1, &mut m).unwrap_err(),
        "tape-seal"
    );
    fs::write(&tape_path, &saved_tape).unwrap();
    let mut bad = saved_seals.clone();
    bad[0] ^= 1;
    fs::write(&seal_path, &bad).unwrap();
    assert_eq!(
        lookup_name(&store, &gate, &current_reader, scope, &rows[0].name, &mut m).unwrap_err(),
        "tape-seal"
    );
    fs::write(&seal_path, &saved_seals).unwrap();
    let missing_delta = m.clone();

    let resealed = super::reseal::probes(&store, &gate, &mut current, high, scope, tag, &mut m);
    let (added, interrupts) =
        super::interrupt::interrupts(&store, &mut current, &rows, tag, &mut m, &mut oracle);
    rows.extend(added);
    let mut unique = BTreeSet::new();
    for row in &rows {
        assert!(unique.insert(row.name));
    }
    let value = json!({
        "permissions": {
            "revoked_denied": true,
            "old_reader_refused": "old-owner",
            "regranted_old_reader_refused": "old-owner",
            "old_writer_refused": "old-owner",
            "stale_publisher_refused": "stale-writer",
            "stale_proposal_refused": "old-proposal",
            "fresh_after_regrant": true,
            "stale_delta": stale_delta,
        },
        "missing_damage": {
            "missing_page": "miss-page",
            "page_proof": "page-proof",
            "missing_rule": "miss-rules",
            "rule_proof": "rule-proof",
            "missing_route": "miss-route",
            "route_proof": "route-proof",
            "damaged_tape": "tape-seal",
            "damaged_seal": "tape-seal",
            "ordinal_replay_independent": true,
            "reads_before_reseal": missing_delta.route_reads + missing_delta.page_reads,
        },
        "resealed_probes": resealed,
        "before_switch": interrupts["before_switch"],
        "after_switch": interrupts["after_switch"],
        "rows_verified": rows.len(),
        "oracle": oracle,
        "work": m,
    });
    (m, oracle, value)
}
