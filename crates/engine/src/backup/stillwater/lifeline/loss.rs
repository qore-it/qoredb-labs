use super::super::CACHE;
use super::base::{BaseFixture, assert_inactive, delete_source, refusal_error, restored_source};
use super::fixture::{full_feed, put, request};
use super::owner::{Fault, Gate, ReplyResult, Stop};
use super::replay::recover;
use super::wire::{RECORDS_FILE, Refusal};
use crate::{Result, Store, TransactionStatus};
use std::fs;
use std::path::Path;

#[derive(Default, Debug)]
pub struct LossSummary {
    pub cases: usize,
    pub lost_tip_refusals: usize,
    pub post_local_retries: usize,
    pub reconciled_before_reply: usize,
    pub reconciled_after_reply: usize,
    pub capture_failures: usize,
}

pub fn run_loss_cases(root: &Path, base: &BaseFixture) -> Result<LossSummary> {
    let mut summary = LossSummary::default();
    let cases = [
        ("before-commit", Fault::BeforeCommit),
        ("after-local", Fault::AfterLocalCommitBeforeTail),
        ("after-record", Fault::AfterRecordBeforeTip),
        (
            "after-protected",
            Fault::AfterProtectedPublicationBeforeReply,
        ),
        ("after-reply", Fault::AfterReply),
        ("capture-failure", Fault::CaptureFailure),
    ];
    for (name, fault) in cases {
        let source_path = root.join(format!("{name}-source"));
        let mut store = restored_source(base, &source_path)?;
        let suffix_dir = root.join(format!("{name}-suffix"));
        let mut gate = Gate::new(&suffix_dir, "ledger")?;
        gate.finalize_base(&store, base.binding.clone())?;
        let cut = store.pin(None)?;
        let id = format!("{name}-write");
        let req = request(&id, vec![put("late", "durable value", 10)]);
        if fault == Fault::CaptureFailure {
            // Force a real append failure even if the test runner has elevated privileges.
            fs::create_dir(gate.sink.dir.join(RECORDS_FILE))?;
        }
        let attempt = gate.decision(&mut store, cut, req.clone(), fault)?;
        match fault {
            Fault::BeforeCommit => {
                assert_eq!(attempt.stop, Some(Stop::BeforeCommit));
                assert!(
                    !attempt.local_committed && !attempt.record_written && !attempt.tip_written
                );
                assert!(attempt.reply.is_none());
            }
            Fault::AfterLocalCommitBeforeTail => {
                assert_eq!(attempt.stop, Some(Stop::PostLocalPreTail));
                assert!(attempt.local_committed);
                assert!(!attempt.record_written && !attempt.tip_written);
                assert!(attempt.reply.is_none());
            }
            Fault::AfterRecordBeforeTip => {
                assert_eq!(attempt.stop, Some(Stop::TailRecordedBeforeTip));
                assert!(attempt.local_committed && attempt.record_written);
                assert!(!attempt.tip_written && attempt.reply.is_none());
            }
            Fault::AfterProtectedPublicationBeforeReply => {
                assert_eq!(
                    attempt.stop,
                    Some(Stop::AfterProtectedPublicationBeforeReply)
                );
                assert!(attempt.local_committed && attempt.record_written && attempt.tip_written);
                assert!(attempt.reply.is_none());
            }
            Fault::AfterReply => {
                assert_eq!(attempt.stop, Some(Stop::AfterReply));
                assert!(attempt.local_committed && attempt.record_written && attempt.tip_written);
                let reply = attempt.reply.as_ref().expect("protected reply");
                assert!(matches!(
                    &reply.result,
                    ReplyResult::Decision(outcome) if outcome.status == TransactionStatus::Committed
                ));
            }
            Fault::CaptureFailure => {
                assert_eq!(attempt.stop, Some(Stop::CaptureFailed));
                assert!(attempt.local_committed);
                assert!(!attempt.record_written && !attempt.tip_written);
                assert!(attempt.reply.is_none());
                assert_eq!(gate.capture_failures, 1);
                fs::remove_dir(gate.sink.dir.join(RECORDS_FILE))?;
                let later = request("cannot-skip", vec![]);
                assert!(matches!(
                    gate.decision(&mut store, cut, later, Fault::None),
                    Err(crate::Error::NeedsRecovery)
                ));
                assert!(store.outcome("cannot-skip")?.is_none());
                assert!(gate.release_deferred().is_err());
            }
            Fault::None => unreachable!(),
        }
        let source_outcome = store.outcome(&id)?;
        if fault == Fault::BeforeCommit {
            assert!(source_outcome.is_none());
        } else {
            assert!(source_outcome.is_some());
        }
        drop(gate);
        delete_source(store, &source_path)?;
        let destination = root.join(format!("{name}-recovered"));
        match fault {
            Fault::BeforeCommit | Fault::AfterLocalCommitBeforeTail | Fault::CaptureFailure => {
                let (_stats, tip) = recover(
                    &base.package,
                    &base.report,
                    &suffix_dir,
                    &base.binding,
                    &destination,
                    None,
                )
                .map_err(refusal_error)?;
                assert_eq!(tip.terminal.terminal_info, base.binding.info);
                let mut recovered = Store::open(&destination, CACHE)?;
                assert_eq!(recovered.info()?, base.binding.info);
                assert!(recovered.outcome(&id)?.is_none());
                if fault == Fault::AfterLocalCommitBeforeTail {
                    let before = recovered.info()?;
                    let retry = recovered.transact(cut, &req)?;
                    assert_eq!(retry.status, TransactionStatus::Committed);
                    assert!(recovered.outcome(&id)?.is_some());
                    assert_eq!(recovered.info()?.head, before.head + 1);
                    summary.post_local_retries += 1;
                }
                if fault == Fault::CaptureFailure {
                    summary.capture_failures += 1;
                }
            }
            Fault::AfterRecordBeforeTip => {
                let refusal = recover(
                    &base.package,
                    &base.report,
                    &suffix_dir,
                    &base.binding,
                    &destination,
                    None,
                )
                .unwrap_err();
                assert_eq!(refusal, Refusal::LostTip);
                assert_inactive(root, &destination);
                summary.lost_tip_refusals += 1;
            }
            Fault::AfterProtectedPublicationBeforeReply | Fault::AfterReply => {
                let (stats, _tip) = recover(
                    &base.package,
                    &base.report,
                    &suffix_dir,
                    &base.binding,
                    &destination,
                    None,
                )
                .map_err(refusal_error)?;
                assert_eq!(stats.checked, 1);
                let mut recovered = Store::open(&destination, CACHE)?;
                let expected = source_outcome.clone().expect("committed decision");
                assert_eq!(recovered.outcome(&id)?, Some(expected.clone()));
                let before_info = recovered.info()?;
                let before_feed = full_feed(&recovered);
                let retry = recovered.transact(cut, &req)?;
                assert_eq!(retry, expected);
                assert_eq!(recovered.info()?, before_info);
                assert_eq!(full_feed(&recovered), before_feed);
                if fault == Fault::AfterReply {
                    summary.reconciled_after_reply += 1;
                } else {
                    summary.reconciled_before_reply += 1;
                }
            }
            Fault::None => unreachable!(),
        }
        summary.cases += 1;
    }
    Ok(summary)
}

pub fn run_eager_loss(root: &Path, base: &BaseFixture) -> Result<usize> {
    let source_path = root.join("eager-source");
    let mut store = restored_source(base, &source_path)?;
    let suffix_dir = root.join("eager-suffix");
    let mut gate = Gate::new(&suffix_dir, "ledger")?;
    gate.finalize_base(&store, base.binding.clone())?;
    let cut = store.pin(None)?;
    let id = "eager-write";
    let req = request(id, vec![put("e", "eager value", 20)]);
    let eager_reply = store.transact(cut, &req)?;
    assert_eq!(eager_reply.status, TransactionStatus::Committed);
    // Eager reply is exposed before any suffix record or checked tip exists.
    drop(gate);
    delete_source(store, &source_path)?;
    let destination = root.join("eager-recovered");
    let (_stats, tip) = recover(
        &base.package,
        &base.report,
        &suffix_dir,
        &base.binding,
        &destination,
        None,
    )
    .map_err(refusal_error)?;
    assert_eq!(tip.terminal.terminal_info, base.binding.info);
    let recovered = Store::open(&destination, CACHE)?;
    assert!(recovered.outcome(id)?.is_none());
    assert!(!full_feed(&recovered).iter().any(|t| t.request_id == id));
    Ok(1)
}
