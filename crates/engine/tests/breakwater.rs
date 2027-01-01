//! Expensive, generated, opt-in test. Run only under the frozen protocol.
#[path = "breakwater/contention.rs"]
mod contention;
#[path = "breakwater/host.rs"]
pub mod host;
#[path = "breakwater/lookout.rs"]
mod lookout;
#[path = "breakwater/mooring.rs"]
mod mooring;
#[path = "breakwater/overlap.rs"]
mod overlap;
#[path = "breakwater/scratch.rs"]
mod scratch;

use qoredb::{
    CommitRequest, Delivery, Mutation, Operation, PageLimits, Selector, Store, StoreOptions,
    Transaction, TransactionStatus,
    backup::{BackupOptions, Report, restore},
};
use scratch::{BYTES, COUNT, check_space, directory, load, record};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::time::{Duration, Instant};

const FIELD: usize = 1_000_000;
const KEYS: u64 = 4096;
const PLAN: &[u8] = include_bytes!("../../../docs/research/breakwater-protocol.md");

fn content(sequence: u64, ordinal: u16) -> String {
    if ordinal != 0 {
        let line = format!(
            "report-{sequence:05} region-{ordinal} observation for stock and supply at location {}. ",
            sequence % KEYS
        );
        let mut value = line.repeat(FIELD.div_ceil(line.len()));
        value.truncate(FIELD);
        return value;
    }
    // A deterministic, poorly compressible printable field, no JSON escaping.
    let alphabet = b"0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-_";
    let mut state = sequence;
    let mut bytes = vec![0; FIELD];
    for chunk in bytes.as_chunks_mut::<8>().0 {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = (state ^ (state >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        for (out, b) in chunk.iter_mut().zip((x ^ (x >> 31)).to_le_bytes()) {
            *out = alphabet[(b & 63) as usize];
        }
    }
    String::from_utf8(bytes).unwrap()
}

fn request(seq: u64) -> CommitRequest {
    CommitRequest {
        request_id: format!("scale/{seq}"),
        mutations: (0..4)
            .map(|i| Mutation {
                entity: format!("site/{:04}/{i}", seq % KEYS),
                event_time: Some(seq as i64 - i64::from(i)),
                operation: Operation::Put {
                    payload: content(seq, i),
                },
            })
            .collect(),
    }
}

fn check_transaction(row: &Transaction, seq: u64) {
    assert_eq!(row.sequence, seq);
    let expected = request(seq);
    assert_eq!(row.request_id, expected.request_id);
    assert_eq!(row.events.len(), 4);
    for (i, (event, mutation)) in row.events.iter().zip(expected.mutations).enumerate() {
        assert_eq!(event.entity, mutation.entity);
        assert_eq!(event.id.transaction, seq);
        assert_eq!(event.id.ordinal as usize, i);
        assert_eq!(event.event_time, mutation.event_time);
        assert_eq!(
            event.predecessor,
            (seq > KEYS).then(|| qoredb::VersionId {
                transaction: seq - KEYS,
                ordinal: i as u16
            })
        );
        assert_eq!(event.prior_live, None);
        assert!(
            event.operation == mutation.operation,
            "different payload at {seq}/{i}"
        );
    }
}

#[test]
fn generator_and_repeated_keys_are_exact() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    let req = request(1);
    assert_eq!(req.validate_shape().unwrap(), 4 * FIELD);
    assert_ne!(content(KEYS + 1, 0), content(1, 0));
    assert_eq!(
        request(KEYS + 1).mutations[0].entity,
        req.mutations[0].entity
    );
    db.commit(&req).unwrap();
    let page = db
        .feed(db.pin(None).unwrap(), 0, Default::default())
        .unwrap();
    check_transaction(&page.items[0], 1);
    assert_eq!(BYTES, 4 * FIELD as u64 * COUNT);
}

#[test]
#[ignore = "release-only 100 GB generated history, explicit private scratch required"]
fn load_history() {
    let root = directory();
    let source = root.join("source");
    let after: u64 = std::env::var("QOREDB_BREAKWATER_AFTER")
        .unwrap()
        .parse()
        .unwrap();
    assert!(after < COUNT);
    let mut db = if after == 0 {
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
        let db = Store::create(&source, StoreOptions::default()).unwrap();
        record(&root, "genesis.json", &json!(db.info().unwrap()));
        db
    } else {
        let expected = load(&root, &format!("prefix-{after}.json"));
        let db = Store::open(&source, StoreOptions::default()).unwrap();
        let info = db.info().unwrap();
        assert_eq!(expected, json!(info));
        assert_eq!(
            expected["store_id"],
            load(&root, "genesis.json")["store_id"]
        );
        assert_eq!(info.head, after);
        assert_eq!(info.events, after * 4);
        assert_eq!(info.logical_payload_bytes, after * 4 * FIELD as u64);
        let last = db
            .feed(db.pin(None).unwrap(), after - 1, Default::default())
            .unwrap();
        check_transaction(&last.items[0], after);
        db
    };
    let start = Instant::now();
    let end = if after < COUNT / 2 { COUNT / 2 } else { COUNT };
    for seq in after + 1..=end {
        if seq % 128 == 1 {
            check_space(&root);
        }
        let receipt = db.commit(&request(seq)).unwrap();
        assert_eq!((receipt.sequence, receipt.events), (seq, 4));
        if start.elapsed() >= Duration::from_secs(445) {
            break;
        }
    }
    let info = db.info().unwrap();
    assert_eq!(info.logical_payload_bytes, info.head * 4 * FIELD as u64);
    assert_eq!(info.events, info.head * 4);
    drop(db);
    record(&root, &format!("prefix-{}.json", info.head), &json!(info));
    let size = check_space(&root);
    println!(
        "\nBreakwater load: after={after} head={} events={} retained={} frames={} scratch={size} complete={}",
        info.head,
        info.events,
        info.logical_payload_bytes,
        info.stored_frame_bytes,
        info.head == COUNT
    );
}

fn protocol_hash() -> String {
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for byte in Sha256::digest(PLAN) {
        write!(&mut out, "{byte:02x}").unwrap();
    }
    out
}

#[test]
#[ignore = "requires both complete 100 GB images"]
fn restore_image() {
    let root = directory();
    let ledger = load(&root, "copied.json");
    assert_eq!(ledger["protocol"], protocol_hash());
    let expected: Report = serde_json::from_value(ledger["image"].clone()).unwrap();
    let pending: Delivery = serde_json::from_value(ledger["pending"].clone()).unwrap();
    {
        let live = Store::open(root.join("source"), Default::default()).unwrap();
        let info = live.info().unwrap();
        assert_eq!(json!(info), ledger["live"]);
        assert_eq!(info.head, COUNT + 3);
        assert_eq!(
            live.subscriber("archive")
                .unwrap()
                .status()
                .unwrap()
                .acknowledged,
            COUNT + 1
        );
        assert!(live.outcome("after-cut").unwrap().is_some());
    }
    let dest = root.join("restored");
    let report = restore(&root.join("short"), &dest, BackupOptions::default()).unwrap();
    assert_eq!(report, expected);
    let mut db = Store::open(&dest, StoreOptions::default()).unwrap();
    let cut = db.pin(None).unwrap();
    assert_eq!(cut.sequence, COUNT + 2);
    assert_eq!(db.info().unwrap(), expected.store);
    assert!(db.outcome("after-cut").unwrap().is_none());
    assert_eq!(
        db.outcome("read-only").unwrap().unwrap().status,
        TransactionStatus::ReadOnly
    );
    let sub = db.subscriber("archive").unwrap();
    assert_eq!(sub.status().unwrap().acknowledged, COUNT);
    assert_eq!(sub.poll(Default::default()).unwrap(), pending);
    for seq in [1, KEYS + 1, COUNT] {
        assert_eq!(db.commit(&request(seq)).unwrap().sequence, seq);
        let pin = db.pin(Some(seq)).unwrap();
        let event = db
            .point(pin, &format!("site/{:04}/0", seq % KEYS), Selector::Latest)
            .unwrap()
            .unwrap();
        assert_eq!(event.id.transaction, seq);
        assert!(event.operation.payload().unwrap() == content(seq, 0));
    }
    assert_eq!(db.info().unwrap(), expected.store);
    drop(db);
    let size = check_space(&root);
    record(
        &root,
        "restored.json",
        &json!({"report":report,"scratch":size}),
    );
    println!(
        "\nBreakwater restore: head={} events={} physical={} scratch={size}",
        cut.sequence, report.store.events, report.physical_bytes
    );
}

#[test]
#[ignore = "full restored-history audit and generated content check"]
fn reconcile_history() {
    let root = directory();
    let ledger = load(&root, "copied.json");
    let restored = load(&root, "restored.json");
    assert_eq!(restored["report"], ledger["image"]);
    assert_eq!(ledger["protocol"], protocol_hash());
    let db = Store::open(root.join("restored"), StoreOptions::default()).unwrap();
    let cut = db.pin(None).unwrap();
    let info = db.info().unwrap();
    assert_eq!(json!(info), ledger["image"]["store"]);
    assert_eq!(info.head, COUNT + 2);
    assert_eq!(info.events, COUNT * 4 + 2);
    let mut audited = 0;
    let mut audit_bytes = 0;
    let limits = PageLimits {
        rows: 8,
        bytes: 32 << 20,
        examined: 64,
    };
    let mut after = 0;
    let mut counted = 0;
    while after < cut.sequence {
        let audit = db.audit_page(cut, after, limits).unwrap();
        let page = db.feed(cut, after, limits).unwrap();
        assert_eq!(page.next, audit.next);
        assert_eq!(page.items.len(), audit.transactions);
        assert!(!page.items.is_empty());
        audited += audit.events as u64;
        audit_bytes += audit.logical_payload_bytes;
        for row in page.items {
            after += 1;
            assert_eq!(row.store_id, cut.store_id);
            assert_eq!(row.sequence, after);
            if after <= COUNT {
                check_transaction(&row, after);
            } else {
                let id = if after == COUNT + 1 {
                    "between"
                } else {
                    "before-cut"
                };
                assert_eq!(row.request_id, id);
                assert_eq!(row.events.len(), 1);
                assert_eq!(row.events[0].entity, "guard");
                assert_eq!(row.events[0].operation.payload(), Some(id));
                assert_eq!(row.events[0].event_time, Some(7));
            }
            counted += row
                .events
                .iter()
                .map(|e| e.operation.payload().unwrap().len() as u64)
                .sum::<u64>();
            if after == COUNT {
                assert_eq!(counted, BYTES);
            }
        }
        assert_eq!(page.next.unwrap_or(cut.sequence), after);
    }
    assert_eq!(audited, info.events);
    assert_eq!(audit_bytes, info.logical_payload_bytes);
    assert_eq!(counted, BYTES + 17);
    assert_eq!(counted, audit_bytes);
    let d = &ledger["detail"];
    assert_eq!(d["whole_frame_pin"], cut.sequence);
    assert_eq!(d["short_frame_pin"], 8);
    assert_eq!(d["catalog_pin_frames"], 2);
    assert_eq!(d["short_frame_pins"], 3126);
    let marker = json!({
        "schema":"qoredb-labs/breakwater-scale/v1","protocol_sha256":protocol_hash(),
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "initial_retained":BYTES,"verified_retained":counted,"events":audited,"head":after,
        "whole_pin":d["whole_frame_pin"],"largest_chunk":d["short_frame_pin"],
        "frame_snapshots":d["short_frame_pins"],"tail":d["catalog_pin_frames"],
        "source_after":d["source_after"]
    });
    record(&root, "result.json", &marker);
    println!("\nQOREDB_BREAKWATER_SCALE {marker}");
}
