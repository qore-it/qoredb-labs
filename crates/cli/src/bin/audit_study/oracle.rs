//! Post-window, lane-independent oracle.
//!
//! Runs after the foreground window and after the audit lane has been stopped.
//! It streams the full committed feed, verifies every transaction identity and
//! payload, compares the canonical input digest, checks every ACK sequence,
//! walks every entity's pinned latest point and the full bounded range, and
//! walks the audit view totals once more through `Store::audit_page`.

use std::time::Instant;

use qoredb::{CommitRequest, Cut, Mutation, PageLimits, Selector, Store, Transaction};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::fixture::{DIGEST_DOMAIN, Fixture, update_request};
use super::{Result, elapsed_ns, hex};

const FEED_ROWS: usize = 64;
const RANGE_ROWS: usize = 8;
const AUDIT_ROWS: usize = 64;
const MAX_PAGES: u64 = 1_000_000;

pub struct Oracle {
    pub ok: bool,
    pub value: Value,
}

pub fn verify(
    store: &Store,
    fixture: &Fixture,
    expected_digest: &str,
    committed: u64,
    acks: &[u64],
) -> Result<Oracle> {
    let started = Instant::now();
    let info = store.info().map_err(|error| error.to_string())?;
    let expected_head = fixture.initial_transactions.saturating_add(committed);
    let expected_events = expected_head;
    let expected_logical = fixture
        .initial_bytes()
        .saturating_add(committed.saturating_mul(fixture.payload_bytes as u64));
    let mut checks = Vec::new();

    push(
        &mut checks,
        "head_matches_committed_plan",
        info.head == expected_head,
        format!("head {} != expected {}", info.head, expected_head),
    );
    push(
        &mut checks,
        "events_match_transactions",
        info.events == expected_events,
        format!("events {} != expected {}", info.events, expected_events),
    );
    push(
        &mut checks,
        "logical_payload_matches",
        info.logical_payload_bytes == expected_logical,
        format!(
            "logical bytes {} != expected {}",
            info.logical_payload_bytes, expected_logical
        ),
    );

    let cut = store.pin(None).map_err(|error| error.to_string())?;
    push(
        &mut checks,
        "pinned_cut_matches_head",
        cut.store_id == info.store_id && cut.sequence == info.head,
        "pinned cut store or sequence differs from info",
    );

    let feed = verify_feed(store, fixture, cut, expected_head)?;
    push(
        &mut checks,
        "feed_sequence_contiguous",
        feed.contiguous,
        "feed sequences were not contiguous",
    );
    push(
        &mut checks,
        "feed_transaction_count_matches",
        feed.transactions == expected_head,
        format!("feed {} != head {}", feed.transactions, expected_head),
    );
    push(
        &mut checks,
        "feed_event_count_matches",
        feed.events == expected_events,
        format!(
            "feed events {} != expected {}",
            feed.events, expected_events
        ),
    );
    push(
        &mut checks,
        "feed_identity_and_content_match",
        feed.mismatches == 0,
        format!("{} feed mismatch(es)", feed.mismatches),
    );
    push(
        &mut checks,
        "input_digest_matches",
        feed.digest == expected_digest,
        format!("expected {expected_digest}, observed {}", feed.digest),
    );
    push(
        &mut checks,
        "ack_count_matches_committed",
        acks.len() as u64 == committed,
        format!("{} ACKs != {} committed", acks.len(), committed),
    );
    let acks_ok = acks.iter().enumerate().all(|(index, sequence)| {
        *sequence
            == fixture
                .initial_transactions
                .saturating_add(index as u64)
                .saturating_add(1)
    }) && if committed > 0 {
        acks.last().copied() == Some(expected_head)
    } else {
        acks.is_empty()
    };
    push(
        &mut checks,
        "ack_sequences_match_commits",
        acks_ok,
        "ACK sequences were not the committed prefix",
    );

    let points = verify_points(store, fixture, cut, expected_head)?;
    push(
        &mut checks,
        "all_pinned_latest_points_match",
        points.mismatches == 0,
        format!("{} point mismatch(es)", points.mismatches),
    );

    let range = verify_range(store, fixture, cut, expected_head)?;
    push(
        &mut checks,
        "full_range_matches",
        range.mismatches == 0 && range.rows == fixture.entities as u64,
        format!(
            "{} range mismatch(es), {} rows != {} entities",
            range.mismatches, range.rows, fixture.entities
        ),
    );

    let audit = verify_audit(store, cut)?;
    push(
        &mut checks,
        "audit_transaction_total_matches",
        audit.transactions == expected_head,
        format!(
            "audit transactions {} != {}",
            audit.transactions, expected_head
        ),
    );
    push(
        &mut checks,
        "audit_event_total_matches",
        audit.events == expected_events,
        format!("audit events {} != {}", audit.events, expected_events),
    );
    push(
        &mut checks,
        "audit_logical_total_matches",
        audit.logical == expected_logical,
        format!("audit logical {} != {}", audit.logical, expected_logical),
    );

    let after = store.info().map_err(|error| error.to_string())?;
    push(
        &mut checks,
        "oracle_did_not_advance_head",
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
        "scope": "post-window and post-stop verification; never credited to the foreground window or the audit lane",
        "head": info.head,
        "events": info.events,
        "expected_head": expected_head,
        "expected_events": expected_events,
        "logical_payload_bytes": info.logical_payload_bytes,
        "expected_logical_payload_bytes": expected_logical,
        "pinned_cut": {"store_id": cut.store_id.to_string(), "sequence": cut.sequence},
        "expected_digest": expected_digest,
        "observed_digest": feed.digest,
        "feed": {
            "transactions": feed.transactions,
            "events": feed.events,
            "pages": feed.pages,
            "mismatches": feed.mismatches,
        },
        "points_checked": points.checked,
        "range_rows": range.rows,
        "audit": {
            "transactions": audit.transactions,
            "events": audit.events,
            "logical_payload_bytes": audit.logical,
            "pages": audit.pages,
        },
        "checks": checks,
    });
    Ok(Oracle { ok, value })
}

struct FeedReport {
    digest: String,
    transactions: u64,
    events: u64,
    pages: u64,
    mismatches: u64,
    contiguous: bool,
}

fn verify_feed(store: &Store, fixture: &Fixture, cut: Cut, head: u64) -> Result<FeedReport> {
    let limits = PageLimits {
        rows: FEED_ROWS,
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
        if page.items.is_empty() && after < head {
            return Err(format!("feed stalled at {after} below head {head}"));
        }
        for transaction in &page.items {
            let expected = fixture
                .request_for_sequence(transaction.sequence)
                .map_err(|error| format!("oracle request: {error}"))?;
            let check = check_transaction(transaction, &expected, cut);
            if !check.is_empty() {
                mismatches += 1;
            }
            if transaction.sequence != expected_sequence + 1 {
                contiguous = false;
            }
            expected_sequence = transaction.sequence;
            let rebuilt = rebuild(transaction);
            update_request(&mut digest, &rebuilt);
            transactions += 1;
            events += transaction.events.len() as u64;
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

fn check_transaction(transaction: &Transaction, expected: &CommitRequest, cut: Cut) -> Vec<String> {
    let mut problems = Vec::new();
    if transaction.store_id != cut.store_id {
        problems.push("store identity".into());
    }
    if transaction.request_id != expected.request_id {
        problems.push("request identity".into());
    }
    if transaction.events.len() != expected.mutations.len() {
        problems.push("event count".into());
        return problems;
    }
    for (event, mutation) in transaction.events.iter().zip(&expected.mutations) {
        let payload = event.operation.payload().unwrap_or_default();
        let expected_payload = mutation.operation.payload().unwrap_or_default();
        if event.entity != mutation.entity
            || event.event_time != mutation.event_time
            || payload != expected_payload
        {
            problems.push(format!("event {}", transaction.sequence));
            break;
        }
    }
    problems
}

fn rebuild(transaction: &Transaction) -> CommitRequest {
    let mutations = transaction
        .events
        .iter()
        .map(|event| Mutation {
            entity: event.entity.clone(),
            event_time: event.event_time,
            operation: event.operation.clone(),
        })
        .collect();
    CommitRequest {
        request_id: transaction.request_id.clone(),
        mutations,
    }
}

struct CountReport {
    checked: u64,
    mismatches: u64,
    rows: u64,
}

fn latest_sequences(fixture: &Fixture, head: u64) -> Vec<u64> {
    let mut latest = vec![0u64; fixture.entities];
    for sequence in 1..=head.min(fixture.initial_transactions + fixture.cycles) {
        let index = if sequence <= fixture.initial_transactions {
            ((sequence - 1) % fixture.entities as u64) as usize
        } else {
            let cycle = sequence - fixture.initial_transactions - 1;
            (cycle % fixture.entities as u64) as usize
        };
        latest[index] = sequence;
    }
    latest
}

fn verify_points(store: &Store, fixture: &Fixture, cut: Cut, head: u64) -> Result<CountReport> {
    let latest = latest_sequences(fixture, head);
    let mut checked = 0u64;
    let mut mismatches = 0u64;
    for (index, sequence) in latest.iter().enumerate() {
        if *sequence == 0 {
            continue;
        }
        let entity = fixture.entity(index);
        let expected = fixture
            .payload_for_sequence(*sequence, fixture.cycle_for_sequence(*sequence))
            .map_err(|error| format!("oracle point payload: {error}"))?;
        let observed = store
            .point(cut, &entity, Selector::Latest)
            .map_err(|error| format!("oracle point {entity}: {error}"))?;
        checked += 1;
        let ok = observed.is_some_and(|version| {
            version.entity == entity
                && version.id.transaction == *sequence
                && version.id.ordinal == 0
                && version.event_time == Some(fixture.event_time(*sequence))
                && version.operation.payload().unwrap_or_default() == expected
        });
        if !ok {
            mismatches += 1;
        }
    }
    Ok(CountReport {
        checked,
        mismatches,
        rows: 0,
    })
}

fn verify_range(store: &Store, fixture: &Fixture, cut: Cut, head: u64) -> Result<CountReport> {
    let latest = latest_sequences(fixture, head);
    let limits = PageLimits {
        rows: RANGE_ROWS,
        ..PageLimits::default()
    };
    let mut after: Option<String> = None;
    let mut rows = 0u64;
    let mut mismatches = 0u64;
    let mut pages = 0u64;
    let mut last_index: Option<usize> = None;
    loop {
        let page = store
            .range(cut, after.as_deref(), limits)
            .map_err(|error| format!("oracle range: {error}"))?;
        pages += 1;
        if page.cut != cut {
            mismatches += 1;
        }
        for version in &page.items {
            rows += 1;
            let index = entity_index(fixture, &version.entity);
            match index {
                Some(index) if last_index.is_none_or(|last| index > last) => {
                    last_index = Some(index)
                }
                _ => mismatches += 1,
            }
            let expected = index.and_then(|index| {
                let sequence = latest[index];
                fixture
                    .payload_for_sequence(sequence, fixture.cycle_for_sequence(sequence))
                    .ok()
                    .map(|payload| (sequence, payload))
            });
            let ok = expected.is_some_and(|(sequence, payload)| {
                version.id.transaction == sequence
                    && version.id.ordinal == 0
                    && version.event_time == Some(fixture.event_time(sequence))
                    && version.operation.payload().unwrap_or_default() == payload
            });
            if !ok {
                mismatches += 1;
            }
        }
        match page.next {
            Some(next) => after = Some(next),
            None => break,
        }
        if pages > MAX_PAGES {
            return Err("range pagination did not terminate".into());
        }
    }
    Ok(CountReport {
        checked: rows,
        mismatches,
        rows,
    })
}

fn entity_index(fixture: &Fixture, entity: &str) -> Option<usize> {
    let digits = entity.strip_prefix("entity/")?;
    let index = digits.parse::<usize>().ok()?;
    (index < fixture.entities && fixture.entity(index) == entity).then_some(index)
}

struct AuditTotals {
    transactions: u64,
    events: u64,
    logical: u64,
    pages: u64,
}

fn verify_audit(store: &Store, cut: Cut) -> Result<AuditTotals> {
    let limits = PageLimits {
        rows: AUDIT_ROWS,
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
        totals.transactions = totals.transactions.saturating_add(page.transactions as u64);
        totals.events = totals.events.saturating_add(page.events as u64);
        totals.logical = totals.logical.saturating_add(page.logical_payload_bytes);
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

fn push(checks: &mut Vec<Value>, name: &str, ok: bool, detail: impl Into<String>) {
    checks.push(json!({
        "name": name,
        "ok": ok,
        "detail": if ok { Value::Null } else { Value::String(detail.into()) },
    }));
}
