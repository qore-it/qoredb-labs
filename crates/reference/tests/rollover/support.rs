//! Deterministic records, oracle views and repeated verification helpers.

use super::codec::Ordinal;
use super::directory::{DOMAIN, Pin, RUN_SIZE, Refusal, Store, Token, Work};
use super::format::{Member, Record};
use super::schema::{Selector, UnitDesc};
use super::tree::{LeafEntry, TreeWork};
use super::tree_ops::TreeStore;
use serde::Serialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

#[derive(Default, Serialize)]
pub struct Checks {
    pub cursor_resumes: u64,
    pub full_replays: u64,
    pub pin_checks: u64,
    pub latest_views: u64,
    pub continuity_records_checked: u64,
    pub request_exact_retries: u64,
    pub changed_intent_refusals: u64,
    pub mixed_format_reads: u64,
    pub failed_switches: u64,
    pub rejected_corrupt: u64,
    pub rejected_missing: u64,
    pub rejected_gap: u64,
    pub rejected_swapped: u64,
    pub interrupts_before_selection: u64,
    pub interrupts_after_selection: u64,
    pub unselected_not_adopted: u64,
    pub stale_selection_refusals: u64,
    pub stale_token_refusals: u64,
    pub foreign_token_refusals: u64,
    pub malformed_token_refusals: u64,
    pub caught_up_tokens: u64,
    pub missing_selected_refusals: u64,
    pub corrupt_selected_refusals: u64,
    pub swapped_selected_refusals: u64,
    pub torn_transaction_refusals: u64,
    pub truncated_unit_refusals: u64,
    pub capped_full_refusals: u64,
    pub capped_alias_refusals: u64,
    pub beyond_u64_checks: u64,
    pub retirements: u64,
    pub restarts: u64,
}

fn member(key: &str, value: &str) -> Member {
    Member {
        key: key.to_owned(),
        value: value.to_owned(),
    }
}

fn record(seq: u128, intent: &str, members: &[(&str, &str)]) -> Record {
    Record {
        seq: Ordinal(seq),
        request: format!("req-{seq:04}"),
        intent: intent.to_owned(),
        members: members
            .iter()
            .map(|(key, value)| member(key, value))
            .collect(),
    }
}

pub fn records() -> Vec<Record> {
    vec![
        record(0, "create-a-base", &[("a", "base"), ("b", "one")]),
        record(1, "create-c-one", &[("c", "one")]),
        record(2, "update-b-two", &[("b", "two")]),
        record(3, "create-d-one", &[("d", "one")]),
        record(4, "correct-a-fixed", &[("a", "fixed"), ("note", "corr-4")]),
        record(5, "update-c-two", &[("c", "two")]),
        record(6, "create-e-one", &[("e", "one")]),
        record(7, "update-d-two", &[("d", "two")]),
        record(8, "correct-b-final", &[("b", "final"), ("note", "corr-8")]),
        record(9, "create-f-one", &[("f", "one")]),
        record(10, "update-e-two", &[("e", "two")]),
        record(11, "update-f-two", &[("f", "two")]),
    ]
}

pub fn segment_records(all: &[Record], segment: u128) -> Vec<Record> {
    let start = usize::try_from(segment * RUN_SIZE).expect("segment offset fits usize");
    let count = usize::try_from(RUN_SIZE).expect("run size fits usize");
    all[start..start + count].to_vec()
}

pub fn early_pin() -> Pin {
    Pin {
        domain: DOMAIN.to_owned(),
        through: Ordinal(2),
    }
}

pub fn early_token() -> Token {
    Token {
        domain: DOMAIN.to_owned(),
        next_seq: Ordinal(1),
    }
}

pub fn expected_view(all: &[Record], through: usize) -> BTreeMap<String, String> {
    let mut state = BTreeMap::new();
    for record in &all[..through] {
        for member in &record.members {
            state.insert(member.key.clone(), member.value.clone());
        }
    }
    state
}

fn verify_store(
    store: &mut Store,
    all: &[Record],
    checks: &mut Checks,
    work: &mut Work,
) -> Result<(), Refusal> {
    let head = store.head();
    let token = early_token();
    assert_eq!(Token::decode(&token.encode())?, token);
    let (records, next) = store.resume(&token, work)?;
    assert_eq!(
        records.as_slice(),
        &all[token.next_seq.0 as usize..head.0 as usize]
    );
    assert_eq!(next.next_seq, head);
    checks.cursor_resumes += 1;
    checks.continuity_records_checked += records.len() as u64;

    let full_token = Token {
        domain: DOMAIN.to_owned(),
        next_seq: Ordinal::ZERO,
    };
    let (full_records, full_next) = store.resume(&full_token, work)?;
    assert_eq!(full_records.as_slice(), &all[..head.0 as usize]);
    assert_eq!(full_next.next_seq, head);
    checks.full_replays += 1;
    checks.continuity_records_checked += full_records.len() as u64;

    let pin = early_pin();
    assert_eq!(store.view_through(&pin, work)?, expected_view(all, 2));
    checks.pin_checks += 1;
    let latest_pin = Pin {
        domain: DOMAIN.to_owned(),
        through: head,
    };
    assert_eq!(
        store.view_through(&latest_pin, work)?,
        expected_view(all, head.0 as usize)
    );
    checks.latest_views += 1;

    assert_eq!(
        store.lookup_request("req-0000", "create-a-base", work)?,
        all[0]
    );
    checks.request_exact_retries += 1;
    assert_eq!(
        store.lookup_request("req-0000", "create-a-wrong", work),
        Err(Refusal::ChangedIntent("req-0000".to_owned()))
    );
    checks.changed_intent_refusals += 1;
    if head.0 > 4 {
        assert_eq!(
            store.lookup_request("req-0004", "correct-a-fixed", work)?,
            all[4]
        );
        checks.request_exact_retries += 1;
        assert_eq!(
            store.lookup_request("req-0004", "correct-a-wrong", work),
            Err(Refusal::ChangedIntent("req-0004".to_owned()))
        );
        checks.changed_intent_refusals += 1;
    }
    let formats: BTreeSet<&str> = store
        .selector
        .units
        .iter()
        .map(|desc| desc.format.name())
        .collect();
    if formats.len() == 2 {
        checks.mixed_format_reads += 1;
    }
    Ok(())
}

pub fn open_verify(root: &Path, all: &[Record], checks: &mut Checks, work: &mut Work) -> Store {
    let mut store = Store::open(root, DOMAIN, work).unwrap();
    verify_store(&mut store, all, checks, work).unwrap();
    store
}

pub fn measure_row(root: &Path, all: &[Record], units: u64, checks: &mut Checks) -> (Value, Work) {
    let mut work = Work::default();
    let store = open_verify(root, all, checks, &mut work);
    let selector = &store.selector;
    let head = store.head();
    assert_eq!(selector.units.len() as u64, units);
    assert_eq!(head.0, u128::from(units) * RUN_SIZE);
    let data_bytes: u64 = selector.units.iter().map(|desc| desc.bytes).sum();
    let selector_bytes = selector.encode().len() as u64;
    let formats: Vec<&str> = selector
        .units
        .iter()
        .map(|desc| desc.format.name())
        .collect();
    let row = json!({
        "units": units,
        "records": head.0,
        "selector_bytes": selector_bytes,
        "data_bytes": data_bytes,
        "formats": formats,
        "cold_selector_reads": work.selector_reads,
        "cold_selector_bytes_read": work.selector_bytes_read,
        "cold_pointer_reads": work.pointer_reads,
        "cold_pointer_bytes_read": work.pointer_bytes_read,
        "cold_unit_reads": work.unit_reads,
        "cold_unit_bytes_read": work.unit_bytes_read,
        "cold_records_decoded": work.records_decoded,
        "full_rewrite_bytes": data_bytes
    });
    (row, work)
}

#[derive(Default, Serialize)]
pub struct TreeChecks {
    pub cold_opens: u64,
    pub first_lookups: u64,
    pub last_lookups: u64,
    pub interrupted_adds: u64,
    pub interrupted_replacements_before: u64,
    pub interrupted_replacements_after: u64,
    pub unselected_not_adopted: u64,
    pub failed_switches: u64,
    pub tampered_fresh_digest_refusals: u64,
    pub changed_intent_refusals: u64,
    pub exact_request_retries: u64,
    pub pin_checks: u64,
    pub cursor_replays: u64,
    pub relocated_original_pin_cursor_checks: u64,
    pub retired_units: u64,
    pub restarts: u64,
    pub stale_token_refusals: u64,
    pub caught_up_tokens: u64,
    pub foreign_domain_refusals: u64,
    pub missing_selected_refusals: u64,
    pub corrupt_selected_refusals: u64,
}

pub fn tree_records() -> Vec<Record> {
    let mut all = records();
    for seq in 12..771u128 {
        let slot = seq % 8;
        all.push(Record {
            seq: Ordinal(seq),
            request: format!("treq-{seq:04}"),
            intent: format!("append-k{slot}-v{seq}"),
            members: vec![Member {
                key: format!("k{slot}"),
                value: format!("v{seq}"),
            }],
        });
    }
    all
}

pub fn to_unit_desc(entry: &LeafEntry) -> UnitDesc {
    UnitDesc {
        segment: entry.segment,
        format: entry.format,
        path: entry.path.clone(),
        digest: entry.digest,
        bytes: entry.bytes,
        records: entry.records,
    }
}

pub fn flat_selector_bytes(entries: &[UnitDesc], revision: u64) -> u64 {
    let selector = Selector {
        revision,
        domain: DOMAIN.to_owned(),
        units: entries.to_vec(),
    };
    selector.encode().len() as u64
}

pub fn data_bytes(entries: &[UnitDesc]) -> u64 {
    entries.iter().map(|entry| entry.bytes).sum()
}

pub fn tree_checkpoint(
    root: &Path,
    all: &[Record],
    added_units: u64,
    flat_entries: &[UnitDesc],
    growth_work: &TreeWork,
    checks: &mut TreeChecks,
) -> (Value, TreeWork) {
    let mut row_work = TreeWork::default();
    let mut open_work = TreeWork::default();
    let opened = TreeStore::open(root, DOMAIN, &mut open_work).unwrap();
    assert_eq!(opened.meta.segments, added_units + 1);
    checks.cold_opens += 1;
    row_work.add(&open_work);

    let mut first_work = TreeWork::default();
    let first_store = TreeStore::open(root, DOMAIN, &mut first_work).unwrap();
    let first = first_store
        .read_record(Ordinal::ZERO, &mut first_work)
        .unwrap()
        .unwrap();
    assert_eq!(first, all[0]);
    checks.first_lookups += 1;
    row_work.add(&first_work);

    let mut last_work = TreeWork::default();
    let last_store = TreeStore::open(root, DOMAIN, &mut last_work).unwrap();
    let last = last_store
        .read_record(Ordinal(opened.meta.records as u128 - 1), &mut last_work)
        .unwrap()
        .unwrap();
    assert_eq!(last, all[opened.meta.records as usize - 1]);
    checks.last_lookups += 1;
    row_work.add(&last_work);

    let incremental_metadata = growth_work.node_bytes_written
        + growth_work.root_bytes_written
        + growth_work.staged_root_bytes_written;
    let row = json!({
        "added_units": added_units,
        "units": opened.meta.segments,
        "records": opened.meta.records,
        "height": opened.meta.height,
        "root_bytes": open_work.root_bytes_read,
        "cold_root_reads": open_work.root_reads,
        "cold_root_bytes": open_work.root_bytes_read,
        "cold_reopen_node_reads": open_work.node_reads,
        "cold_reopen_unit_reads": open_work.unit_reads,
        "first_node_reads": first_work.node_reads,
        "first_node_bytes": first_work.node_bytes_read,
        "first_unit_reads": first_work.unit_reads,
        "first_unit_bytes": first_work.unit_bytes_read,
        "first_total_reads": first_work.root_reads + first_work.node_reads + first_work.unit_reads,
        "first_total_bytes": first_work.root_bytes_read + first_work.node_bytes_read + first_work.unit_bytes_read,
        "last_node_reads": last_work.node_reads,
        "last_node_bytes": last_work.node_bytes_read,
        "last_unit_reads": last_work.unit_reads,
        "last_unit_bytes": last_work.unit_bytes_read,
        "last_total_reads": last_work.root_reads + last_work.node_reads + last_work.unit_reads,
        "last_total_bytes": last_work.root_bytes_read + last_work.node_bytes_read + last_work.unit_bytes_read,
        "flat_selector_bytes": flat_selector_bytes(flat_entries, opened.meta.revision),
        "full_data_rewrite_bytes": data_bytes(flat_entries),
        "incremental_metadata_bytes_so_far": incremental_metadata,
        "incremental_node_writes_so_far": growth_work.node_writes,
        "incremental_root_writes_so_far": growth_work.root_writes
    });
    (row, row_work)
}
