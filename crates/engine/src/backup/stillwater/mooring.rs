//! Generated, single-owner recovery study. The private overlay is not a Store.
mod archive;
mod capstan;
mod jetty;
mod rows;
mod tests;
mod trial;

use super::{CACHE, Snapshot};
use crate::backup::{BackupOptions, Report, backup, encode_hex, ensure, verify};
use crate::{
    Condition, Cut, Delivery, Error, Mutation, Operation, PageLimits, Result, Selector, Store,
    StoreInfo, SubscriptionStatus, TransactionOutcome, TransactionRequest, TransactionStatus,
};
use serde_json::json;
use sha2::{Digest, Sha256};
use std::path::Path;

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/mooring-protocol.md"
));
const BAD: Error = Error::Corrupt("Mooring coverage mismatch");
const LANE: &str = "mooring";
const LIMIT: u64 = 8;

fn digest(data: &[u8]) -> String {
    encode_hex(&Sha256::digest(data))
}

fn provision(root: &Path, expected: StoreInfo) -> Result<Report> {
    let source = root.join("source");
    let package = root.join("protected");
    {
        let mut db = Store::open(&source, CACHE)?;
        ensure(db.info()? == expected, BAD)?;
        db.subscribe(LANE, expected.head)?;
    }
    let report = backup(&source, &package, BackupOptions::default())?;
    ensure(
        verify(&package, BackupOptions::default())? == report && report.store == expected,
        BAD,
    )?;
    Ok(report)
}

// Keep these replies for comparison only. Neither recovery nor the archive
// has access to them. Polling creates durable state even without an ACK.
enum Reply {
    Decision(Cut, TransactionRequest, TransactionOutcome),
    Offered(Delivery),
    Acknowledged(SubscriptionStatus),
}

fn put(key: &str, seq: u64) -> Mutation {
    Mutation {
        entity: key.into(),
        event_time: Some((seq % 11) as i64),
        operation: Operation::Put {
            payload: format!("mooring {seq} {key} {}", "abc ".repeat(64)),
        },
    }
}

fn issue(db: &mut Store, old: Cut, slot: u64, last: u64, replies: &[Reply]) -> Result<Reply> {
    if slot % 8 == 5 || slot == last {
        let delivery = db.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(delivery.token.is_some(), BAD)?;
        return Ok(Reply::Offered(delivery));
    }
    if slot % 8 == 6 {
        let Some(Reply::Offered(offer)) = replies.last() else {
            return Err(BAD);
        };
        let status = db
            .subscriber(LANE)?
            .ack(offer.token.as_deref().ok_or(BAD)?)?;
        ensure(status.acknowledged == offer.through, BAD)?;
        return Ok(Reply::Acknowledged(status));
    }
    let kind = match slot % 8 {
        2 | 0 => TransactionStatus::ReadOnly,
        3 => TransactionStatus::Conflict,
        _ => TransactionStatus::Committed,
    };
    let base = if kind == TransactionStatus::Conflict {
        old
    } else {
        db.pin(None)?
    };
    let request = TransactionRequest {
        request_id: format!("mooring/{slot}"),
        conditions: vec![Condition::Head {}],
        mutations: if kind == TransactionStatus::ReadOnly {
            vec![]
        } else {
            vec![
                put("current", slot),
                put(&format!("lane/{}", slot % 17), slot),
            ]
        },
    };
    let outcome = db.transact(base, &request)?;
    ensure(outcome.status == kind, BAD)?;
    Ok(Reply::Decision(base, request, outcome))
}

fn compare_replies(db: &mut Store, base: StoreInfo, replies: &[Reply]) -> Result<()> {
    compare_paged(db, base, replies, 256)
}

fn compare_paged(db: &mut Store, base: StoreInfo, replies: &[Reply], rows: usize) -> Result<()> {
    let before = db.info()?;
    let cut = db.pin(None)?;
    let limits = PageLimits {
        rows,
        ..Default::default()
    };
    let first = db.feed(cut, base.head, limits)?;
    let mut txs = first.items.into_iter();
    let mut next = first.next;
    let mut through = base.head;
    let mut acknowledged = base.head;
    for reply in replies {
        match reply {
            Reply::Decision(at, request, expected) => {
                ensure(
                    db.outcome(&request.request_id)?.as_ref() == Some(expected),
                    BAD,
                )?;
                ensure(&db.transact(*at, request)? == expected, BAD)?;
                if let Some(position) = expected.sequence {
                    if txs.len() == 0 {
                        ensure(next == Some(through), BAD)?;
                        let page = db.feed(cut, through, limits)?;
                        next = page.next;
                        txs = page.items.into_iter();
                    }
                    let tx = txs.next().ok_or(BAD)?;
                    through += 1;
                    ensure(
                        position == through
                            && tx.sequence == position
                            && tx.request_id == request.request_id,
                        BAD,
                    )?;
                    ensure(tx.events.len() == request.mutations.len(), BAD)?;
                    for (value, input) in tx.events.iter().zip(&request.mutations) {
                        ensure(
                            value.entity == input.entity
                                && value.event_time == input.event_time
                                && value.operation == input.operation,
                            BAD,
                        )?;
                    }
                }
            }
            Reply::Offered(delivery) => {
                ensure(
                    delivery.after == acknowledged && delivery.through == through,
                    BAD,
                )?;
                let page = db.feed(delivery.cut, delivery.after, Default::default())?;
                ensure(page.items == delivery.items, BAD)?;
            }
            Reply::Acknowledged(status) => {
                ensure(status.acknowledged == through, BAD)?;
                acknowledged = status.acknowledged;
            }
        }
    }
    ensure(
        txs.next().is_none() && through == cut.sequence && next.is_none(),
        BAD,
    )?;
    let sub = db.subscriber(LANE)?;
    ensure(sub.status()?.acknowledged == acknowledged, BAD)?;
    let Some(Reply::Offered(last)) = replies.last() else {
        return Err(BAD);
    };
    ensure(&sub.poll(Default::default())? == last, BAD)?;
    let newest = db.point(cut, "current", Selector::Latest)?.ok_or(BAD)?;
    ensure(
        newest.id.transaction == through && db.info()? == before,
        BAD,
    )
}
