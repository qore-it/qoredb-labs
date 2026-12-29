//! Offline release audit of one standalone local store's main history.

use std::io::{Read, Write};

use qoredb::{Cut, Operation, PageLimits, Transaction, VersionId};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::args::Args;
use crate::commands;
use crate::output;
use crate::{Failure, Result, fail};

const SCHEMA: &str = "qoredb/release-audit/v1";
const SCOPE: &str = "main";
const FEED_DOMAIN: &[u8] = b"qoredb/release-audit/feed/v1\0";

#[derive(Serialize)]
struct Report {
    schema: &'static str,
    version: &'static str,
    binary_sha256: String,
    scope: &'static str,
    store_id: [u8; 16],
    head: u64,
    events: u64,
    logical_payload_bytes: u64,
    stored_frame_bytes: u64,
    audit_pages: u64,
    feed_pages: u64,
    decoded_bytes: u64,
    feed_sha256: String,
}

pub fn run(args: &Args, out: &mut dyn Write, _err: &mut dyn Write) -> Result<()> {
    args.reject_unknown(&["cache-bytes"])?;
    args.reject_extra_positionals(1)?;
    let root = args.arg(0, "ROOT")?;
    let binary_sha256 = executable_digest()?;
    let store = commands::open(root, args)?;
    let info = store.info().map_err(fail)?;
    let cut = Cut {
        store_id: info.store_id,
        sequence: info.head,
    };
    let limits = PageLimits::default();

    let mut audit_pages = 0u64;
    let mut audited_transactions = 0u64;
    let mut audited_events = 0u64;
    let mut audited_logical = 0u64;
    let mut audit_decoded = 0u64;
    let mut after = 0u64;
    loop {
        let before = after;
        let page = store.audit_page(cut, before, limits).map_err(fail)?;
        add_u64(&mut audit_pages, 1, "audit page count")?;
        if page.cut != cut || page.after != before {
            return Err(Failure::new(
                "audit page cut or cursor disagrees with the pinned cut",
            ));
        }
        let next = match page.next {
            Some(next) => {
                if next <= before || next >= cut.sequence {
                    return Err(Failure::new(
                        "audit page cursor did not advance before the pinned head",
                    ));
                }
                next
            }
            None => cut.sequence,
        };
        if page.transactions as u64 != next - before {
            return Err(Failure::new(format!(
                "audit page transactions disagree with contiguous cursor progress: after {before}, next {next}, transactions {}",
                page.transactions
            )));
        }
        add_u64(
            &mut audited_transactions,
            page.transactions as u64,
            "audited transactions",
        )?;
        add_u64(&mut audited_events, page.events as u64, "audited events")?;
        add_u64(
            &mut audited_logical,
            page.logical_payload_bytes,
            "audited logical payload bytes",
        )?;
        add_u64(
            &mut audit_decoded,
            page.decoded_bytes as u64,
            "audited decoded bytes",
        )?;
        after = next;
        if page.next.is_none() {
            break;
        }
    }

    let mut feed = FeedDigest::new();
    let mut feed_pages = 0u64;
    let mut feed_transactions = 0u64;
    let mut feed_events = 0u64;
    let mut feed_logical = 0u64;
    let mut feed_decoded = 0u64;
    let mut cursor = 0u64;
    let mut record = Vec::new();
    loop {
        let before = cursor;
        let page = store.feed(cut, before, limits).map_err(fail)?;
        add_u64(&mut feed_pages, 1, "feed page count")?;
        if page.cut != cut {
            return Err(Failure::new("feed page cut disagrees with the pinned cut"));
        }
        for transaction in &page.items {
            let expected = cursor
                .checked_add(1)
                .ok_or_else(|| Failure::new("feed sequence overflow"))?;
            if transaction.sequence != expected || transaction.store_id != cut.store_id {
                return Err(Failure::new(format!(
                    "feed is not contiguous at sequence {}; expected {expected}",
                    transaction.sequence
                )));
            }
            add_u64(&mut feed_transactions, 1, "feed transactions")?;
            add_u64(
                &mut feed_events,
                transaction.events.len() as u64,
                "feed events",
            )?;
            for event in &transaction.events {
                add_u64(
                    &mut feed_logical,
                    event.operation.payload().map_or(0, str::len) as u64,
                    "feed logical payload bytes",
                )?;
            }
            encode_record(&mut record, transaction);
            feed.update(&record)?;
            cursor = expected;
        }
        add_u64(
            &mut feed_decoded,
            page.decoded_bytes as u64,
            "feed decoded bytes",
        )?;
        match page.next {
            Some(next) => {
                if page.items.is_empty() {
                    return Err(Failure::new("feed page made no progress"));
                }
                if next != cursor || next <= before || next >= cut.sequence {
                    return Err(Failure::new(format!(
                        "feed cursor is not contiguous before the pinned head: after {before}, next {next}"
                    )));
                }
            }
            None => {
                if cursor != cut.sequence {
                    return Err(Failure::new(format!(
                        "feed ended at {cursor} before the pinned head {}",
                        cut.sequence
                    )));
                }
                break;
            }
        }
    }

    if audited_transactions != info.head || feed_transactions != info.head {
        return Err(Failure::new(
            "audit and feed totals disagree with StoreInfo.head",
        ));
    }
    if audited_events != info.events || feed_events != info.events {
        return Err(Failure::new(
            "audit and feed totals disagree with StoreInfo.events",
        ));
    }
    if audited_logical != info.logical_payload_bytes || feed_logical != info.logical_payload_bytes {
        return Err(Failure::new(
            "audit and feed totals disagree with StoreInfo.logical_payload_bytes",
        ));
    }
    if audit_decoded != feed_decoded {
        return Err(Failure::new(
            "audit and feed passes disagree on decoded bytes",
        ));
    }

    let report = Report {
        schema: SCHEMA,
        version: env!("CARGO_PKG_VERSION"),
        binary_sha256,
        scope: SCOPE,
        store_id: info.store_id.0,
        head: info.head,
        events: info.events,
        logical_payload_bytes: info.logical_payload_bytes,
        stored_frame_bytes: info.stored_frame_bytes,
        audit_pages,
        feed_pages,
        decoded_bytes: audit_decoded,
        feed_sha256: feed.finish(),
    };
    let value = output::to_value(&report)?;
    output::emit(out, &value)
}

fn executable_digest() -> Result<String> {
    let mut exe = std::fs::File::open("/proc/self/exe")
        .map_err(|e| Failure::new(format!("open running executable: {e}")))?;
    let mut buffer = [0u8; 65536];
    let mut hash = Sha256::new();
    loop {
        let n = exe
            .read(&mut buffer)
            .map_err(|e| Failure::new(format!("read running executable: {e}")))?;
        if n == 0 {
            break;
        }
        hash.update(&buffer[..n]);
    }
    Ok(hex(hash))
}

struct FeedDigest {
    hasher: Sha256,
}

impl FeedDigest {
    fn new() -> Self {
        let mut hasher = Sha256::new();
        hasher.update(FEED_DOMAIN);
        Self { hasher }
    }

    fn update(&mut self, record: &[u8]) -> Result<()> {
        let len = u64::try_from(record.len())
            .map_err(|_| Failure::new("feed transaction record exceeds u64 framing"))?;
        self.hasher.update(len.to_be_bytes());
        self.hasher.update(record);
        Ok(())
    }

    fn finish(self) -> String {
        hex(self.hasher)
    }
}

fn hex(hasher: Sha256) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(64);
    for byte in hasher.finalize() {
        text.push(HEX[(byte >> 4) as usize] as char);
        text.push(HEX[(byte & 0x0f) as usize] as char);
    }
    text
}

fn add_u64(total: &mut u64, increment: u64, label: &str) -> Result<()> {
    *total = total
        .checked_add(increment)
        .ok_or_else(|| Failure::new(format!("release audit {label} overflow")))?;
    Ok(())
}

/// Integers are big endian; strings and sequences have u64 length prefixes.
fn encode_record(out: &mut Vec<u8>, transaction: &Transaction) {
    out.clear();
    out.extend_from_slice(&transaction.store_id.0);
    out.extend_from_slice(&transaction.sequence.to_be_bytes());
    put_bytes(out, transaction.request_id.as_bytes());
    out.extend_from_slice(&(transaction.events.len() as u64).to_be_bytes());
    for event in &transaction.events {
        out.extend_from_slice(&event.id.transaction.to_be_bytes());
        out.extend_from_slice(&event.id.ordinal.to_be_bytes());
        put_bytes(out, event.entity.as_bytes());
        match event.event_time {
            Some(time) => {
                out.push(1);
                out.extend_from_slice(&time.to_be_bytes());
            }
            None => out.push(0),
        }
        put_version_id(out, event.predecessor);
        put_version_id(out, event.prior_live);
        match &event.operation {
            Operation::Put { payload } => {
                out.push(1);
                put_bytes(out, payload.as_bytes());
            }
            Operation::Delete { reason } => {
                out.push(2);
                put_bytes(out, reason.as_bytes());
            }
            Operation::Restore { payload } => {
                out.push(3);
                put_bytes(out, payload.as_bytes());
            }
        }
    }
}

fn put_bytes(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend_from_slice(&(bytes.len() as u64).to_be_bytes());
    out.extend_from_slice(bytes);
}

fn put_version_id(out: &mut Vec<u8>, id: Option<VersionId>) {
    match id {
        Some(id) => {
            out.push(1);
            out.extend_from_slice(&id.transaction.to_be_bytes());
            out.extend_from_slice(&id.ordinal.to_be_bytes());
        }
        None => out.push(0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qoredb::{StoreId, Version};

    fn transaction(payload: &str) -> Transaction {
        Transaction {
            store_id: StoreId([7; 16]),
            sequence: 1,
            request_id: "request-1".into(),
            events: vec![Version {
                id: VersionId {
                    transaction: 1,
                    ordinal: 0,
                },
                entity: "entity".into(),
                event_time: Some(12),
                predecessor: None,
                prior_live: None,
                operation: Operation::Put {
                    payload: payload.into(),
                },
            }],
        }
    }

    #[test]
    fn canonical_record_is_stable_and_includes_payload() {
        let mut first = Vec::new();
        let mut second = Vec::new();
        encode_record(&mut first, &transaction("alpha"));
        encode_record(&mut second, &transaction("alpha"));
        assert_eq!(first, second);

        let mut changed = Vec::new();
        encode_record(&mut changed, &transaction("beta"));
        assert_ne!(first, changed);
    }

    #[test]
    fn ops_002_feed_v1_matches_independently_framed_history() {
        // Independent big-endian fixture: 81, 93 and 83 bytes before length framing.
        let mut digest = FeedDigest::new();
        let mut bytes = Vec::new();
        let mut tx = transaction("a");
        tx.request_id = "p".into();
        tx.events[0].entity = "e".into();
        tx.events[0].event_time = Some(-1);
        encode_record(&mut bytes, &tx);
        assert_eq!(bytes.len(), 81);
        digest.update(&bytes).unwrap();

        tx.sequence = 2;
        tx.request_id = "d".into();
        let event = &mut tx.events[0];
        event.predecessor = Some(event.id);
        event.prior_live = Some(event.id);
        event.id.transaction = 2;
        event.event_time = None;
        event.operation = Operation::Delete { reason: "b".into() };
        encode_record(&mut bytes, &tx);
        assert_eq!(bytes.len(), 93);
        digest.update(&bytes).unwrap();

        tx.sequence = 3;
        tx.request_id = "r".into();
        let event = &mut tx.events[0];
        event.predecessor = Some(event.id);
        event.prior_live = None;
        event.id.transaction = 3;
        event.operation = Operation::Restore {
            payload: "c".into(),
        };
        encode_record(&mut bytes, &tx);
        assert_eq!(bytes.len(), 83);
        digest.update(&bytes).unwrap();
        assert_eq!(
            digest.finish(),
            "3e65c8f6917e4f960b10a3f530a72e20bc2505589ac4a8066079e8442046f8df"
        );
    }
}
