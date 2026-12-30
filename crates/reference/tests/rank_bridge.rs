#[path = "rank_bridge/check.rs"]
mod check;
#[path = "rank_bridge/cursor.rs"]
mod cursor;
#[path = "rank_bridge/fixture.rs"]
mod fixture;
#[path = "rank_bridge/format.rs"]
mod format;
#[path = "rank_bridge/inventory.rs"]
mod inventory;
#[path = "rank_bridge/negative.rs"]
mod negative;
#[path = "rank_bridge/part.rs"]
mod part;
#[path = "rank_bridge/query.rs"]
mod query;
#[path = "rank_bridge/report.rs"]
mod report;

use check::{Counters, DENSE_LIMIT, SELECTIVE_SMALL, verify_full, verify_pass};
use fixture::{
    INITIAL_HEAD, PREFIX_END, commit_all, copy_tree, initial_requests, late_request, read_feed,
};
use format::Refusal;
use negative::NegativeInputs;
use part::Part;
use qoredb::{PageLimits, SearchSelector, Selector, Store, StoreOptions, TransactionStatus};
use qoredb_goals::canonical::sha256_hex;
use query::{Composite, QueryOptions};
use report::ReportInput;
use std::fs;

const PLAN: &[u8] = include_bytes!("../../../docs/research/rank-bridge-protocol.md");

#[test]
fn generated_prefix_suffix_matches_store_and_refuses_gaps() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let source_dir = root.join("source");
    let full_dir = root.join("full");
    let prefix_dir = root.join("materialized/prefix");
    let suffix_dir = root.join("materialized/suffix");
    let suffix_plus_dir = root.join("materialized/suffix_plus");
    let prefix_manifest = root.join("manifests/prefix.json");
    let suffix_manifest = root.join("manifests/suffix.json");
    let suffix_plus_manifest = root.join("manifests/suffix_plus.json");
    let initial = initial_requests();
    let late = late_request();
    assert_eq!(initial.len(), INITIAL_HEAD as usize);

    let mut source = Store::create(&source_dir, StoreOptions::default()).unwrap();
    let receipts = commit_all(&mut source, &initial);
    assert_eq!(source.info().unwrap().head, INITIAL_HEAD);
    for sequence in [3u64, 4, 65] {
        let expected = receipts[(sequence - 1) as usize];
        assert_eq!(
            source.commit(&initial[(sequence - 1) as usize]).unwrap(),
            expected
        );
    }
    assert_eq!(source.info().unwrap().head, INITIAL_HEAD);
    let cut65 = source.pin(Some(INITIAL_HEAD)).unwrap();
    let initial_txs = read_feed(&source, cut65);
    assert_eq!(initial_txs.len(), INITIAL_HEAD as usize);
    let initial_events: u64 = initial_txs.iter().map(|tx| tx.events.len() as u64).sum();
    let receipt_events: u64 = receipts
        .iter()
        .map(|receipt| u64::from(receipt.events))
        .sum();
    assert_eq!(initial_events, receipt_events);
    let store_id = source.info().unwrap().store_id.to_string();

    let (prefix_part, prefix_stats, prefix_pin) = Part::build(
        &prefix_dir,
        &prefix_manifest,
        &store_id,
        1,
        &initial_txs[..3],
        None,
    )
    .unwrap();
    let (suffix_part, suffix_stats, suffix_pin) = Part::build(
        &suffix_dir,
        &suffix_manifest,
        &store_id,
        4,
        &initial_txs[3..],
        Some(&prefix_part),
    )
    .unwrap();
    assert_eq!(
        (
            prefix_part.meta().transactions,
            suffix_part.meta().transactions
        ),
        (PREFIX_END, INITIAL_HEAD - PREFIX_END)
    );
    drop(prefix_part);
    drop(suffix_part);

    drop(source);
    copy_tree(&source_dir, &full_dir);
    let mut uncovered = Store::open(&source_dir, StoreOptions::default()).unwrap();
    assert!(uncovered.text_progress().unwrap().is_none());
    let mut full = Store::open(&full_dir, StoreOptions::default()).unwrap();
    let progress = full.index_text(None).unwrap();
    assert!(progress.complete);
    assert_eq!(progress.through, INITIAL_HEAD);
    drop(full);
    let full = Store::open(&full_dir, StoreOptions::default()).unwrap();
    assert_eq!(full.text_progress().unwrap().unwrap().through, INITIAL_HEAD);
    for (sequence, receipt) in [(3u64, receipts[2]), (4, receipts[3]), (65, receipts[64])] {
        let request = &initial[(sequence - 1) as usize];
        let outcome = uncovered.outcome(&request.request_id).unwrap().unwrap();
        assert_eq!(outcome.sequence, Some(sequence));
        assert_eq!(outcome.base, None);
        assert_eq!(outcome.events, receipt.events);
        assert_eq!(outcome.status, TransactionStatus::Committed);
    }

    let bridge = Composite::open(&prefix_pin, &suffix_pin).unwrap();
    let cold_files = bridge.open_files();
    let cold_bytes = bridge.open_bytes();
    let cold_probes = bridge.open_probes();
    let resident_bytes = bridge.resident_bytes();
    let manifest_entries = bridge.manifest_entries();
    let pass1 = verify_pass(&bridge, &full, &uncovered);

    let cut65 = uncovered.pin(Some(INITIAL_HEAD)).unwrap();
    let negatives = negative::verify(NegativeInputs {
        root,
        prefix_pin: &prefix_pin,
        suffix_pin: &suffix_pin,
        bridge: &bridge,
        store_id: &store_id,
        initial_txs: &initial_txs,
        cut65,
    });

    let tail_page = uncovered
        .feed(
            cut65,
            PREFIX_END,
            PageLimits {
                rows: 8,
                examined: 8,
                ..PageLimits::default()
            },
        )
        .unwrap();
    let tail_covered = tail_page.items.len() as u64;
    let tail_required = INITIAL_HEAD - PREFIX_END;
    let tail_remaining = tail_required - tail_covered;
    let tail_scan_refused = tail_page.next.is_some()
        || tail_page
            .items
            .last()
            .is_none_or(|tx| tx.sequence != cut65.sequence);
    assert_eq!(tail_page.examined, 8);
    assert_eq!(tail_covered, 8);
    assert_eq!(tail_remaining, 54);
    assert!(tail_scan_refused);

    drop(bridge);
    drop(full);
    let mut full = Store::open(&full_dir, StoreOptions::default()).unwrap();
    let bridge = Composite::open(&prefix_pin, &suffix_pin).unwrap();
    let pass2 = verify_pass(&bridge, &full, &uncovered);
    let reopen_equal = pass1 == pass2;
    assert!(reopen_equal);

    let (selective_small_result, selective_small_work) = bridge.query_measured(
        cut65,
        "zephyr",
        &QueryOptions {
            selector: SearchSelector::One(Selector::Latest),
            rows: 20,
            examined: SELECTIVE_SMALL,
            after: None,
        },
    );
    assert!(matches!(selective_small_result, Err(Refusal::Limit)));
    let (dense_small_result, dense_small_work) = bridge.query_measured(
        cut65,
        "red",
        &QueryOptions {
            selector: SearchSelector::One(Selector::Latest),
            rows: 20,
            examined: DENSE_LIMIT,
            after: None,
        },
    );
    assert!(matches!(dense_small_result, Err(Refusal::Limit)));
    let red_postings = format!("{}.json", sha256_hex(b"red"));
    let dense_file_bytes = fs::metadata(prefix_dir.join("postings").join(&red_postings))
        .unwrap()
        .len()
        + fs::metadata(suffix_dir.join("postings").join(&red_postings))
            .unwrap()
            .len();
    let whole_files_charged = dense_small_work.files_read == 2
        && dense_small_work.bytes_read == dense_file_bytes
        && dense_small_work.postings == 8;
    assert!(whole_files_charged);

    let pin65 = uncovered.pin(Some(INITIAL_HEAD)).unwrap();
    let late_receipt = full.commit(&late).unwrap();
    assert_eq!(late_receipt.sequence, 66);
    let uncovered_receipt = uncovered.commit(&late).unwrap();
    assert_eq!(uncovered_receipt, late_receipt);
    assert_eq!(full.commit(&late).unwrap(), late_receipt);
    assert_eq!(full.info().unwrap().head, 66);
    let progress = full.text_progress().unwrap().unwrap();
    assert_eq!((progress.through, progress.complete), (66, true));
    let late_cut = uncovered.pin(Some(66)).unwrap();
    let all_txs = read_feed(&uncovered, late_cut);
    assert_eq!(all_txs.len(), 66);
    assert_eq!(&all_txs[..65], &initial_txs[..]);
    assert_eq!(all_txs[65].request_id, late.request_id);
    let late_events = all_txs[65].events.len() as u64;

    let mut late_counters = Counters::default();
    verify_full(
        &bridge,
        &full,
        &uncovered,
        pin65,
        "red",
        SearchSelector::One(Selector::Latest),
        &mut late_counters,
    );
    let late_pin_matches = true;
    let stale_suffix_refused = matches!(
        bridge.query(
            late_cut,
            "red",
            &QueryOptions {
                selector: SearchSelector::One(Selector::Latest),
                rows: 20,
                examined: 1_000_000,
                after: None,
            }
        ),
        Err(Refusal::StaleSuffix {
            requested: 66,
            covered: 65
        })
    );
    assert!(stale_suffix_refused);

    let (_, extension_stats, suffix_plus_pin) = Part::build(
        &suffix_plus_dir,
        &suffix_plus_manifest,
        &store_id,
        4,
        &all_txs[3..],
        Some(bridge.prefix()),
    )
    .unwrap();
    let bridge_plus = Composite::open(&prefix_pin, &suffix_plus_pin).unwrap();
    verify_full(
        &bridge_plus,
        &full,
        &uncovered,
        late_cut,
        "red",
        SearchSelector::One(Selector::Latest),
        &mut late_counters,
    );
    verify_full(
        &bridge_plus,
        &full,
        &uncovered,
        late_cut,
        "red",
        SearchSelector::All,
        &mut late_counters,
    );
    verify_full(
        &bridge_plus,
        &full,
        &uncovered,
        pin65,
        "red",
        SearchSelector::One(Selector::Latest),
        &mut late_counters,
    );
    let late_extended_matches = true;

    let protocol_sha256 = sha256_hex(PLAN);
    report::emit(&ReportInput {
        protocol_sha256: &protocol_sha256,
        prefix_stats: &prefix_stats,
        suffix_stats: &suffix_stats,
        extension_stats: &extension_stats,
        pass: &pass1,
        negatives: &negatives,
        cold_files,
        cold_probes,
        cold_bytes,
        resident_bytes,
        manifest_entries,
        selective_small: &selective_small_work,
        dense_small: &dense_small_work,
        whole_files_charged,
        transactions: all_txs.len(),
        events: initial_events + late_events,
        tail_required,
        tail_covered,
        tail_remaining,
        tail_scan_refused,
        stale_suffix_refused,
        late_pin_matches,
        late_extended_matches,
        reopen_equal,
    });
}
