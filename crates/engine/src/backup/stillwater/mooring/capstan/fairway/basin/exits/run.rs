use super::child::Stage;
use super::retry::{retry_ack, retry_decisions, retry_poll};
use super::setup::{
    FOLDS, check_no_slots, expected_head_events, expected_status, final_group, group_index,
    is_decision, request_for, seed_base,
};
use super::*;
use crate::backup::stillwater::mooring::capstan::quay::WireReply;
use crate::backup::{BackupOptions, Report, restore, verify};
use crate::{Delivery, PageLimits, Result, Store, TransactionOutcome};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    stage: Stage,
    target: u64,
}

const CASES: [Case; 10] = [
    Case {
        name: "before_rename_17_18",
        stage: Stage::BeforeRename,
        target: 18,
    },
    Case {
        name: "after_rename_17_18",
        stage: Stage::AfterRename,
        target: 18,
    },
    Case {
        name: "after_checked_17_18",
        stage: Stage::AfterChecked,
        target: 18,
    },
    Case {
        name: "after_reply_17_18",
        stage: Stage::AfterReply,
        target: 18,
    },
    Case {
        name: "before_rename_19_20",
        stage: Stage::BeforeRename,
        target: 20,
    },
    Case {
        name: "before_rename_22_23",
        stage: Stage::BeforeRename,
        target: 23,
    },
    Case {
        name: "after_checked_22_23",
        stage: Stage::AfterChecked,
        target: 23,
    },
    Case {
        name: "before_rename_24",
        stage: Stage::BeforeRename,
        target: 24,
    },
    Case {
        name: "after_checked_24",
        stage: Stage::AfterChecked,
        target: 24,
    },
    Case {
        name: "after_reply_24",
        stage: Stage::AfterReply,
        target: 24,
    },
];

struct Oracle {
    info: crate::StoreInfo,
    status: crate::SubscriptionStatus,
    outcomes: Vec<(u64, TransactionOutcome)>,
    delivery: Option<Delivery>,
}

fn inspect_source(dir: &Path, base: &Report, group: &[u64], target: u64) -> Result<Oracle> {
    let source_path = dir.join("source");
    let source = Store::open(&source_path, CACHE)?;
    let info = source.info()?;
    let status = source.subscriber(LANE)?.status()?;
    let (head, events) = expected_head_events(base.store.head, base.store.events, target);
    ensure(
        info.store_id == base.store.store_id && info.head == head && info.events == events,
        BAD,
    )?;
    let (acknowledged, pending) = expected_status(base.store.head, target)?;
    ensure(
        status.acknowledged == acknowledged && status.pending_through == pending,
        BAD,
    )?;
    let mut outcomes = Vec::new();
    for &n in group {
        if is_decision(n) {
            let request = request_for(n)?;
            let outcome = source.outcome(&request.request_id)?.ok_or(BAD)?;
            outcomes.push((n, outcome));
        }
    }
    let delivery = if group.contains(&LAST) {
        ensure(status.pending_through.is_some(), BAD)?;
        Some(source.subscriber(LANE)?.poll(PageLimits::default())?)
    } else {
        None
    };
    drop(source);
    fs::remove_dir_all(&source_path)?;
    ensure(!source_path.exists(), BAD)?;
    Ok(Oracle {
        info,
        status,
        outcomes,
        delivery,
    })
}

fn check_visibility(stage: Stage, target: u64, group: &[u64], old: &[Reply]) -> Result<()> {
    let expected = if stage == Stage::AfterReply {
        target
    } else {
        group[0] - 1
    };
    ensure(old.len() as u64 == expected, BAD)?;
    for &n in group {
        if is_decision(n) {
            let id = format!("mooring/{n}");
            let present = old.iter().any(
                |reply| matches!(reply, Reply::Decision(_, request, _) if request.request_id == id),
            );
            ensure(present == (stage == Stage::AfterReply), BAD)?;
        }
    }
    if stage == Stage::AfterReply {
        let tail = &old[old.len() - group.len()..];
        for (&n, reply) in group.iter().zip(tail) {
            if is_decision(n) {
                let id = format!("mooring/{n}");
                match reply {
                    Reply::Decision(_, request, _) => ensure(request.request_id == id, BAD)?,
                    _ => return Err(BAD),
                }
            } else if n == LAST {
                ensure(matches!(reply, Reply::Offered(_)), BAD)?;
            } else {
                return Err(BAD);
            }
        }
    }
    Ok(())
}

fn exercise_case(root: &Path, case: Case, tally: &mut Tally) -> Result<()> {
    let dir = root.join(case.name);
    ensure(!dir.exists(), BAD)?;
    create_private_root(&dir)?;
    let base = seed_base(&dir)?;
    let run = super::child::run_case(&dir, case.stage, case.target, &base.sha256, base.store.head)?;
    tally.child_exit_code = run.code;
    check_private_root(&dir)?;
    ensure(check_no_slots(&dir)? == 0, BAD)?;
    let group = final_group(case.target)?;
    let fold = FOLDS[group_index(case.target)?];
    let old_replies: Vec<Reply> = run
        .old
        .iter()
        .map(|line| WireReply::decode(line).map(WireReply::into_reply))
        .collect::<Result<_>>()?;
    check_visibility(case.stage, case.target, group, &old_replies)?;
    tally.old_replies += old_replies.len() as u64;
    let Oracle {
        info: source_info,
        status: source_status,
        outcomes: source_outcomes,
        delivery: source_delivery,
    } = inspect_source(&dir, &base, group, case.target)?;
    tally.primaries_removed += 1;
    let protected = dir.join("protected");
    ensure(verify(&protected, BackupOptions::default())? == base, BAD)?;
    let restored = dir.join("recovered");
    ensure(!restored.exists(), BAD)?;
    ensure(
        restore(&protected, &restored, BackupOptions::default())? == base,
        BAD,
    )?;
    tally.restores += 1;

    let mut index = Overlay::open(&dir.join("index"))?;
    let window = Window::read(&dir.join("basin"))?;
    ensure(
        index.cursor.n == fold && index.cursor.base == base.sha256,
        BAD,
    )?;
    let sel_n = window.selected.tip.n;
    let expected_sel = if case.stage == Stage::BeforeRename {
        group[0] - 1
    } else {
        case.target
    };
    ensure(
        sel_n == expected_sel && window.selected.tip.base == base.sha256,
        BAD,
    )?;
    let selected_group = window
        .images
        .iter()
        .filter(|image| group.contains(&image.tip.n))
        .count() as u64;
    let expected_selected = if sel_n == case.target {
        group.len() as u64
    } else {
        0
    };
    if selected_group != expected_selected {
        tally.half_groups += 1;
    }
    ensure(selected_group == expected_selected, BAD)?;
    let carried = window
        .images
        .iter()
        .filter(|image| image.tip.n > index.cursor.n && image.tip.n < group[0])
        .count() as u64;
    ensure(carried == 2, BAD)?;
    tally.carried += carried;
    let debt = sel_n.checked_sub(fold).ok_or(BAD)?;
    let replayed = window.apply(&mut index)?;
    ensure(replayed == debt && index.cursor == window.selected.tip, BAD)?;
    tally.replayed += replayed;
    tally.max_unmerged = tally.max_unmerged.max(debt);
    if sel_n == case.target {
        tally.new_cases += 1;
    } else {
        tally.old_cases += 1;
    }
    let written = index.materialize(&restored)?;
    ensure(written == index.rows && written > 0, BAD)?;
    drop(index);

    let mut rec = Store::open(&restored, CACHE)?;
    ensure(rec.info()?.store_id == base.store.store_id, BAD)?;
    let (head, events) = expected_head_events(base.store.head, base.store.events, sel_n);
    ensure(
        rec.info()?.head == head && rec.info()?.events == events,
        BAD,
    )?;
    let (acknowledged, pending) = expected_status(base.store.head, sel_n)?;
    let status = rec.subscriber(LANE)?.status()?;
    ensure(
        status.acknowledged == acknowledged && status.pending_through == pending,
        BAD,
    )?;

    let mut full = old_replies;
    let missing = case.stage != Stage::AfterReply;
    for &n in group {
        let selected = sel_n >= n;
        if is_decision(n) {
            let (_, source_outcome) = source_outcomes
                .iter()
                .find(|(slot, _)| *slot == n)
                .ok_or(BAD)?;
            retry_decisions(
                &mut rec,
                selected,
                n,
                source_outcome,
                base.store,
                &mut full,
                tally,
            )?;
        } else if n == LAST {
            let expected = source_delivery.as_ref().ok_or(BAD)?;
            retry_poll(
                &mut rec,
                selected,
                missing,
                expected,
                &source_status,
                &mut full,
                tally,
            )?;
        } else {
            retry_ack(
                &mut rec,
                selected,
                missing,
                &source_status,
                &mut full,
                tally,
            )?;
        }
    }
    ensure(rec.info()? == source_info, BAD)?;
    ensure(rec.subscriber(LANE)?.status()? == source_status, BAD)?;
    let ends_poll = group.last() == Some(&LAST);
    if !ends_poll {
        let delivery = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(delivery.token.is_some(), BAD)?;
        full.push(Reply::Offered(delivery));
        tally.appended_polls += 1;
    }
    tally.acks += full
        .iter()
        .filter(|reply| matches!(reply, Reply::Acknowledged(_)))
        .count() as u64;
    tally.new_replies += full.len() as u64;
    tally.positions += case.target;
    let final_info = rec.info()?;
    ensure(final_info == source_info, BAD)?;
    let final_status = rec.subscriber(LANE)?.status()?;
    ensure(final_status.acknowledged == source_status.acknowledged, BAD)?;
    if ends_poll {
        ensure(
            final_status.pending_through == source_status.pending_through,
            BAD,
        )?;
    } else {
        ensure(final_status.pending_through == Some(final_info.head), BAD)?;
    }
    compare_replies(&mut rec, base.store, &full)?;
    let cut = rec.pin(None)?;
    let audit = rec.audit_page(
        cut,
        base.store.head,
        PageLimits {
            rows: 256,
            ..Default::default()
        },
    )?;
    ensure(
        audit.next.is_none() && audit.events as u64 == final_info.events - base.store.events,
        BAD,
    )?;
    Ok(())
}

pub(super) fn exercise(root: &Path) -> Result<String> {
    let protocol_sha = digest(PLAN);
    let mut tally = Tally::default();
    for case in CASES {
        exercise_case(root, case, &mut tally)?;
    }
    let refusals = super::controls::run(root)?;
    tally.primaries_removed += refusals.primaries_removed;
    let mut structural = json!({
        "schema":"qoredb-labs/basin-exit/v1",
        "protocol_sha256":protocol_sha,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "cases":CASES.len(),"positions":tally.positions,
        "real_exits":CASES.len(),"exit_code":tally.child_exit_code,
        "old_replies":tally.old_replies,"retried_replies":tally.retried,
        "new_replies":tally.new_replies,"double_retries":tally.double_retries
    });
    let middle = json!({
        "selected_outcomes":tally.selected_outcomes,
        "missing_outcomes":tally.missing_outcomes,
        "acks":tally.acks,"ack_retries":tally.ack_retries,
        "pending_replayed":tally.pending_replayed,
        "pending_recreated":tally.pending_recreated,
        "delivery_tokens_preserved":tally.tokens_preserved,
        "appended_polls":tally.appended_polls,
        "carried_forward":tally.carried,
        "min_prior_unmerged":2,"max_unmerged":tally.max_unmerged,
        "replayed":tally.replayed,
        "old_selection_cases":tally.old_cases,
        "new_selection_cases":tally.new_cases
    });
    let tail = json!({
        "half_groups_selected":tally.half_groups,
        "local_slots_used":false,
        "primary_removed":tally.primaries_removed,
        "restores":tally.restores,
        "damaged_refusals":refusals.damaged,
        "missing_refusals":refusals.missing,
        "disconnected_refusals":refusals.disconnected,
        "stale_refusals":refusals.stale,
        "concurrent_refusals":refusals.concurrent,
        "wrong_anchor_refusals":refusals.wrong_anchor,
        "ninth_refusals":refusals.ninth,
        "failed_publication_preserved":refusals.failed_publication,
        "controls_unchanged":refusals.unchanged,
        "reply_prefix_separate":true
    });
    let object = structural.as_object_mut().ok_or(BAD)?;
    object.extend(middle.as_object().ok_or(BAD)?.clone());
    object.extend(tail.as_object().ok_or(BAD)?.clone());
    serde_json::to_string(&structural).map_err(|_| BAD)
}
