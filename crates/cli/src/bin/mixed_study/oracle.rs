//! Post-window whole-identity and feed oracle.
//!
//! This work happens after the measurement window and is timed separately. It
//! streams the full committed feed, compares every transaction against the
//! regenerated expected workload, walks the audit view once, samples exact
//! point/range responses, and checks retry identity without crediting new work.

use std::time::Instant;

use qoredb::{CommitRequest, Cut, Mutation, PageLimits, RecoveryMode, Selector, Store};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::compare;
use super::fixture::{DIGEST_DOMAIN, EPOCH_BASE};
use super::model::Model;
use super::{Result, elapsed_ns, hex};

const PAGE_ROWS: usize = 64;
const MAX_PAGES: u64 = 1_000_000;

pub struct OracleReport {
    pub ok: bool,
    pub value: Value,
}

pub fn verify(
    store: &mut Store,
    model: &Model,
    mode: RecoveryMode,
    committed_writes: u64,
    committed_bytes: u64,
) -> Result<OracleReport> {
    let started = Instant::now();
    let info = store
        .info()
        .map_err(|error| format!("oracle info: {error}"))?;
    let fixture = model.fixture();
    let expected_head = fixture.initial_batches.saturating_add(committed_writes);
    let expected_events = expected_head;
    let expected_logical = fixture.initial_bytes.saturating_add(committed_bytes);
    let mut checks = Vec::new();
    push(
        &mut checks,
        "persisted_recovery_mode_matches",
        info.recovery_mode == mode,
        format!(
            "store mode {:?} != requested {:?}",
            info.recovery_mode, mode
        ),
    );
    push(
        &mut checks,
        "head_matches_committed_plan",
        info.head == expected_head,
        format!("head {} != expected {}", info.head, expected_head),
    );
    push(
        &mut checks,
        "events_match_committed_transactions",
        info.events == expected_events,
        format!("events {} != expected {}", info.events, expected_events),
    );
    push(
        &mut checks,
        "logical_payload_bytes_match",
        info.logical_payload_bytes == expected_logical,
        format!(
            "logical bytes {} != expected {}",
            info.logical_payload_bytes, expected_logical
        ),
    );

    let cut = store
        .pin(None)
        .map_err(|error| format!("oracle pin: {error}"))?;
    push(
        &mut checks,
        "pinned_cut_identity_matches",
        cut.store_id == info.store_id && cut.sequence == info.head,
        "pinned cut store_id or sequence differs from info",
    );

    let feed = verify_feed(store, cut, model, info.head)?;
    push(
        &mut checks,
        "feed_sequence_contiguous",
        feed.contiguous,
        "feed sequences were not contiguous",
    );
    push(
        &mut checks,
        "feed_transaction_count_matches",
        feed.transactions == info.head,
        format!(
            "feed transactions {} != head {}",
            feed.transactions, info.head
        ),
    );
    push(
        &mut checks,
        "feed_event_count_matches",
        feed.events == info.events,
        format!("feed events {} != info events {}", feed.events, info.events),
    );
    push(
        &mut checks,
        "feed_identity_and_content_match",
        feed.mismatches == 0,
        format!("{} feed mismatch(es)", feed.mismatches),
    );
    let expected_digest = model.expected_digest(info.head)?;
    push(
        &mut checks,
        "encoded_input_digest_matches",
        expected_digest == feed.digest,
        format!("expected {expected_digest}, observed {}", feed.digest),
    );

    let audit = verify_audit(store, cut)?;
    push(
        &mut checks,
        "audit_transaction_total_matches",
        audit.transactions == info.head,
        format!(
            "audit transactions {} != head {}",
            audit.transactions, info.head
        ),
    );
    push(
        &mut checks,
        "audit_event_total_matches",
        audit.events == info.events,
        format!(
            "audit events {} != info events {}",
            audit.events, info.events
        ),
    );
    push(
        &mut checks,
        "audit_logical_total_matches",
        audit.logical == info.logical_payload_bytes,
        format!(
            "audit logical bytes {} != info {}",
            audit.logical, info.logical_payload_bytes
        ),
    );

    let samples = verify_samples(store, cut, model)?;
    push(
        &mut checks,
        "sampled_point_and_range_match",
        samples.ok,
        format!("{} sampled point/range mismatch(es)", samples.mismatches),
    );

    let retry = retry_last(store, model, info.head, info.events)?;
    push(
        &mut checks,
        "retry_last_deduplicates",
        retry.ok,
        retry.detail,
    );

    let after = store
        .info()
        .map_err(|error| format!("oracle post info: {error}"))?;
    push(
        &mut checks,
        "retry_did_not_advance_head",
        after.head == info.head && after.events == info.events,
        format!(
            "head/events moved from {}/{} to {}/{}",
            info.head, info.events, after.head, after.events
        ),
    );

    let ok = checks
        .iter()
        .all(|check| check.get("ok") == Some(&Value::Bool(true)));
    let value = json!({
        "ok": ok,
        "verify_ns": elapsed_ns(started),
        "scope": "post-window verification; excluded from the load window",
        "head": info.head,
        "events": info.events,
        "expected_head": expected_head,
        "expected_events": expected_events,
        "logical_payload_bytes": info.logical_payload_bytes,
        "expected_logical_payload_bytes": expected_logical,
        "recovery_mode": info.recovery_mode,
        "pinned_cut": {"store_id": cut.store_id.to_string(), "sequence": cut.sequence},
        "expected_digest": expected_digest,
        "observed_digest": feed.digest,
        "feed": {
            "transactions": feed.transactions,
            "events": feed.events,
            "pages": feed.pages,
            "mismatches": feed.mismatches,
        },
        "audit": {
            "transactions": audit.transactions,
            "events": audit.events,
            "logical_payload_bytes": audit.logical,
            "pages": audit.pages,
        },
        "sampled": samples.detail,
        "retry": retry.detail_value,
        "checks": checks,
    });
    Ok(OracleReport { ok, value })
}

struct FeedReport {
    digest: String,
    transactions: u64,
    events: u64,
    pages: u64,
    mismatches: u64,
    contiguous: bool,
}

fn verify_feed(store: &Store, cut: Cut, model: &Model, head: u64) -> Result<FeedReport> {
    let limits = PageLimits {
        rows: PAGE_ROWS,
        ..PageLimits::default()
    };
    let mut after = 0u64;
    let mut expected_sequence = 0u64;
    let mut digest = Sha256::new();
    digest.update(DIGEST_DOMAIN);
    let mut transactions = 0u64;
    let mut events = 0u64;
    let mut pages = 0u64;
    let mut mismatches = 0u64;
    let mut contiguous = true;
    loop {
        let page = store
            .feed(cut, after, limits)
            .map_err(|error| format!("oracle feed: {error}"))?;
        pages += 1;
        if page.cut != cut {
            mismatches += 1;
        }
        for transaction in &page.items {
            let expected = model.expected_request(transaction.sequence)?;
            let check = compare::check_transaction(transaction, &expected);
            if !check.ok {
                mismatches += 1;
            }
            if transaction.sequence != expected_sequence + 1 {
                contiguous = false;
            }
            expected_sequence = transaction.sequence;
            let mut mutations = Vec::with_capacity(transaction.events.len());
            for event in &transaction.events {
                events += 1;
                mutations.push(Mutation {
                    entity: event.entity.clone(),
                    event_time: event.event_time,
                    operation: event.operation.clone(),
                });
            }
            let rebuilt = CommitRequest {
                request_id: transaction.request_id.clone(),
                mutations,
            };
            let bytes =
                serde_json::to_vec(&rebuilt).map_err(|error| format!("encode feed: {error}"))?;
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(&bytes);
            transactions += 1;
        }
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => return Err("feed pagination did not advance".into()),
            None => break,
        }
        if pages > MAX_PAGES {
            return Err("feed pagination did not terminate".into());
        }
    }
    if expected_sequence != head {
        contiguous = false;
    }
    Ok(FeedReport {
        digest: hex(&digest.finalize()),
        transactions,
        events,
        pages,
        mismatches,
        contiguous,
    })
}

struct AuditTotals {
    transactions: u64,
    events: u64,
    logical: u64,
    pages: u64,
}

fn verify_audit(store: &Store, cut: Cut) -> Result<AuditTotals> {
    let limits = PageLimits {
        rows: PAGE_ROWS,
        ..PageLimits::default()
    };
    let mut after = 0u64;
    let mut totals = AuditTotals {
        transactions: 0,
        events: 0,
        logical: 0,
        pages: 0,
    };
    loop {
        let page = store
            .audit_page(cut, after, limits)
            .map_err(|error| format!("oracle audit: {error}"))?;
        totals.pages += 1;
        totals.transactions += page.transactions as u64;
        totals.events += page.events as u64;
        totals.logical += page.logical_payload_bytes;
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => return Err("audit pagination did not advance".into()),
            None => break,
        }
        if totals.pages > MAX_PAGES {
            return Err("audit pagination did not terminate".into());
        }
    }
    Ok(totals)
}

struct SampleReport {
    ok: bool,
    mismatches: u64,
    detail: Value,
}

fn verify_samples(store: &Store, cut: Cut, model: &Model) -> Result<SampleReport> {
    let fixture = model.fixture();
    let mut indices = vec![0usize, fixture.entities / 2, fixture.entities - 1];
    indices.sort_unstable();
    indices.dedup();
    let mut mismatches = 0u64;
    let mut sampled = Vec::new();
    for index in indices {
        let entity = fixture.entity(index);
        let expected = model.expected_latest(index, cut.sequence)?;
        let observed = store
            .point(cut, &entity, Selector::Latest)
            .map_err(|error| format!("oracle latest {entity}: {error}"))?;
        let check = compare::check_version(&entity, &observed, &expected);
        if !check.ok {
            mismatches += 1;
        }
        let temporal_time = EPOCH_BASE + cut.sequence as i64;
        let expected_temporal = model.expected_temporal(index, cut.sequence, temporal_time)?;
        let observed_temporal = store
            .point(cut, &entity, Selector::EventTime(temporal_time))
            .map_err(|error| format!("oracle temporal {entity}: {error}"))?;
        let temporal_check =
            compare::check_version(&entity, &observed_temporal, &expected_temporal);
        if !temporal_check.ok {
            mismatches += 1;
        }
        sampled.push(json!({
            "entity": entity,
            "latest": check.detail,
            "temporal": temporal_check.detail,
        }));
    }
    let limits = PageLimits {
        rows: 8,
        ..PageLimits::default()
    };
    let mut after: Option<String> = None;
    let mut range_rows = 0u64;
    for _ in 0..2 {
        let expected = model.expected_range(cut.sequence, after.as_deref(), 8)?;
        let page = store
            .range(cut, after.as_deref(), limits)
            .map_err(|error| format!("oracle range: {error}"))?;
        range_rows += page.items.len() as u64;
        let check = compare::check_range(&page, &expected);
        if !check.ok {
            mismatches += 1;
        }
        sampled.push(json!({"range": check.detail}));
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
    }
    Ok(SampleReport {
        ok: mismatches == 0,
        mismatches,
        detail: json!({"rows": sampled, "range_rows_checked": range_rows}),
    })
}

struct RetryReport {
    ok: bool,
    detail: String,
    detail_value: Value,
}

fn retry_last(store: &mut Store, model: &Model, head: u64, events: u64) -> Result<RetryReport> {
    let Some(cycle) = model.last_mixed_cycle() else {
        return Ok(RetryReport {
            ok: true,
            detail: "no mixed write to retry".into(),
            detail_value: json!({"skipped": true}),
        });
    };
    let request = model.fixture().write_request(cycle);
    match store.commit(&request) {
        Ok(receipt) => {
            let ok = receipt.sequence == head && receipt.events == 1;
            Ok(RetryReport {
                ok,
                detail: format!(
                    "retry returned sequence {} events {}; expected {} and 1",
                    receipt.sequence, receipt.events, head
                ),
                detail_value: json!({
                    "cycle": cycle,
                    "sequence": receipt.sequence,
                    "events": receipt.events,
                    "expected_sequence": head,
                    "expected_events": events,
                }),
            })
        }
        Err(error) => Ok(RetryReport {
            ok: false,
            detail: format!("retry commit: {error}"),
            detail_value: json!({"cycle": cycle, "error": error.to_string()}),
        }),
    }
}

fn push(checks: &mut Vec<Value>, name: &str, ok: bool, detail: impl Into<String>) {
    checks.push(json!({
        "name": name,
        "ok": ok,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    }));
}
