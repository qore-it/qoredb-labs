//! Paged and point reads at a pinned cut, with per-check tallies.

use std::collections::BTreeMap;
use std::time::Instant;

use qoredb::{Operation, PageLimits, Selector, Store, Version};
use serde_json::Value;

use crate::output;
use crate::screen::report::Tally;
use crate::screen::workload::Tracked;

const MAX_PAGES: u64 = 1_000_000;

pub struct Outcome {
    pub latencies: Vec<u64>,
    pub history_pages: u64,
    pub feed_pages: u64,
    pub feed_transactions: u64,
    pub feed_events: u64,
    pub range_pages: u64,
    pub sample_len: usize,
}

pub fn payload_of(version: &Version) -> Option<&str> {
    match &version.operation {
        Operation::Put { payload } | Operation::Restore { payload } => Some(payload),
        Operation::Delete { .. } => None,
    }
}

pub fn point(
    store: &Store,
    entity: &str,
    selector: Selector,
) -> std::result::Result<Option<Version>, String> {
    let cut = store.pin(None).map_err(|error| error.to_string())?;
    store
        .point(cut, entity, selector)
        .map_err(|error| error.to_string())
}

fn limits(rows: usize) -> PageLimits {
    PageLimits {
        rows: rows.max(1),
        ..PageLimits::default()
    }
}

pub fn sample_entities(tracked: &BTreeMap<String, Tracked>, late: &[String]) -> Vec<String> {
    let keys: Vec<&String> = tracked.keys().collect();
    let mut sample: Vec<String> = Vec::new();
    if !keys.is_empty() {
        for fraction in [0.0, 0.17, 0.33, 0.5, 0.67, 0.83, 1.0] {
            let index = ((keys.len() - 1) as f64 * fraction).round() as usize;
            if !sample.iter().any(|entity| entity == keys[index]) {
                sample.push(keys[index].clone());
            }
        }
    }
    for entity in late.iter().take(4) {
        if !sample.contains(entity) {
            sample.push(entity.clone());
        }
    }
    sample
}

pub fn verify(
    store: &Store,
    tracked: &BTreeMap<String, Tracked>,
    sample: &[String],
    rows: usize,
    checks: &mut Vec<Value>,
) -> crate::Result<Outcome> {
    let mut outcome = Outcome {
        latencies: Vec::new(),
        history_pages: 0,
        feed_pages: 0,
        feed_transactions: 0,
        feed_events: 0,
        range_pages: 0,
        sample_len: sample.len(),
    };
    let mut latest = Tally::new("point.latest");
    let mut oldest = Tally::new("point.oldest");
    let mut at_time = Tally::new("point.event_time");
    for entity in sample {
        let Some(expected) = tracked.get(entity) else {
            continue;
        };
        let expected_latest = expected.latest_payload.clone();
        let expected_first = expected.first_payload.clone();
        let expected_time = expected.latest_time;
        let started = Instant::now();
        match point(store, entity, Selector::Latest) {
            Ok(Some(version)) => {
                outcome.latencies.push(started.elapsed().as_micros() as u64);
                let ok = version.entity.as_str() == entity.as_str()
                    && payload_of(&version) == Some(expected_latest.as_str());
                latest.record(ok, format!("{entity}: latest payload mismatch"));
            }
            Ok(None) => latest.record(false, format!("{entity}: no latest version")),
            Err(error) => latest.record(false, format!("{entity}: {error}")),
        }
        match point(store, entity, Selector::Oldest) {
            Ok(Some(version)) => oldest.record(
                payload_of(&version) == Some(expected_first.as_str()),
                format!("{entity}: oldest payload mismatch"),
            ),
            Ok(None) => oldest.record(false, format!("{entity}: no oldest version")),
            Err(error) => oldest.record(false, format!("{entity}: {error}")),
        }
        match point(store, entity, Selector::EventTime(expected_time)) {
            Ok(Some(_)) => at_time.record(true, String::new()),
            Ok(None) => at_time.record(false, format!("{entity}: no version at its event time")),
            Err(error) => at_time.record(false, format!("{entity}: {error}")),
        }
    }
    latest.finish(checks);
    oldest.finish(checks);
    at_time.finish(checks);

    let mut history = Tally::new("history");
    for entity in sample.iter().take(3) {
        let expected = tracked.get(entity).map(|entry| entry.versions).unwrap_or(0);
        match page_all_history(store, entity, rows) {
            Ok((pages, versions)) => {
                outcome.history_pages += pages;
                history.record(
                    versions == expected,
                    format!(
                        "{entity}: {versions} version(s) in {pages} page(s); expected {expected}"
                    ),
                );
            }
            Err(error) => history.record(false, format!("{entity}: {error}")),
        }
    }
    history.finish(checks);

    let mut feed = Tally::new("feed");
    match page_all_feed(store, rows) {
        Ok((pages, transactions, events, ordered)) => {
            outcome.feed_pages = pages;
            outcome.feed_transactions = transactions;
            outcome.feed_events = events;
            feed.record(
                true,
                format!("{transactions} transaction(s) in {pages} page(s)"),
            );
            feed.record(ordered, "feed sequences were not strictly increasing");
        }
        Err(error) => feed.record(false, error),
    }
    feed.finish(checks);

    let mut range = Tally::new("range");
    match page_all_range(store, rows) {
        Ok((pages, versions)) => {
            outcome.range_pages = pages;
            range.record(pages > 0, "range pagination returned no page");
            range.record(true, format!("{versions} version(s) in {pages} page(s)"));
        }
        Err(error) => range.record(false, error),
    }
    range.finish(checks);

    Ok(outcome)
}

fn page_all_history(
    store: &Store,
    entity: &str,
    rows: usize,
) -> std::result::Result<(u64, u64), String> {
    let mut after = 0u64;
    let mut pages = 0u64;
    let mut versions = 0u64;
    loop {
        let cut = store.pin(None).map_err(|error| error.to_string())?;
        let page = store
            .history(cut, entity, after, limits(rows))
            .map_err(|error| error.to_string())?;
        pages += 1;
        versions += page.items.len() as u64;
        let next = output::to_value(&page.next).map_err(|error| error.message)?;
        let Some(cursor) = next.as_u64() else { break };
        if cursor <= after {
            break;
        }
        after = cursor;
        if pages > MAX_PAGES {
            return Err("history pagination did not terminate".into());
        }
    }
    Ok((pages, versions))
}

fn page_all_feed(store: &Store, rows: usize) -> std::result::Result<(u64, u64, u64, bool), String> {
    let mut after = 0u64;
    let mut pages = 0u64;
    let mut transactions = 0u64;
    let mut events = 0u64;
    let mut ordered = true;
    let mut previous = 0u64;
    loop {
        let cut = store.pin(None).map_err(|error| error.to_string())?;
        let page = store
            .feed(cut, after, limits(rows))
            .map_err(|error| error.to_string())?;
        pages += 1;
        for transaction in &page.items {
            if transaction.sequence <= previous {
                ordered = false;
            }
            previous = transaction.sequence;
            transactions += 1;
            events += transaction.events.len() as u64;
        }
        let next = output::to_value(&page.next).map_err(|error| error.message)?;
        let Some(cursor) = next.as_u64() else { break };
        if cursor <= after {
            break;
        }
        after = cursor;
        if pages > MAX_PAGES {
            return Err("feed pagination did not terminate".into());
        }
    }
    Ok((pages, transactions, events, ordered))
}

fn page_all_range(store: &Store, rows: usize) -> std::result::Result<(u64, u64), String> {
    let mut after: Option<String> = None;
    let mut pages = 0u64;
    let mut versions = 0u64;
    loop {
        let cut = store.pin(None).map_err(|error| error.to_string())?;
        let page = store
            .range(cut, after.as_deref(), limits(rows))
            .map_err(|error| error.to_string())?;
        pages += 1;
        versions += page.items.len() as u64;
        let next = output::to_value(&page.next).map_err(|error| error.message)?;
        let cursor = next
            .as_str()
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        match cursor {
            Some(cursor) if after.as_ref() != Some(&cursor) => after = Some(cursor),
            _ => break,
        }
        if pages > MAX_PAGES {
            return Err("range pagination did not terminate".into());
        }
    }
    Ok((pages, versions))
}
