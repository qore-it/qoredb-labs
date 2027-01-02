//! Full base and changed feed plus original outcomes on the checked restore.
use super::super::{check_transaction, request, scratch};
use super::{model, number};
use qoredb::{PageLimits, Store, StoreInfo, StoreOptions, SubscriptionStatus, TransactionStatus};
use serde_json::json;
use std::{fs, path::Path};

pub(super) fn audit(
    root: &Path,
    arm: &super::evidence::ArmData,
) -> (StoreInfo, SubscriptionStatus) {
    assert_eq!(arm.index, super::CHECKED);
    audit_in(root, &root.join("convoy-2/recovered"), &arm.row)
}

pub(in super::super) fn audit_in(
    root: &Path,
    recovered: &Path,
    row: &serde_json::Value,
) -> (StoreInfo, SubscriptionStatus) {
    let mut db = Store::open(recovered, StoreOptions::default()).unwrap();
    let info = db.info().unwrap();
    assert_eq!(
        json!(info.store_id),
        scratch::load(root, "genesis.json")["store_id"]
    );
    assert_eq!(number(row, "head"), info.head);
    assert_eq!(number(row, "events"), info.events);
    assert_eq!(number(row, "logical"), info.logical_payload_bytes);
    assert_eq!(info.head, 27_112);
    assert_eq!(info.events, 104_224);

    let expected = model::expected_changes();
    let mut expected_iter = expected.iter();
    let cut = db.pin(None).unwrap();
    assert_eq!(cut.sequence, info.head);
    let limits = PageLimits {
        rows: 8,
        bytes: 32 << 20,
        examined: 64,
    };
    let mut seq = 0u64;
    let mut events = 0u64;
    let mut counted = 0u64;
    let mut audited = 0u64;
    let mut changed = 0u64;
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
                let want = expected_iter.next().expect("extra changed transaction");
                assert_eq!(tx.request_id, want.request_id);
                assert_eq!(tx.events.len(), 2);
                for (i, (event, wanted)) in tx.events.iter().zip(&want.events).enumerate() {
                    assert_eq!(event.entity, wanted.entity);
                    assert_eq!(event.operation.payload(), Some(wanted.payload.as_str()));
                    assert_eq!(event.id.transaction, tx.sequence);
                    assert_eq!(event.id.ordinal, i as u16);
                    assert_eq!(event.event_time, Some(wanted.event_time));
                }
                counted += wanted_payload(&want.events);
                changed += 1;
            }
        }
        assert_eq!(page.next.unwrap_or(info.head), seq);
    }
    assert!(expected_iter.next().is_none());
    assert_eq!(changed, 2112);
    assert_eq!(seq, info.head);
    assert_eq!(counted, audited);
    assert_eq!(counted, info.logical_payload_bytes);
    assert_eq!(events, info.events);
    assert_eq!(events, 104_224);

    verify_outcomes(&db, info.store_id, info.head);
    let subscriber = db.subscriber("mooring").unwrap();
    let status = subscriber.status().unwrap();
    assert_eq!(status.name, "mooring");
    assert_eq!(status.started_after, scratch::COUNT);
    assert_eq!(status.head, info.head);
    assert_eq!(status.acknowledged, 27_111);
    assert_eq!(status.pending_through, Some(27_112));
    assert_eq!(status.lag, 1);
    assert_eq!(number(row, "acked"), status.acknowledged);
    assert_eq!(number(row, "pending"), status.pending_through.unwrap());
    let delivery = subscriber.poll(Default::default()).unwrap();
    assert_eq!(delivery.after, 27_111);
    assert_eq!(delivery.through, 27_112);
    assert_eq!(delivery.items.len(), 1);
    assert_eq!(delivery.items[0].sequence, 27_112);
    assert_eq!(delivery.items[0].request_id, "mooring/4095");
    assert!(delivery.token.is_some());
    for original in [1, 4097, scratch::COUNT] {
        assert_eq!(db.commit(&request(original)).unwrap().sequence, original);
    }
    assert_eq!(db.info().unwrap(), info);
    assert!(fs::metadata(recovered.join("store.qdb")).is_ok());
    (info, status)
}

fn wanted_payload(events: &[model::ExpectedEvent]) -> u64 {
    events.iter().map(|event| event.payload.len() as u64).sum()
}

fn verify_outcomes(db: &Store, store_id: qoredb::StoreId, final_head: u64) {
    let mut head = scratch::COUNT;
    for block in 0..model::BLOCKS {
        let base = head;
        let mask = model::expected_mask(block);
        let mut accepted = 0u64;
        for member in 0..4 {
            let slot = 8 * block + member + 1;
            let id = format!("convoy/{slot}");
            let out = db
                .outcome(&id)
                .unwrap()
                .unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(out.store_id, store_id);
            assert_eq!(out.request_id, id);
            assert_eq!(out.base, Some(base));
            assert_eq!(out.checked_through, base + accepted);
            if mask & (1 << member) != 0 {
                assert_eq!(out.status, TransactionStatus::Committed);
                assert_eq!(out.sequence, Some(base + accepted + 1));
                assert_eq!(out.events, 2);
                assert_eq!(out.conflict, None);
                accepted += 1;
            } else {
                assert_eq!(out.status, TransactionStatus::Conflict);
                assert_eq!(out.sequence, None);
                assert_eq!(out.events, 0);
                assert_eq!(out.conflict, model::conflict(block, member));
            }
        }
        head = base + accepted;
        let slot = 8 * block + 7;
        let id = format!("mooring/{slot}");
        let out = db
            .outcome(&id)
            .unwrap()
            .unwrap_or_else(|| panic!("missing {id}"));
        assert_eq!(out.store_id, store_id);
        assert_eq!(out.request_id, id);
        assert_eq!(out.base, Some(head));
        assert_eq!(out.checked_through, head);
        assert_eq!(out.status, TransactionStatus::Committed);
        assert_eq!(out.sequence, Some(head + 1));
        assert_eq!(out.events, 2);
        assert_eq!(out.conflict, None);
        head += 1;
        let slot = 8 * block + 8;
        let id = format!("mooring/{slot}");
        if block + 1 == model::BLOCKS {
            assert_eq!(slot, 4096);
            assert_eq!(db.outcome(&id).unwrap(), None);
        } else {
            let out = db
                .outcome(&id)
                .unwrap()
                .unwrap_or_else(|| panic!("missing {id}"));
            assert_eq!(out.store_id, store_id);
            assert_eq!(out.request_id, id);
            assert_eq!(out.base, Some(head));
            assert_eq!(out.checked_through, head);
            assert_eq!(out.status, TransactionStatus::ReadOnly);
            assert_eq!(out.sequence, None);
            assert_eq!(out.events, 0);
            assert_eq!(out.conflict, None);
        }
    }
    assert_eq!(head, final_head);
}
