//! Independent generation and full restored-feed checks for the paced overlay study.
#[path = "mooring/basin.rs"]
mod basin;
#[path = "mooring/catamaran.rs"]
mod catamaran;
#[path = "mooring/convoy.rs"]
mod convoy;
#[path = "mooring/crosswind.rs"]
mod crosswind;
#[path = "mooring/fairway.rs"]
mod fairway;
#[path = "mooring/lookout.rs"]
mod lookout;
#[path = "mooring/outrigger.rs"]
mod outrigger;
use super::{check_transaction, request, scratch};
use qoredb::{PageLimits, Store, StoreOptions, Transaction};
use serde_json::json;
use sha2::{Digest, Sha256};

const PLAN: &[u8] = include_bytes!("../../../../docs/research/mooring-protocol.md");

fn check_change(tx: &Transaction, slot: u64) -> u64 {
    assert_eq!(tx.request_id, format!("mooring/{slot}"));
    assert_eq!(tx.events.len(), 2);
    let mut sum = 0;
    for (i, key) in ["current".to_owned(), format!("lane/{}", slot % 17)]
        .iter()
        .enumerate()
    {
        let event = &tx.events[i];
        let body = format!("mooring {slot} {key} {}", "abc ".repeat(64));
        assert_eq!(event.entity, *key);
        assert_eq!(event.operation.payload(), Some(body.as_str()));
        assert_eq!(event.id.transaction, tx.sequence);
        assert_eq!(event.id.ordinal, i as u16);
        assert_eq!(event.event_time, Some((slot % 11) as i64));
        sum += body.len() as u64;
    }
    sum
}

fn protocol(plan: &[u8]) -> String {
    use std::fmt::Write;
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(plan) {
        write!(&mut hash, "{byte:02x}").unwrap();
    }
    hash
}

#[test]
#[ignore = "requires the completed release-only Mooring source-loss exercise"]
fn audit_recovery() {
    let hash = protocol(PLAN);
    let dir = scratch::directory();
    let metrics = scratch::load(&dir, "mooring.json");
    assert_eq!(metrics["protocol"], hash);
    assert_eq!(metrics["protected"], 512);
    assert_eq!(metrics["replayed"], 2);
    assert_eq!(metrics["clock"]["total_applied"], 510);
    assert!(!dir.join("source").exists());
    let (info, status) = audit(&dir, &dir.join("incoming"));
    assert_eq!(metrics["retained"], info.logical_payload_bytes);
    assert_eq!(json!(info.store_id), metrics["store_id"]);
    let marker = json!({
        "schema":"qoredb-labs/mooring-scale/v1","protocol_sha256":hash,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"latest":metrics["protected"],
        "applied":metrics["clock"]["total_applied"],"replayed":metrics["replayed"],
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "mooring-audit.json", &marker);
    println!("\nQOREDB_MOORING_SCALE {marker}");
}

fn audit(
    dir: &std::path::Path,
    restored: &std::path::Path,
) -> (qoredb::StoreInfo, qoredb::SubscriptionStatus) {
    audit_schedule(dir, restored, 512)
}

fn audit_schedule(
    dir: &std::path::Path,
    restored: &std::path::Path,
    count: u64,
) -> (qoredb::StoreInfo, qoredb::SubscriptionStatus) {
    let mut db = Store::open(restored, StoreOptions::default()).unwrap();
    let info = db.info().unwrap();
    assert_eq!(
        json!(info.store_id),
        scratch::load(dir, "genesis.json")["store_id"]
    );
    let cut = db.pin(None).unwrap();
    let mut seq = 0;
    let mut events = 0;
    let mut counted = 0;
    let mut audited = 0;
    let changed_count = (1..=count)
        .filter(|slot| matches!(slot % 8, 1 | 4 | 7))
        .count() as u64;
    let mut changed = (1u64..=count).filter(|slot| matches!(slot % 8, 1 | 4 | 7));
    let limits = PageLimits {
        rows: 8,
        bytes: 32 << 20,
        examined: 64,
    };
    while seq < info.head {
        let audit = db.audit_page(cut, seq, limits).unwrap();
        let page = db.feed(cut, seq, limits).unwrap();
        assert_eq!(audit.next, page.next);
        assert_eq!(audit.transactions, page.items.len());
        assert!(!page.items.is_empty());
        audited += audit.logical_payload_bytes;
        events += audit.events as u64;
        for tx in page.items {
            seq += 1;
            assert_eq!(tx.store_id, info.store_id);
            assert_eq!(tx.sequence, seq);
            if seq <= scratch::COUNT {
                check_transaction(&tx, seq);
                counted += tx
                    .events
                    .iter()
                    .map(|e| e.operation.payload().unwrap().len() as u64)
                    .sum::<u64>();
                if seq == scratch::COUNT {
                    assert_eq!(counted, scratch::BYTES);
                }
            } else {
                counted += check_change(&tx, changed.next().unwrap());
            }
        }
        assert_eq!(page.next.unwrap_or(info.head), seq);
    }
    assert_eq!(changed.next(), None);
    assert_eq!(counted, audited);
    assert_eq!(counted, info.logical_payload_bytes);
    assert_eq!(seq, scratch::COUNT + changed_count);
    assert_eq!(events, info.events);
    assert_eq!(events, scratch::COUNT * 4 + changed_count * 2);
    let status = db.subscriber("mooring").unwrap().status().unwrap();
    assert_eq!(status.acknowledged, seq - 1);
    assert_eq!(status.pending_through, Some(seq));
    for original in [1, 4097, scratch::COUNT] {
        assert_eq!(db.commit(&request(original)).unwrap().sequence, original);
    }
    assert_eq!(db.info().unwrap(), info);
    (info, status)
}

#[test]
#[ignore = "requires all five release Capstan arms"]
fn capstan_audit() {
    let dir = scratch::directory();
    let hash = protocol(include_bytes!(
        "../../../../docs/research/capstan-protocol.md"
    ));
    let base = scratch::load(&dir, "base.json");
    let mut verdicts = vec![];
    for (i, arm) in ["Ordinary", "Files", "Slots", "Slots", "Files"]
        .iter()
        .enumerate()
    {
        let run = scratch::load(&dir, &format!("capstan-{i}.json"));
        assert_eq!(run["protocol"], hash);
        assert_eq!(run["base"], base["sha256"]);
        assert_eq!(run["arm"], *arm);
        assert_eq!(run["index"], i);
        assert_eq!(run["logical"], scratch::BYTES + 105789);
        let clock = &run["clock"];
        assert_eq!(clock["offers"], 512);
        assert_eq!(
            clock["issued"].as_u64().unwrap() + clock["not_issued"].as_u64().unwrap(),
            512
        );
        assert_eq!(
            clock["replies"].as_u64().unwrap() + clock["late"].as_u64().unwrap(),
            512
        );
        if i != 0 {
            assert_eq!(clock["folds"], 510);
            assert_eq!(run["replayed"], 2);
            assert!(clock["peak_debt_bound"].as_u64().unwrap() <= 8);
            assert!(!dir.join(format!("arm-{i}/source")).exists());
        }
        let met = clock["replies"] == 512
            && clock["issued"] == 512
            && (i == 0 || clock["applied"] == 510)
            && clock["during_transfer"].as_u64().unwrap() > 8;
        assert_eq!(clock["window_met"], met);
        verdicts.push(met);
    }
    let (info, status) = audit(&dir, &dir.join("arm-3/incoming"));
    assert_eq!(info.logical_payload_bytes, scratch::BYTES + 105789);
    let marker = json!({
        "schema":"qoredb-labs/capstan-scale/v1","protocol_sha256":hash,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"protected_arms":4,"checked_arm":3,
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "capstan-audit.json", &marker);
    println!("\nCapstan windows: {verdicts:?}");
    println!("Both slots windows met: {}", verdicts[2] && verdicts[3]);
    println!("QOREDB_CAPSTAN_SCALE {marker}");
}

#[test]
#[ignore = "requires all six release Sluice arms"]
fn sluice_audit() {
    let dir = scratch::directory();
    let hash = protocol(include_bytes!(
        "../../../../docs/research/sluice-protocol.md"
    ));
    let base = scratch::load(&dir, "base.json");
    let mut windows = vec![];
    for (i, mode) in ["Alone", "Full", "Paced", "Paced", "Full", "Alone"]
        .iter()
        .enumerate()
    {
        let run = scratch::load(&dir, &format!("sluice-{i}.json"));
        assert_eq!(run["protocol"], hash);
        assert_eq!(run["base"], base["sha256"]);
        assert_eq!(run["mode"], *mode);
        assert_eq!(run["index"], i);
        assert_eq!(run["copy_bytes"], base["physical_bytes"]);
        assert_eq!(run["logical"], scratch::BYTES + 105789);
        assert_eq!(run["replayed"], 2);
        assert_eq!(run["head"], 25192);
        assert_eq!(run["events"], 100384);
        assert_eq!(run["acked"], 25191);
        assert_eq!(run["pending"], 25192);
        assert!(!dir.join(format!("sluice-{i}/source")).exists());
        let clock = &run["clock"];
        assert_eq!(clock["offers"], 512);
        assert_eq!(clock["folds"], 510);
        assert_eq!(clock["file_syncs"], 1024);
        assert_eq!(clock["dir_syncs"], 0);
        assert!(clock["peak_debt_bound"].as_u64().unwrap() <= 8);
        let issued = clock["issued"].as_u64().unwrap();
        let replied = clock["replies"].as_u64().unwrap();
        let applied = clock["applied"].as_u64().unwrap();
        assert_eq!(issued + clock["not_issued"].as_u64().unwrap(), 512);
        assert_eq!(replied + clock["late"].as_u64().unwrap(), 512);
        assert_eq!(replied + clock["in_flight"].as_u64().unwrap(), issued);
        assert_eq!(applied + clock["applied_late"].as_u64().unwrap(), 510);
        let writer = issued == 512 && replied == 512 && applied == 510;
        assert_eq!(run["foreground_met"], writer);
        let submitted = run["in_window_bytes"].as_u64().unwrap();
        let bins = run["checkpoints"].as_array().unwrap();
        assert_eq!(bins.len(), 8);
        let mut last = [0, 0, 0];
        for (b, bin) in bins.iter().enumerate() {
            let count = 64 * (b as u64 + 1);
            assert_eq!(bin[0], count);
            let current = [
                count - bin[1].as_u64().unwrap(),
                count - bin[2].as_u64().unwrap(),
                bin[3].as_u64().unwrap(),
            ];
            assert!(current[1] <= current[0] && current[0] <= count);
            assert!(current.iter().zip(last).all(|(n, old)| *n >= old));
            last = current;
        }
        assert_eq!(last, [issued, replied, submitted]);
        assert!(submitted <= base["physical_bytes"].as_u64().unwrap());
        if *mode == "Alone" {
            assert_eq!(submitted, 0);
            assert_eq!(clock["during_transfer"], 0);
        }
        let met = *mode != "Alone"
            && writer
            && submitted >= 3_u64 << 30
            && run["completion_ns"].as_u64().unwrap() <= 60_000_000_000;
        assert_eq!(run["combined_met"], met);
        windows.push(met);
    }
    let (info, status) = audit(&dir, &dir.join("sluice-2/incoming"));
    assert_eq!(info.logical_payload_bytes, scratch::BYTES + 105789);
    let marker = json!({
        "schema":"qoredb-labs/sluice-scale/v1","protocol_sha256":hash,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":info.logical_payload_bytes,
        "head":info.head,"events":info.events,"protected_arms":6,"checked_arm":2,
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "sluice-audit.json", &marker);
    println!("\nSluice combined windows: {windows:?}");
    println!("Both paced windows met: {}", windows[2] && windows[3]);
    println!("QOREDB_SLUICE_SCALE {marker}");
}

#[test]
#[ignore = "requires all six release Fairway arms"]
fn fairway_audit() {
    fairway::audit();
}

#[test]
#[ignore = "requires all six release Basin arms"]
fn basin_audit() {
    basin::audit();
}

#[test]
#[ignore = "requires all eight release Catamaran arms"]
fn catamaran_audit() {
    catamaran::audit();
}

#[test]
#[ignore = "requires all eight release Convoy arms"]
fn convoy_audit() {
    convoy::audit();
}

#[test]
#[ignore = "requires all eight release Crosswind arms"]
fn crosswind_audit() {
    crosswind::audit();
}

#[test]
#[ignore = "requires all eight release Lookout arms"]
fn lookout_audit() {
    lookout::audit();
}

#[test]
#[ignore = "requires all sixteen release Outrigger arms"]
fn outrigger_audit() {
    outrigger::audit();
}
