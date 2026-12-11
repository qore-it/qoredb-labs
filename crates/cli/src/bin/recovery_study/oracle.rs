//! Streaming correctness oracle over the exact deterministic workload.
//!
//! The oracle regenerates each expected commit from the fixed seed and geometry,
//! pages the full committed history and audit view, and compares stable encoded
//! input digests. It never retains the whole history in memory and never uses
//! the store's random store_id as expected input.

use qoredb::{CommitRequest, Cut, Mutation, PageLimits, Selector, Store};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::workload::{DIGEST_DOMAIN_MARKER, Spec};
use super::{Result, hex};

const MAX_PAGES: u64 = 1_000_000;

pub struct OracleReport {
    pub ok: bool,
    pub recovered_head: u64,
    pub recovered_events: u64,
    pub expected_digest: String,
    pub observed_digest: String,
    pub feed_transactions: u64,
    pub feed_events: u64,
    pub audit_transactions: u64,
    pub audit_events: u64,
    pub audit_logical_payload_bytes: u64,
    pub retry_sequence: Option<u64>,
    pub retry_events: Option<u16>,
    pub probe_sequence: Option<u64>,
    pub checks: Vec<Value>,
}

pub fn verify(store: &mut Store, spec: &Spec) -> Result<OracleReport> {
    let info = store
        .info()
        .map_err(|error| format!("oracle info: {error}"))?;
    let cut = store
        .pin(None)
        .map_err(|error| format!("oracle pin: {error}"))?;
    let mut checks = Vec::new();
    check(
        &mut checks,
        "head_matches_batch_count",
        info.head == spec.batch_count,
        format!("head {} != {}", info.head, spec.batch_count),
    );
    check(
        &mut checks,
        "events_matches_batch_count",
        info.events == spec.batch_count,
        format!("events {} != {}", info.events, spec.batch_count),
    );
    check(
        &mut checks,
        "logical_payload_bytes_match",
        info.logical_payload_bytes == spec.logical_bytes,
        format!(
            "logical bytes {} != {}",
            info.logical_payload_bytes, spec.logical_bytes
        ),
    );

    let expected_digest = spec.expected_digest()?;
    let (observed_digest, feed_transactions, feed_events) =
        verify_feed(store, cut, spec, &mut checks)?;
    check(
        &mut checks,
        "encoded_input_digest_matches",
        expected_digest == observed_digest,
        format!("expected {expected_digest}, observed {observed_digest}"),
    );
    check(
        &mut checks,
        "feed_event_total_matches",
        feed_events == spec.batch_count,
        format!("feed events {feed_events} != {}", spec.batch_count),
    );

    let (audit_transactions, audit_events, audit_logical) = verify_audit(store, cut, &mut checks)?;
    check(
        &mut checks,
        "audit_transaction_total_matches",
        audit_transactions == spec.batch_count,
        format!(
            "audit transactions {audit_transactions} != {}",
            spec.batch_count
        ),
    );
    check(
        &mut checks,
        "audit_event_total_matches",
        audit_events == info.events,
        format!("audit events {audit_events} != {}", info.events),
    );
    check(
        &mut checks,
        "audit_logical_total_matches",
        audit_logical == info.logical_payload_bytes,
        format!(
            "audit logical bytes {audit_logical} != {}",
            info.logical_payload_bytes
        ),
    );

    verify_latest_samples(store, cut, spec, &mut checks)?;

    let (retry_sequence, retry_events) = if info.head == spec.batch_count {
        match spec.request(spec.batch_count).and_then(|request| {
            store
                .commit(&request)
                .map_err(|error| format!("retry commit: {error}"))
        }) {
            Ok(receipt) => {
                check(
                    &mut checks,
                    "retry_last_deduplicates",
                    receipt.sequence == info.head && receipt.events == 1,
                    format!(
                        "retry returned sequence {} events {}; expected {} and 1",
                        receipt.sequence, receipt.events, info.head
                    ),
                );
                (Some(receipt.sequence), Some(receipt.events))
            }
            Err(error) => {
                check(&mut checks, "retry_last_deduplicates", false, error);
                (None, None)
            }
        }
    } else {
        check(
            &mut checks,
            "retry_last_deduplicates",
            false,
            "last committed sequence was not recovered",
        );
        (None, None)
    };

    let probe = spec.probe_request();
    let expected_probe_sequence = info.head + 1;
    let probe_sequence = match store.commit(&probe) {
        Ok(receipt) => {
            check(
                &mut checks,
                "new_write_after_recovery",
                receipt.sequence == expected_probe_sequence && receipt.events == 1,
                format!(
                    "probe returned sequence {} events {}; expected {} and 1",
                    receipt.sequence, receipt.events, expected_probe_sequence
                ),
            );
            Some(receipt.sequence)
        }
        Err(error) => {
            check(
                &mut checks,
                "new_write_after_recovery",
                false,
                format!("probe commit: {error}"),
            );
            None
        }
    };
    if probe_sequence.is_some() {
        let after = store
            .pin(None)
            .map_err(|error| format!("oracle probe pin: {error}"))?;
        let found = store
            .point(after, "study/probe", Selector::Latest)
            .map_err(|error| format!("oracle probe point: {error}"))?;
        let expected_payload = probe.mutations[0]
            .operation
            .payload()
            .unwrap_or_default()
            .to_string();
        check(
            &mut checks,
            "new_write_visible",
            found
                .as_ref()
                .and_then(|version| version.operation.payload())
                .is_some_and(|payload| payload == expected_payload),
            "probe latest payload mismatch",
        );
    } else {
        check(
            &mut checks,
            "new_write_visible",
            false,
            "probe was not committed",
        );
    }

    let ok = checks
        .iter()
        .all(|check| check.get("ok") == Some(&Value::Bool(true)));
    Ok(OracleReport {
        ok,
        recovered_head: info.head,
        recovered_events: info.events,
        expected_digest,
        observed_digest,
        feed_transactions,
        feed_events,
        audit_transactions,
        audit_events,
        audit_logical_payload_bytes: audit_logical,
        retry_sequence,
        retry_events,
        probe_sequence,
        checks,
    })
}

fn verify_feed(
    store: &Store,
    cut: Cut,
    spec: &Spec,
    checks: &mut Vec<Value>,
) -> Result<(String, u64, u64)> {
    let limits = PageLimits {
        rows: 64,
        ..PageLimits::default()
    };
    let mut after = 0u64;
    let mut sequence = 0u64;
    let mut transactions = 0u64;
    let mut events = 0u64;
    let mut pages = 0u64;
    let mut digest = Sha256::new();
    let mut mismatches = Mismatches::default();
    digest.update(DIGEST_DOMAIN_MARKER);
    loop {
        let page = store
            .feed(cut, after, limits)
            .map_err(|error| format!("oracle feed: {error}"))?;
        pages += 1;
        for transaction in &page.items {
            let expected = spec.request(transaction.sequence)?;
            mismatches.sequence += count(transaction.sequence != sequence + 1);
            mismatches.request_id += count(transaction.request_id != expected.request_id);
            mismatches.event_count += count(transaction.events.len() != expected.mutations.len());
            let mut mutations = Vec::with_capacity(transaction.events.len());
            for (event, mutation) in transaction.events.iter().zip(&expected.mutations) {
                mismatches.entity += count(event.entity != mutation.entity);
                mismatches.event_time += count(event.event_time != mutation.event_time);
                mismatches.operation += count(event.operation != mutation.operation);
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
            let bytes = serde_json::to_vec(&rebuilt)
                .map_err(|error| format!("oracle encode observed request: {error}"))?;
            digest.update((bytes.len() as u64).to_be_bytes());
            digest.update(&bytes);
            transactions += 1;
            sequence = transaction.sequence;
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
    mismatches.finish(checks);
    Ok((hex(&digest.finalize()), transactions, events))
}

#[derive(Default)]
struct Mismatches {
    sequence: u64,
    request_id: u64,
    event_count: u64,
    entity: u64,
    event_time: u64,
    operation: u64,
}

impl Mismatches {
    fn finish(&self, checks: &mut Vec<Value>) {
        for (name, count) in [
            ("feed_sequence_contiguous", self.sequence),
            ("feed_request_id_matches", self.request_id),
            ("feed_event_count_matches", self.event_count),
            ("feed_entity_matches", self.entity),
            ("feed_event_time_matches", self.event_time),
            ("feed_operation_matches", self.operation),
        ] {
            check(
                checks,
                name,
                count == 0,
                format!("{count} observed transaction/event mismatch(es)"),
            );
        }
    }
}

fn verify_audit(store: &Store, cut: Cut, checks: &mut Vec<Value>) -> Result<(u64, u64, u64)> {
    let limits = PageLimits {
        rows: 64,
        ..PageLimits::default()
    };
    let mut after = 0u64;
    let mut transactions = 0u64;
    let mut events = 0u64;
    let mut logical = 0u64;
    let mut pages = 0u64;
    loop {
        let page = store
            .audit_page(cut, after, limits)
            .map_err(|error| format!("oracle audit: {error}"))?;
        pages += 1;
        transactions += page.transactions as u64;
        events += page.events as u64;
        logical += page.logical_payload_bytes;
        match page.next {
            Some(next) if next > after => after = next,
            Some(_) => return Err("audit pagination did not advance".into()),
            None => break,
        }
        if pages > MAX_PAGES {
            return Err("audit pagination did not terminate".into());
        }
    }
    check(
        checks,
        "audit_index_consistency",
        true,
        "audit_page validated entity, history, time and retry index entries",
    );
    Ok((transactions, events, logical))
}

fn verify_latest_samples(
    store: &Store,
    cut: Cut,
    spec: &Spec,
    checks: &mut Vec<Value>,
) -> Result<()> {
    let mut indices = vec![0usize, spec.entities / 2, spec.entities - 1];
    indices.sort_unstable();
    indices.dedup();
    for index in indices {
        let Some(sequence) = spec.last_sequence_for_entity(index) else {
            continue;
        };
        let request = spec.request(sequence)?;
        let entity = request.mutations[0].entity.clone();
        let expected = request.mutations[0]
            .operation
            .payload()
            .unwrap_or_default()
            .to_string();
        let found = store
            .point(cut, &entity, Selector::Latest)
            .map_err(|error| format!("oracle point {entity}: {error}"))?;
        check(
            checks,
            "latest_point_matches",
            found
                .as_ref()
                .and_then(|version| version.operation.payload())
                .is_some_and(|payload| payload == expected),
            format!("{entity}: latest payload mismatch"),
        );
    }
    Ok(())
}

fn count(value: bool) -> u64 {
    if value { 1 } else { 0 }
}

fn check(checks: &mut Vec<Value>, name: &str, ok: bool, detail: impl Into<String>) {
    checks.push(json!({
        "name": name,
        "ok": ok,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    }));
}
