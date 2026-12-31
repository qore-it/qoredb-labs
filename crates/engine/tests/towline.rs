#[path = "towline/controls.rs"]
mod controls;
#[path = "towline/fixture.rs"]
mod fixture;
#[path = "towline/replay.rs"]
mod replay;
#[path = "towline/wire.rs"]
mod wire;

use std::fs;

use controls::{assert_inactive, check_restored, foreign_record, load_journal, refuse, rehash};
use fixture::{build, full_feed, intent_digest, recover_events_only, sha256_hex};
use qoredb::{Conflict, Operation, TransactionStatus};
use replay::{Refusal, replay_journal};
use serde_json::json;
use wire::{decode_journal, encode_journal};

const PROTOCOL_SHA256: &str = "71a042487ed252ce8799d423a1cb07b385107e0c037c1db8d3a138c133e39d17";
const STRUCTURAL_SHA256: &str = "77cbeea6343673864865bad115868c3637e1f8a2c8f545688d75f6136f616d5d";
const PROTOCOL: &[u8] = include_bytes!("../../../docs/research/towline-protocol.md");

fn protocol_hash() -> String {
    sha256_hex(PROTOCOL)
}

fn tempdir() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

#[test]
fn event_only_recovery_matches_feed_but_loses_durable_decisions() {
    let temp = tempdir();
    let fixture = build(temp.path());
    let (_, records) = load_journal(&fixture);

    assert_eq!(records.len(), 6);
    assert_eq!(records[0].outcome.events, 2);
    assert_eq!(records[1].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(records[2].outcome.status, TransactionStatus::Conflict);
    assert_eq!(records[3].outcome.status, TransactionStatus::Committed);
    assert_eq!(records[5].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(records[5].outcome.sequence, None);
    assert_eq!(records[5].base.sequence, fixture.source_info.head);
    assert_eq!(records[5].outcome.checked_through, fixture.source_info.head);
    assert_eq!(fixture.source_retry_g2, records[1].outcome);

    let destination = temp.path().join("event-only");
    let mut recovered = recover_events_only(&fixture, &destination, &records);
    assert_eq!(recovered.info().unwrap(), fixture.source_info);
    assert_eq!(full_feed(&recovered), fixture.source_feed);

    let lost = fixture
        .source_ids
        .iter()
        .zip(&fixture.source_outcomes)
        .filter_map(|(id, source)| {
            let actual = recovered.outcome(id).unwrap();
            (source.is_some() && actual.is_none()).then(|| id.clone())
        })
        .collect::<Vec<_>>();
    assert_eq!(
        lost,
        vec![
            "g2-read-only".to_string(),
            "g3-conflict".to_string(),
            "g6-final-nonwrite".to_string(),
        ]
    );
    for (id, source) in fixture.source_ids.iter().zip(&fixture.source_outcomes) {
        let actual = recovered.outcome(id).unwrap();
        if lost.contains(id) {
            assert_eq!(actual, None);
        } else {
            assert_eq!(actual.as_ref(), source.as_ref(), "retry {id}");
        }
    }

    let g2 = &records[1];
    let changed = recovered.transact(g2.base, &g2.request).unwrap();
    assert_eq!(changed.status, TransactionStatus::Conflict);
    assert_eq!(changed.conflict, Some(Conflict::Condition { index: 0 }));
    assert_eq!(changed.checked_through, fixture.source_info.head);
    assert_ne!(changed, g2.outcome);
    assert_eq!(fixture.source_retry_g2, g2.outcome);

    let g5 = &records[4];
    let before_info = recovered.info().unwrap();
    let before_feed = full_feed(&recovered);
    let retried_g5 = recovered.transact(g5.base, &g5.request).unwrap();
    assert_eq!(retried_g5, g5.outcome);
    assert_eq!(
        recovered.outcome("g5-lost-reply").unwrap(),
        Some(g5.outcome.clone())
    );
    assert_eq!(recovered.info().unwrap(), before_info);
    assert_eq!(full_feed(&recovered), before_feed);
}

#[test]
fn guarded_inventory_restores_exact_state_and_interrupted_replay() {
    let temp = tempdir();
    let fixture = build(temp.path());
    let (journal_bytes, records) = load_journal(&fixture);
    assert_eq!(protocol_hash(), PROTOCOL_SHA256);

    let good = temp.path().join("inventory-good");
    let checks = replay_journal(
        &fixture.package,
        &fixture.package_report,
        &good,
        &records,
        &fixture.base_binding,
        &fixture.terminal,
        None,
    )
    .unwrap();
    assert_eq!(checks, records.len());
    let good_info = check_restored(&fixture, &good, &records);
    assert_eq!(good_info, fixture.source_info);

    let interrupted = temp.path().join("inventory-interrupted");
    let checks = replay_journal(
        &fixture.package,
        &fixture.package_report,
        &interrupted,
        &records,
        &fixture.base_binding,
        &fixture.terminal,
        Some(3),
    )
    .unwrap();
    assert_eq!(checks, records.len() + 3);
    let terminal_info = check_restored(&fixture, &interrupted, &records);
    assert_eq!(terminal_info, fixture.source_info);

    let writes = records
        .iter()
        .filter(|record| record.outcome.status == TransactionStatus::Committed)
        .cloned()
        .collect::<Vec<_>>();
    let nonwrites = records
        .iter()
        .filter(|record| record.outcome.status != TransactionStatus::Committed)
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(writes.len() + nonwrites.len(), records.len());
    let write_bytes = encode_journal(&writes).len();
    let nonwrite_bytes = encode_journal(&nonwrites).len();
    assert_eq!(write_bytes + nonwrite_bytes, journal_bytes.len());
    assert_eq!(journal_bytes.len(), fixture.terminal.encoded_bytes);

    let structural = json!({
        "schema": "qoredb-labs/towline/v1",
        "protocol_sha256": protocol_hash(),
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "head": terminal_info.head,
        "writes": writes.len(),
        "nonwrites": nonwrites.len(),
        "checked": records.len(),
    });
    let structural_text = serde_json::to_string(&structural).unwrap();
    assert_eq!(sha256_hex(structural_text.as_bytes()), STRUCTURAL_SHA256);
    println!("\nQOREDB_TOWLINE {structural_text}");
    let detail = json!({
        "schema": "qoredb-labs/towline/detail/v1",
        "record_count": records.len(),
        "encoded_bytes": journal_bytes.len(),
        "writes": writes.len(),
        "write_bytes": write_bytes,
        "nonwrites": nonwrites.len(),
        "nonwrite_bytes": nonwrite_bytes,
    });
    println!(
        "QOREDB_TOWLINE_DETAIL {}",
        serde_json::to_string(&detail).unwrap()
    );
}

#[test]
fn inventory_controls_refuse_foreign_missing_reordered_tampered_and_wrong() {
    let temp = tempdir();
    let fixture = build(temp.path());
    let (_, records) = load_journal(&fixture);
    let root = temp.path();
    let base = &fixture.base_binding;
    let terminal = &fixture.terminal;

    let mut wrong_base = base.clone();
    wrong_base.package_sha256 = "00".repeat(32);
    refuse(
        &fixture,
        root,
        "refuse-base-binding",
        &records,
        &wrong_base,
        terminal,
        Refusal::BaseBinding,
    );

    let truncated = records[..records.len() - 1].to_vec();
    refuse(
        &fixture,
        root,
        "refuse-missing-final",
        &truncated,
        base,
        terminal,
        Refusal::Inventory,
    );

    let mut reordered = records.clone();
    reordered.swap(2, 3);
    refuse(
        &fixture,
        root,
        "refuse-reorder-digest",
        &reordered,
        base,
        terminal,
        Refusal::Inventory,
    );

    let mut semantic_reorder = records.clone();
    semantic_reorder.swap(0, 3);
    let reorder_terminal = rehash(&semantic_reorder, terminal);
    refuse(
        &fixture,
        root,
        "refuse-reorder-outcome",
        &semantic_reorder,
        base,
        &reorder_terminal,
        Refusal::Outcome { index: 0 },
    );

    let foreign = foreign_record(root, &fixture);
    let mut foreign_records = records.clone();
    *foreign_records.last_mut().unwrap() = foreign;
    let foreign_terminal = rehash(&foreign_records, terminal);
    refuse(
        &fixture,
        root,
        "refuse-foreign",
        &foreign_records,
        base,
        &foreign_terminal,
        Refusal::ForeignBase,
    );

    let mut stale_intent = records.clone();
    stale_intent[0].request.mutations[0].operation = Operation::Put {
        payload: "evil".into(),
    };
    let stale_terminal = rehash(&stale_intent, terminal);
    refuse(
        &fixture,
        root,
        "refuse-stale-intent",
        &stale_intent,
        base,
        &stale_terminal,
        Refusal::Intent,
    );

    let mut recomputed = stale_intent.clone();
    recomputed[0].intent = intent_digest(recomputed[0].base, &recomputed[0].request);
    let feed_terminal = rehash(&recomputed, terminal);
    refuse(
        &fixture,
        root,
        "refuse-altered-feed",
        &recomputed,
        base,
        &feed_terminal,
        Refusal::FeedDigest,
    );

    let mut wrong_outcome = records.clone();
    wrong_outcome[3].outcome.status = TransactionStatus::Conflict;
    wrong_outcome[3].outcome.conflict = Some(Conflict::Condition { index: 0 });
    let wrong_terminal = rehash(&wrong_outcome, terminal);
    refuse(
        &fixture,
        root,
        "refuse-wrong-outcome",
        &wrong_outcome,
        base,
        &wrong_terminal,
        Refusal::Outcome { index: 3 },
    );
}

#[test]
fn damaged_journal_bytes_and_pruned_last_record_refuse_before_replay() {
    let temp = tempdir();
    let fixture = build(temp.path());
    let (bytes, records) = load_journal(&fixture);
    assert_eq!(records.len(), 6);
    assert_eq!(records[5].outcome.status, TransactionStatus::ReadOnly);
    assert_eq!(records[5].outcome.sequence, None);

    let mut damaged = bytes.clone();
    let middle = damaged.len() / 2;
    damaged[middle] = 0xff;
    let damaged_path = temp.path().join("damaged-journal.jsonl");
    fs::write(&damaged_path, &damaged).unwrap();
    assert!(decode_journal(&fs::read(&damaged_path).unwrap()).is_err());
    let untouched = temp.path().join("refuse-damaged-bytes");
    assert_inactive(temp.path(), &untouched);

    let no_newline = bytes[..bytes.len() - 1].to_vec();
    let no_newline_path = temp.path().join("no-newline-journal.jsonl");
    fs::write(&no_newline_path, &no_newline).unwrap();
    assert!(decode_journal(&fs::read(&no_newline_path).unwrap()).is_err());
    assert_inactive(temp.path(), &untouched);

    let body = &bytes[..bytes.len() - 1];
    let cut = body
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1);
    assert!(cut > 0);
    let pruned = body[..cut].to_vec();
    let pruned_path = temp.path().join("pruned-journal.jsonl");
    fs::write(&pruned_path, &pruned).unwrap();
    let pruned_records = decode_journal(&fs::read(&pruned_path).unwrap()).unwrap();
    assert_eq!(pruned_records.len(), records.len() - 1);
    let destination = temp.path().join("refuse-pruned-last");
    let actual = replay_journal(
        &fixture.package,
        &fixture.package_report,
        &destination,
        &pruned_records,
        &fixture.base_binding,
        &fixture.terminal,
        None,
    )
    .unwrap_err();
    assert_eq!(actual, Refusal::Inventory);
    assert_inactive(temp.path(), &destination);
}
