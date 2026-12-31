//! Independent generation and full restored-feed checks for the paced overlay study.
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

#[test]
#[ignore = "requires the completed release-only Mooring source-loss exercise"]
fn audit_recovery() {
    use std::fmt::Write;
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(PLAN) {
        write!(&mut hash, "{byte:02x}").unwrap();
    }
    let dir = scratch::directory();
    let metrics = scratch::load(&dir, "mooring.json");
    assert_eq!(metrics["protocol"], hash);
    assert_eq!(metrics["protected"], 512);
    assert_eq!(metrics["replayed"], 2);
    assert_eq!(metrics["clock"]["total_applied"], 510);
    assert!(!dir.join("source").exists());
    let mut db = Store::open(dir.join("incoming"), StoreOptions::default()).unwrap();
    let info = db.info().unwrap();
    assert_eq!(json!(info.store_id), metrics["store_id"]);
    assert_eq!(
        json!(info.store_id),
        scratch::load(&dir, "genesis.json")["store_id"]
    );
    let cut = db.pin(None).unwrap();
    let mut seq = 0;
    let mut events = 0;
    let mut counted = 0;
    let mut audited = 0;
    let mut changed = (1u64..=512).filter(|slot| matches!(slot % 8, 1 | 4 | 7));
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
    assert_eq!(metrics["retained"], counted);
    assert_eq!(seq, scratch::COUNT + 192);
    assert_eq!(events, info.events);
    assert_eq!(events, 100384);
    let status = db.subscriber("mooring").unwrap().status().unwrap();
    assert_eq!(status.acknowledged, seq - 1);
    assert_eq!(status.pending_through, Some(seq));
    for original in [1, 4097, scratch::COUNT] {
        assert_eq!(db.commit(&request(original)).unwrap().sequence, original);
    }
    assert_eq!(db.info().unwrap(), info);
    let marker = json!({
        "schema":"qoredb-labs/mooring-scale/v1","protocol_sha256":hash,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "base_logical":scratch::BYTES,"verified_logical":audited,
        "head":seq,"events":events,"latest":metrics["protected"],
        "applied":metrics["clock"]["total_applied"],"replayed":metrics["replayed"],
        "acknowledged":status.acknowledged,"pending":status.pending_through
    });
    scratch::record(&dir, "mooring-audit.json", &marker);
    println!("\nQOREDB_MOORING_SCALE {marker}");
}
