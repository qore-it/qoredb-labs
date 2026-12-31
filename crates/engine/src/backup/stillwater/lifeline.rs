//! Test-only Lifeline protocol for a gated decision suffix during a live copy.
//!
//! The module is only compiled with the test-only Stillwater copier. It keeps
//! all state in disposable local files and never opens a production store.

mod base;
mod controls;
mod fixture;
mod loss;
mod owner;
mod replay;
mod wire;

use super::{CACHE, Snapshot};
use crate::backup::{BackupOptions, encode_hex, verify};
use crate::{Cut, Result, Store, TransactionStatus};
use base::{protected_base, refusal_error};
use controls::run_controls;
use fixture::{full_feed, put, request, seed};
use loss::{run_eager_loss, run_loss_cases};
use owner::{Fault, Gate, ReplyResult, Stop};
use replay::recover;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::fs;
use wire::{BaseBinding, Body, sha256_hex, tip_bytes};

const PROTOCOL: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/lifeline-protocol.md"
));
const PROTOCOL_SHA256: &str = "260d7d3d20147fd3fbdc35501e37b7b91b2f3207b38c3b38e5df891d731aca62";
const STRUCTURAL_SHA256: &str = "5ab6c7226d3fc9dea2e5108a55de5529bca4d972cc3b0490ef99a9b7545a93f6";

#[test]
fn gated_suffix_recovers_exact_state_while_eager_reply_loses_effect() -> Result<()> {
    let temp = tempfile::tempdir()?;
    let root = temp.path();
    let source = root.join("live-source");
    let package = root.join("live-base");
    let suffix_dir = root.join("live-suffix");
    let mut db = Store::create(&source, CACHE)?;
    let seeded = seed(&mut db)?;
    let old = seeded.old;
    let cut = seeded.cut;
    let base_info = seeded.info;
    let token = seeded.token.clone();
    let through = seeded.pending_through;
    let stale_req = request("live-stale", vec![put("stale", "blocked", 4)]);
    let write_req = request(
        "live-write",
        vec![put("a", "live one", 4), put("d", "live two", 5)],
    );
    let read_req = request("live-read", vec![]);
    let read_base = Cut {
        store_id: cut.store_id,
        sequence: 3,
    };
    let mut gate = Gate::new(&suffix_dir, "ledger")?;
    let snapshot = Snapshot::pin(&db)?;
    let (report, _work) = snapshot.package(&package, BackupOptions::default(), || {
        let stale = gate.decision(&mut db, old, stale_req.clone(), Fault::None)?;
        assert_eq!(stale.stop, Some(Stop::UnprotectedBase));
        assert!(stale.record_written && !stale.tip_written && stale.reply.is_none());
        let write = gate.decision(&mut db, cut, write_req.clone(), Fault::None)?;
        assert_eq!(write.stop, Some(Stop::UnprotectedBase));
        assert!(write.local_committed && write.record_written && !write.tip_written);
        let read = gate.decision(&mut db, read_base, read_req.clone(), Fault::None)?;
        assert_eq!(read.stop, Some(Stop::UnprotectedBase));
        assert!(read.record_written && !read.tip_written);
        let ack = gate.ack(&mut db, &token, "ledger", through, Fault::None)?;
        assert_eq!(ack.stop, Some(Stop::UnprotectedBase));
        assert!(ack.local_committed && ack.record_written && !ack.tip_written);
        assert_eq!(gate.entries.len(), 4);
        assert_eq!(gate.blocked_replies, 4);
        assert_eq!(gate.deferred.len(), 4);
        assert!(!gate.tip_checked);
        assert_eq!(gate.release_deferred().unwrap_err(), Stop::UnprotectedBase);
        Ok(())
    })?;

    let verified = verify(&package, BackupOptions::default())?;
    assert_eq!(verified, report);
    assert_eq!(report.store, base_info);
    let binding = BaseBinding {
        cut,
        info: base_info,
        package_sha256: report.sha256.clone(),
        package_physical_bytes: report.physical_bytes,
    };
    gate.finalize_base(&db, binding.clone())?;
    assert!(gate.tip_checked);
    assert_eq!(gate.tip_checks, 1);
    let terminal_info = db.info()?;
    assert_eq!(terminal_info.head, 3);
    assert_eq!(terminal_info.events, 5);
    assert_eq!(db.subscriber("ledger")?.status()?.acknowledged, 2);
    let terminal_feed = full_feed(&db);
    let expected_stale = db.outcome("live-stale")?.expect("stale conflict");
    let expected_write = db.outcome("live-write")?.expect("committed write");
    let expected_read = db.outcome("live-read")?.expect("read-only");
    assert_eq!(expected_stale.status, TransactionStatus::Conflict);
    assert_eq!(expected_write.status, TransactionStatus::Committed);
    assert_eq!(expected_write.events, 2);
    assert_eq!(expected_read.status, TransactionStatus::ReadOnly);

    let replies = gate.release_deferred().expect("base is protected");
    assert_eq!(replies.len(), 4);
    assert_eq!(gate.released_replies, 4);
    assert_eq!(gate.blocked_replies, 4);
    assert!(matches!(
        &replies[0].result,
        ReplyResult::Decision(outcome) if outcome.status == TransactionStatus::Conflict
    ));
    assert!(matches!(
        &replies[1].result,
        ReplyResult::Decision(outcome)
            if outcome.status == TransactionStatus::Committed && outcome.events == 2
    ));
    assert!(matches!(
        &replies[2].result,
        ReplyResult::Decision(outcome) if outcome.status == TransactionStatus::ReadOnly
    ));
    assert!(matches!(
        &replies[3].result,
        ReplyResult::Ack { consumer, acknowledged } if consumer == "ledger" && *acknowledged == 2
    ));

    drop(db);
    let reopened = Store::open(&source, CACHE)?;
    assert_eq!(reopened.info()?, terminal_info);
    assert_eq!(full_feed(&reopened), terminal_feed);
    assert_eq!(reopened.subscriber("ledger")?.status()?.acknowledged, 2);
    drop(reopened);
    fs::remove_dir_all(&source)?;
    assert!(!source.exists());

    let recovered_path = root.join("live-recovered");
    let (stats, main_tip) = recover(
        &package,
        &report,
        &suffix_dir,
        &binding,
        &recovered_path,
        Some(2),
    )
    .map_err(refusal_error)?;
    assert_eq!(main_tip.terminal.terminal_info, terminal_info);
    assert_eq!(stats.checked, 6);
    assert_eq!(stats.replay_actions, 6);
    assert_eq!(stats.idempotent_rechecks, 2);
    assert_eq!(stats.retry_checks, 4);
    let mut recovered = Store::open(&recovered_path, CACHE)?;
    assert_eq!(recovered.info()?, terminal_info);
    assert_eq!(full_feed(&recovered), terminal_feed);
    assert_eq!(
        recovered.outcome("live-stale")?,
        Some(expected_stale.clone())
    );
    assert_eq!(
        recovered.outcome("live-write")?,
        Some(expected_write.clone())
    );
    assert_eq!(recovered.outcome("live-read")?, Some(expected_read.clone()));
    assert_eq!(recovered.subscriber("ledger")?.status()?.acknowledged, 2);
    let before_info = recovered.info()?;
    let before_feed = full_feed(&recovered);
    assert_eq!(recovered.transact(old, &stale_req)?, expected_stale);
    assert_eq!(recovered.transact(cut, &write_req)?, expected_write);
    assert_eq!(recovered.transact(read_base, &read_req)?, expected_read);
    assert_eq!(recovered.info()?, before_info);
    assert_eq!(full_feed(&recovered), before_feed);
    drop(recovered);
    let reopened_recovered = Store::open(&recovered_path, CACHE)?;
    assert_eq!(reopened_recovered.info()?, terminal_info);
    assert_eq!(full_feed(&reopened_recovered), terminal_feed);
    assert_eq!(
        reopened_recovered
            .subscriber("ledger")?
            .status()?
            .acknowledged,
        2
    );
    drop(reopened_recovered);

    let (base_store, base_fixture) = protected_base(root, "loss")?;
    drop(base_store);
    let loss_summary = run_loss_cases(root, &base_fixture)?;
    let eager_missing = run_eager_loss(root, &base_fixture)?;
    let control_summary = run_controls(root, &base_fixture)?;

    let mut writes = 0usize;
    let mut nonwrites = 0usize;
    let mut acks = 0usize;
    for entry in &gate.entries {
        match &entry.body {
            Body::Ack(_) => acks += 1,
            Body::Decision(decision) => match decision.outcome.status {
                TransactionStatus::Committed => writes += 1,
                _ => nonwrites += 1,
            },
        }
    }
    assert_eq!((writes, nonwrites, acks), (1, 2, 1));
    let protocol_sha256 = encode_hex(&Sha256::digest(PROTOCOL));
    assert_eq!(protocol_sha256, PROTOCOL_SHA256);
    let structural = json!({
        "schema": "qoredb-labs/lifeline/v1",
        "protocol_sha256": protocol_sha256,
        "synthetic": true,
        "hardware_timing": false,
        "qualification_evidence": false,
        "promotion": false,
        "deployment_authorized": false,
        "base_head": base_info.head,
        "base_events": base_info.events,
        "head": terminal_info.head,
        "events": terminal_info.events,
        "suffix_records": gate.entries.len(),
        "writes": writes,
        "nonwrites": nonwrites,
        "acks": acks,
        "suffix_syncs": gate.sink.syncs,
        "blocked_replies": gate.blocked_replies,
        "released_replies": gate.released_replies,
        "tip_checks": gate.tip_checks,
        "checked": stats.checked,
        "replay_actions": stats.replay_actions,
        "idempotent_rechecks": stats.idempotent_rechecks,
        "retry_checks": stats.retry_checks,
        "loss_cases": loss_summary.cases,
        "lost_tip_refusals": loss_summary.lost_tip_refusals,
        "post_local_retries": loss_summary.post_local_retries,
        "reconciled_before_reply": loss_summary.reconciled_before_reply,
        "reconciled_after_reply": loss_summary.reconciled_after_reply,
        "capture_failures": loss_summary.capture_failures,
        "eager_missing_effect": eager_missing,
        "refusal_controls": control_summary.controls,
        "capacity_limit": control_summary.capacity_limit,
        "capacity_refusals": control_summary.capacity_refusals,
        "consumer_acknowledged": main_tip.terminal.consumer_acknowledged,
    });
    let structural_text = serde_json::to_string(&structural).unwrap();
    assert_eq!(sha256_hex(structural_text.as_bytes()), STRUCTURAL_SHA256);
    println!("\nQOREDB_LIFELINE {structural_text}");
    let detail = json!({
        "schema": "qoredb-labs/lifeline/detail/v1",
        "base_package_sha256": binding.package_sha256,
        "base_package_physical_bytes": binding.package_physical_bytes,
        "terminal_encoded_bytes": main_tip.terminal.encoded_bytes,
        "inventory_sha256": main_tip.terminal.inventory_sha256,
        "feed_sha256": main_tip.terminal.feed_sha256,
        "tip_sha256": sha256_hex(&tip_bytes(&main_tip)?),
    });
    println!(
        "QOREDB_LIFELINE_DETAIL {}",
        serde_json::to_string(&detail).unwrap()
    );
    Ok(())
}
