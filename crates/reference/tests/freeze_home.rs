//! Real closed-file comparison across a change in the surviving pair.
#[path = "crossbar/bank.rs"]
mod bank;
#[path = "freeze_home/files.rs"]
mod files;
#[path = "anchors/fixture.rs"]
mod fixture;
#[path = "crossbar/history.rs"]
mod history;
#[path = "freeze_home/oracle.rs"]
mod oracle;
#[path = "freeze_home/placement.rs"]
mod placement;

use files::{Binding, Work};
use oracle::Oracle;
use placement::{Home, Placement, Timeline, View};
use qoredb::{BranchVersion, TransactionStatus};
use qoredb_goals::{
    canonical::sha256_hex,
    synthesis::freeze::{Route, minimum},
};
use serde::Serialize;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs};

const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/freeze-protocol.md");
const REPAIR: &[u8] = include_bytes!("../../../docs/research/freeze-repair-protocol.md");
// A typed directory key, separate from the logical (slot, pin) request.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd, Serialize, serde::Deserialize)]
struct Address(u16, u64);
type Entry = bank::Pointer;
type Values = BTreeMap<String, String>;
type Rows = BTreeMap<(u16, u64), Values>;

#[derive(Default, Serialize, PartialEq, Eq, Debug)]
struct Checks {
    points: usize,
    missing: usize,
    tombstones: usize,
    inherited: usize,
    outcomes: usize,
    retries: usize,
    changed_intent: usize,
    missing_ids: usize,
    conflicts: usize,
    read_only: usize,
    ranges: usize,
    empty: usize,
}

fn check(oracle: &Oracle, m: &mut View<'_>) -> Checks {
    let mut checks = Checks::default();
    let before = m.work.contacts;
    for (side, at, key, expected) in &oracle.points {
        let slot = fixture::slot(*side, false, key);
        let values = m.get((slot, *at)).unwrap();
        let actual = values
            .get(key)
            .map(|raw| serde_json::from_str::<BranchVersion>(raw).unwrap());
        assert_eq!(&actual, expected, "key {key}, pin {at}");
        if let Some(v) = actual {
            checks.tombstones += usize::from(v.version.operation.is_deleted());
            checks.inherited += usize::from(*side && v.origin == "main");
        } else {
            checks.missing += 1;
        }
        checks.points += 1;
    }
    for (side, id, expected) in &oracle.outcomes {
        let slot = fixture::slot(*side, true, id);
        let values = m.get((slot, 52)).unwrap();
        let actual = values
            .get(id)
            .map(|raw| serde_json::from_str::<fixture::Decision>(raw).unwrap());
        assert_eq!(&actual, expected, "id {id}");
        if let Some(d) = actual {
            let changed = oracle
                .changed
                .iter()
                .find(|(s, key, _)| s == side && key == id)
                .unwrap();
            assert_ne!(d.intent, changed.2);
            checks.retries += 1;
            checks.changed_intent += 1;
            checks.conflicts += usize::from(d.outcome.status == TransactionStatus::Conflict);
            checks.read_only += usize::from(d.outcome.status == TransactionStatus::ReadOnly);
        } else {
            checks.missing_ids += 1;
        }
        checks.outcomes += 1;
    }
    assert_eq!(m.work.contacts - before, checks.points + checks.outcomes);
    let id = "rq/0036";
    assert!(
        !m.get((fixture::slot(false, true, id), 51))
            .unwrap()
            .contains_key(id)
    );
    for (side, at, expected) in &oracle.ranges {
        let mut live = BTreeMap::new();
        let first = if *side { 128 } else { 0 };
        for slot in first..first + 64 {
            for (key, raw) in m.get((slot, *at)).unwrap() {
                let v: BranchVersion = serde_json::from_str(&raw).unwrap();
                assert_eq!(slot, fixture::slot(*side, false, &key));
                assert_eq!(key, v.version.entity);
                if !v.version.operation.is_deleted() {
                    assert!(live.insert(key, v).is_none());
                }
            }
        }
        assert_eq!(
            live.values().collect::<Vec<_>>(),
            expected.iter().collect::<Vec<_>>()
        );
        for (start, end) in [("r2/0010", "r2/0022"), ("r0", "r9"), ("z", "zz")] {
            let present = live
                .range(start.to_owned()..end.to_owned())
                .next()
                .is_some();
            assert_eq!(
                present,
                expected
                    .iter()
                    .any(|v| (start..end).contains(&v.version.entity.as_str()))
            );
            checks.empty += usize::from(!present);
            checks.ranges += 1;
        }
    }
    assert_eq!(
        m.work.contacts - before,
        checks.points + checks.outcomes + 1 + 64 * oracle.ranges.len()
    );
    assert_eq!(
        (
            checks.points,
            checks.retries,
            checks.conflicts,
            checks.read_only
        ),
        (6858, 52, 6, 2)
    );
    assert!(checks.inherited > 0 && checks.tombstones > 0 && checks.empty > 0);
    checks
}

fn exercise(
    h: &history::History,
    oracle: &Oracle,
    t: &Timeline,
    width: usize,
    spare: usize,
) -> Value {
    let temp = tempfile::tempdir().unwrap();
    let path = |name: &str| temp.path().join(name);
    let a = path("a");
    let parked = path("unavailable");
    let b = path("b");
    let b_full = path("b-full");
    let c = path("c");
    let metadata = path("selected");
    let restored = path("a-extension");
    let mirror = path("c-base");
    let a_manifest = path("returned-a");
    let c_manifest = path("returned-c");
    let a_next = Home {
        base: &a,
        changes: &restored,
        selection: &a_manifest,
    };
    let c_next = Home {
        base: &mirror,
        changes: &c,
        selection: &c_manifest,
    };
    let prefix = Binding::build(&a, t.prefix.clone());
    let original = prefix.open(&a).unwrap().identity().unwrap();
    prefix.transfer(&a, &b).unwrap();
    fs::rename(&a, &parked).unwrap();
    assert!(prefix.open(&a).is_err());
    // B builds the complete control. C receives selected suffix records
    // and only the required boundary winners, not access to A.
    prefix.verify(&b).unwrap();
    let full = Binding::build(&b_full, t.complete());
    let source = full.open(&b_full).unwrap();
    let route = if spare == 0 {
        Route::earliest(&t.first, width).unwrap()
    } else {
        minimum(&t.first, width, t.first.len() / width + 3 * spare).unwrap()
    };
    let (rows, copy) = placement::assemble(&source, &route).unwrap();
    assert_eq!(
        copy.suffix_changes,
        t.suffix.values().map(Values::len).sum::<usize>()
    );
    let suffix = Binding::build(&c, rows);
    let proposed = Placement {
        domain: h.main.store_id.to_string(),
        side: h.side.branch_id.to_string(),
        epoch: 1,
        width,
        clocks: route.bytes(),
        prefix: prefix.clone(),
        suffix: suffix.clone(),
    };
    let mut audit = Work::default();
    let closed = prefix.open(&b).unwrap();
    let fence = proposed
        .admit(h, (&prefix, &closed, original), &source, &c, &mut audit)
        .unwrap();
    let metadata_bytes = proposed.save(&metadata);
    let variable = proposed.clocks.len();
    let overrides = route.exceptions();
    drop((route, source, proposed, closed));
    fs::rename(&parked, &a).unwrap();
    fs::remove_file(&b).unwrap();
    fs::remove_file(&b_full).unwrap();
    prefix.verify(&a).unwrap();

    let selected = Placement::load(&metadata);
    let mut stale = selected.clone();
    stale.clocks[0] ^= 1;
    assert!(stale.mount(&fence, &a, &c).is_err());
    assert!(selected.mount(&fence, &a, &restored).is_err());
    assert!(selected.mount(&fence, &b, &c).is_err());
    let mut m = selected.mount(&fence, &a, &c).unwrap();
    let answers = check(oracle, &mut m);
    assert!(m.to_c > 0 && m.to_c < m.work.contacts);
    // No handback credit while a target is still incomplete.
    fs::write(&restored, b"short").unwrap();
    assert!(selected.handback(&fence, [&a_next, &c_next]).is_err());
    let mut probe = selected.mount(&fence, &a, &c).unwrap();
    let id = fixture::slot(false, true, "rq/0036");
    assert!(probe.get((id, 52)).unwrap().contains_key("rq/0036"));
    fs::remove_file(&restored).unwrap();
    suffix.transfer(&c, &restored).unwrap();
    assert!(selected.handback(&fence, [&a_next, &c_next]).is_err());
    let fake = Home { base: &a, ..c_next };
    assert!(selected.handback(&fence, [&a_next, &fake]).is_err());
    prefix.transfer(&a, &mirror).unwrap();
    let fake = Home {
        changes: &c,
        ..a_next
    };
    assert!(selected.handback(&fence, [&fake, &c_next]).is_err());
    let mut proposed = selected.clone();
    proposed.epoch += 1;
    let moved = proposed.save(&a_manifest) + proposed.save(&c_manifest);
    let renewed = selected.handback(&fence, [&a_next, &c_next]).unwrap();
    assert!(m.get((0, 0)).is_err());
    assert!(selected.mount(&renewed, &a, &restored).is_err());
    let next = Placement::load(&a_manifest);
    assert!(next.mount(&renewed, &a, &c).is_err());
    let mut local = next.mount(&renewed, &a, &restored).unwrap();
    assert_eq!(check(oracle, &mut local), answers);
    assert_eq!(local.work, m.work);
    let other = Placement::load(&c_manifest);
    let mut backup = other.mount(&renewed, &mirror, &c).unwrap();
    assert_eq!(check(oracle, &mut backup), answers);
    assert_eq!(backup.work, m.work);
    renewed.withdraw();
    assert!(local.get((0, 0)).is_err());
    assert!(backup.get((0, 0)).is_err());
    assert!(next.mount(&renewed, &a, &restored).is_err());
    json!({
        "width":width,"overrides":overrides,"variable_bytes":variable,
        "metadata_bytes":metadata_bytes,"handback_metadata_bytes":moved,
        "a_bytes":prefix.size,"b_prefix_bytes":prefix.size,"b_full_rebuild_bytes":full.size,
        "c_bytes":suffix.size,"handback_bytes":prefix.size+suffix.size,
        "handback_verification_bytes":4*(prefix.size+suffix.size),"failed_transfer_probe":probe.work,
        "initial_write_and_return_readback_bytes":5*prefix.size+full.size+suffix.size,
        "boundary":copy,"admission_reads":audit,"per_pass":answers,
        "split_reads":m.work,"to_c":m.to_c,"each_restored_copy":local.work,"restored_copies":2
    })
}

#[test]
fn every_recorded_cut_after_the_common_site_is_lost() {
    let h = history::build();
    let t = Timeline::build(&h);
    let oracle = oracle::collect(&h);
    let layouts =
        [(1, 0), (16, 0), (16, 8), (64, 0)].map(|(width, n)| exercise(&h, &oracle, &t, width, n));
    println!(
        "\nQOREDB_FREEZE_FILES {}",
        json!({
            "schema":"qoredb-reference/freeze-files/v1","protocol_sha256":sha256_hex(PROTOCOL),
            "repair_protocol_sha256":sha256_hex(REPAIR),
            "synthetic":true,"hardware_timing":false,"qualification_evidence":false,
            "promotion":false,"deployment_authorized":false,"layouts":layouts,
            "bank_format":bank::floors(Address(0,1)),"logical_bytes":fixture::plaintext_logical_bytes(&h),
            "inherited_materialized":t.inherited_materialized,"touched_slots":t.first.iter().filter(|&&f|f!=0).count()
        })
    );
}

#[test]
fn a_well_formed_suffix_can_still_omit_a_required_winner() {
    let h = history::build();
    let timeline = Timeline::build(&h);
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let prefix = Binding::build(&path("a"), timeline.prefix.clone());
    let old = prefix.open(&path("a")).unwrap();
    let b = Binding::build(&path("b"), timeline.complete());
    let source = b.open(&path("b")).unwrap();
    let route = Route::earliest(&timeline.first, 64).unwrap();
    let (mut rows, copy) = placement::assemble(&source, &route).unwrap();
    assert!(copy.values > 0);
    let (&(id, at), seed) = rows
        .iter_mut()
        .find(|((slot, t), _)| *t == placement::boundary(*slot))
        .unwrap();
    let (key, value) = seed.pop_first().unwrap();
    let bad = Binding::build(&path("damaged"), rows);
    let file = bad.open(&path("damaged")).unwrap();
    let target = (id, at + u64::from(route.switch(id).unwrap()));
    let mut w = Work::default();
    assert_eq!(source.read(target, &mut w).unwrap().get(&key), Some(&value));
    assert!(!file.read(target, &mut w).unwrap().contains_key(&key));
    assert_eq!(
        placement::audit(&old, &source, &file, &route, &mut w).unwrap_err(),
        "uncovered version"
    );
    let stale = Route::decode(256, 64, &[0; 4]).unwrap();
    assert!(placement::assemble(&source, &stale).is_err());
    assert!(placement::audit(&old, &source, &file, &stale, &mut w).is_err());
    assert!(prefix.open(&path("never-installed")).is_err());
}
