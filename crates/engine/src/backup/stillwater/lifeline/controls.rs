use super::base::{
    BaseFixture, assert_inactive, delete_source, foreign_entry, refusal_error, restored_source,
    retip, write_suffix_dir,
};
use super::fixture::{put, request};
use super::owner::{Attempt, Fault, Gate, ReplyResult};
use super::replay::recover;
use super::wire::{
    Ack, BaseBinding, Body, Decision, Entry, Refusal, TipFile, encode_entries, intent_digest,
    load_suffix,
};
use crate::{Operation, Result, StoreInfo, TransactionOutcome, TransactionStatus};
use std::path::{Path, PathBuf};

#[derive(Default, Debug)]
pub struct ControlSummary {
    pub controls: usize,
    pub capacity_limit: usize,
    pub capacity_refusals: usize,
}

struct ControlFixture {
    dir: PathBuf,
    encoded: Vec<u8>,
    entries: Vec<Entry>,
    tip: TipFile,
    source_info: StoreInfo,
}

fn decision_reply(attempt: Attempt) -> TransactionOutcome {
    assert!(attempt.stop.is_none());
    match attempt.reply.expect("protected reply").result {
        ReplyResult::Decision(outcome) => outcome,
        ReplyResult::Ack { .. } => panic!("expected decision reply"),
    }
}

fn build_fixture(root: &Path, base: &BaseFixture) -> Result<ControlFixture> {
    let source_path = root.join("controls-source");
    let mut store = restored_source(base, &source_path)?;
    let dir = root.join("controls-suffix");
    let mut gate = Gate::new(&dir, "ledger")?;
    gate.finalize_base(&store, base.binding.clone())?;
    let cut = store.pin(None)?;
    let write = decision_reply(gate.decision(
        &mut store,
        cut,
        request(
            "ctl-write",
            vec![put("x", "late one", 10), put("y", "late two", 11)],
        ),
        Fault::None,
    )?);
    assert_eq!(write.status, TransactionStatus::Committed);
    assert_eq!(write.events, 2);
    let read_cut = store.pin(None)?;
    let read = decision_reply(gate.decision(
        &mut store,
        read_cut,
        request("ctl-read", vec![]),
        Fault::None,
    )?);
    assert_eq!(read.status, TransactionStatus::ReadOnly);
    let conflict = decision_reply(gate.decision(
        &mut store,
        cut,
        request("ctl-conflict", vec![put("z", "blocked", 12)]),
        Fault::None,
    )?);
    assert_eq!(conflict.status, TransactionStatus::Conflict);
    let ack = gate.ack(
        &mut store,
        &base.seeded.token,
        "ledger",
        base.seeded.pending_through,
        Fault::None,
    )?;
    assert!(matches!(
        ack.reply.expect("ack reply").result,
        ReplyResult::Ack {
            acknowledged: 2,
            ..
        }
    ));
    let source_info = store.info()?;
    assert_eq!(source_info.head, 3);
    assert_eq!(source_info.events, 5);
    delete_source(store, &source_path)?;
    let (encoded, entries, tip) = load_suffix(&dir, &base.binding).map_err(refusal_error)?;
    assert_eq!(entries.len(), 4);
    assert_eq!(tip.terminal.terminal_info, source_info);
    assert_eq!(tip.terminal.consumer_acknowledged, 2);
    Ok(ControlFixture {
        dir,
        encoded,
        entries,
        tip,
        source_info,
    })
}

fn variant(root: &Path, name: &str, records: &[u8], tip: Option<&TipFile>) -> Result<PathBuf> {
    let dir = root.join(name);
    write_suffix_dir(&dir, Some(records), tip)?;
    Ok(dir)
}

fn first_decision(entries: &mut [Entry]) -> &mut Decision {
    match &mut entries[0].body {
        Body::Decision(decision) => decision,
        Body::Ack(_) => panic!("expected decision"),
    }
}

fn last_ack(entries: &mut [Entry]) -> &mut Ack {
    match &mut entries.last_mut().unwrap().body {
        Body::Ack(ack) => ack,
        Body::Decision(_) => panic!("expected ack"),
    }
}

fn check(
    base: &BaseFixture,
    root: &Path,
    suffix: &Path,
    binding: &BaseBinding,
    dest_name: &str,
    expected: Refusal,
    controls: &mut usize,
) -> Result<()> {
    let dest = root.join(dest_name);
    let actual = recover(&base.package, &base.report, suffix, binding, &dest, None).unwrap_err();
    assert_eq!(actual, expected, "control {dest_name}");
    assert_inactive(root, &dest);
    *controls += 1;
    Ok(())
}

pub fn run_controls(root: &Path, base: &BaseFixture) -> Result<ControlSummary> {
    let fixture = build_fixture(root, base)?;
    let mut controls = 0usize;

    let mut wrong = base.binding.clone();
    wrong.package_sha256 = "00".repeat(32);
    check(
        base,
        root,
        &fixture.dir,
        &wrong,
        "ctl-wrong-base",
        Refusal::BaseBinding,
        &mut controls,
    )?;

    let mut wrong_tip = fixture.tip.clone();
    wrong_tip.base.package_sha256 = "11".repeat(32);
    let dir = variant(
        root,
        "ctl-tip-base-suffix",
        &fixture.encoded,
        Some(&wrong_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-tip-base",
        Refusal::BaseBinding,
        &mut controls,
    )?;

    let dest = root.join("ctl-missing-base");
    let missing = root.join("absent-base");
    let actual = recover(
        &missing,
        &base.report,
        &fixture.dir,
        &base.binding,
        &dest,
        None,
    )
    .unwrap_err();
    assert_eq!(actual, Refusal::BaseBinding);
    assert_inactive(root, &dest);
    controls += 1;

    let damaged = &fixture.encoded[..fixture.encoded.len() - 1];
    let dir = variant(root, "ctl-damaged-suffix", damaged, Some(&fixture.tip))?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-damaged",
        Refusal::Decode,
        &mut controls,
    )?;

    let body_end = fixture.encoded.len() - 1;
    let last_line_start = fixture.encoded[..body_end]
        .iter()
        .rposition(|&byte| byte == b'\n')
        .map_or(0, |index| index + 1);
    let dir = variant(
        root,
        "ctl-missing-final-suffix",
        &fixture.encoded[..last_line_start],
        Some(&fixture.tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-missing-final",
        Refusal::Inventory,
        &mut controls,
    )?;

    let mut gap = fixture.entries.clone();
    gap.remove(1);
    let gap_tip = retip(&fixture.tip, &gap);
    let gap_bytes = encode_entries(&gap);
    let dir = variant(root, "ctl-gap-suffix", &gap_bytes, Some(&gap_tip))?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-gap",
        Refusal::Gap,
        &mut controls,
    )?;

    let mut reordered = fixture.entries.clone();
    reordered.swap(0, 1);
    let reorder_tip = retip(&fixture.tip, &reordered);
    let reorder_bytes = encode_entries(&reordered);
    let dir = variant(
        root,
        "ctl-reorder-suffix",
        &reorder_bytes,
        Some(&reorder_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-reorder",
        Refusal::Reorder,
        &mut controls,
    )?;

    let mut stale_intent = fixture.entries.clone();
    first_decision(&mut stale_intent).request.mutations[0].operation = Operation::Put {
        payload: "evil one".into(),
    };
    let stale_tip = retip(&fixture.tip, &stale_intent);
    let stale_bytes = encode_entries(&stale_intent);
    let dir = variant(
        root,
        "ctl-stale-intent-suffix",
        &stale_bytes,
        Some(&stale_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-stale-intent",
        Refusal::Intent,
        &mut controls,
    )?;

    let mut recomputed = fixture.entries.clone();
    let decision = first_decision(&mut recomputed);
    decision.request.mutations[0].operation = Operation::Put {
        payload: "evil one".into(),
    };
    decision.intent = intent_digest(decision.base, &decision.request);
    let recomputed_bytes = encode_entries(&recomputed);
    let dir = variant(
        root,
        "ctl-changed-suffix",
        &recomputed_bytes,
        Some(&fixture.tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-changed",
        Refusal::Inventory,
        &mut controls,
    )?;

    let changed_tip = retip(&fixture.tip, &recomputed);
    let dir = variant(
        root,
        "ctl-rehashed-suffix",
        &recomputed_bytes,
        Some(&changed_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-rehashed",
        Refusal::FeedDigest,
        &mut controls,
    )?;

    let mut wrong_outcome = fixture.entries.clone();
    if let Body::Decision(decision) = &mut wrong_outcome[2].body {
        decision.outcome.status = TransactionStatus::Committed;
    }
    let outcome_tip = retip(&fixture.tip, &wrong_outcome);
    let outcome_bytes = encode_entries(&wrong_outcome);
    let dir = variant(
        root,
        "ctl-outcome-suffix",
        &outcome_bytes,
        Some(&outcome_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-outcome",
        Refusal::Outcome(2),
        &mut controls,
    )?;

    let mut foreign = fixture.entries.clone();
    foreign[0] = foreign_entry(root, 1)?;
    let foreign_tip = retip(&fixture.tip, &foreign);
    let foreign_bytes = encode_entries(&foreign);
    let dir = variant(
        root,
        "ctl-foreign-suffix",
        &foreign_bytes,
        Some(&foreign_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-foreign",
        Refusal::ForeignBase,
        &mut controls,
    )?;

    let mut altered_ack = fixture.entries.clone();
    last_ack(&mut altered_ack).acknowledged = 3;
    let ack_tip = retip(&fixture.tip, &altered_ack);
    let ack_bytes = encode_entries(&altered_ack);
    let dir = variant(root, "ctl-ack-suffix", &ack_bytes, Some(&ack_tip))?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-ack",
        Refusal::Consumer,
        &mut controls,
    )?;

    let mut checkpoint_tip = fixture.tip.clone();
    checkpoint_tip.terminal.consumer_acknowledged = 3;
    let dir = variant(
        root,
        "ctl-checkpoint-suffix",
        &fixture.encoded,
        Some(&checkpoint_tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-checkpoint",
        Refusal::Consumer,
        &mut controls,
    )?;

    let mut wrong_token = fixture.entries.clone();
    last_ack(&mut wrong_token).token = "00".repeat(32);
    let token_tip = retip(&fixture.tip, &wrong_token);
    let token_bytes = encode_entries(&wrong_token);
    let dir = variant(root, "ctl-token-suffix", &token_bytes, Some(&token_tip))?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-token",
        Refusal::Consumer,
        &mut controls,
    )?;

    assert_eq!(
        fixture.source_info.head,
        fixture.tip.terminal.terminal_info.head
    );
    let dir = variant(root, "ctl-lost-tip-suffix", &fixture.encoded, None)?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-lost-tip",
        Refusal::LostTip,
        &mut controls,
    )?;

    let mut tail = fixture.entries.clone();
    let mut extra = tail[1].clone();
    extra.index = 5;
    tail.push(extra);
    let tail_bytes = encode_entries(&tail);
    let dir = variant(
        root,
        "ctl-stale-tail-suffix",
        &tail_bytes,
        Some(&fixture.tip),
    )?;
    check(
        base,
        root,
        &dir,
        &base.binding,
        "ctl-stale-tail",
        Refusal::LostTip,
        &mut controls,
    )?;

    let capacity_refusals = run_capacity(root, base)?;
    Ok(ControlSummary {
        controls,
        capacity_limit: 8,
        capacity_refusals,
    })
}

fn run_capacity(root: &Path, base: &BaseFixture) -> Result<usize> {
    let source_path = root.join("cap-source");
    let mut store = restored_source(base, &source_path)?;
    let dir = root.join("cap-suffix");
    let mut gate = Gate::new(&dir, "ledger")?;
    gate.finalize_base(&store, base.binding.clone())?;
    let cut = store.pin(None)?;
    for index in 1..=8 {
        let id = format!("cap-{index}");
        let outcome =
            decision_reply(gate.decision(&mut store, cut, request(&id, vec![]), Fault::None)?);
        assert_eq!(outcome.status, TransactionStatus::ReadOnly);
    }
    assert_eq!(gate.entries.len(), 8);
    let ninth = request("cap-9", vec![]);
    let attempt = gate.decision(&mut store, cut, ninth, Fault::None)?;
    assert_eq!(attempt.stop, Some(super::owner::Stop::Capacity));
    assert!(
        !attempt.local_committed
            && !attempt.record_written
            && !attempt.tip_written
            && attempt.reply.is_none()
    );
    assert!(store.outcome("cap-9")?.is_none());
    assert_eq!(gate.entries.len(), 8);
    let (_, entries, tip) = load_suffix(&dir, &base.binding).map_err(refusal_error)?;
    assert_eq!(entries.len(), 8);
    assert_eq!(tip.terminal.record_count, 8);
    drop(gate);
    delete_source(store, &source_path)?;
    Ok(1)
}
