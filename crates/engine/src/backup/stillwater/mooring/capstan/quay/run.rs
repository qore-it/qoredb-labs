use super::super::super::{BAD, CACHE, LANE, LIMIT, Reply, compare_replies, digest, ensure};
use super::super::{Pair, SLOTS};
use super::setup::{
    committed_through, create_private_root, largest_readable, small_base, target_request,
};
use super::{
    CHILD_EXIT, Mode, PLAN, WireReply, check_private_root, child, controls, encode_reply,
    read_selection,
};
use crate::backup::{BackupOptions, restore, verify};
use crate::{Cut, PageLimits, Result, Store, TransactionStatus};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;

#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    mode: Mode,
    target: u64,
}

const CASES: [Case; 10] = [
    Case {
        name: "before_commit_25",
        mode: Mode::BeforeCommit,
        target: 25,
    },
    Case {
        name: "after_commit_25",
        mode: Mode::AfterCommit,
        target: 25,
    },
    Case {
        name: "body_only_25",
        mode: Mode::BodyOnly,
        target: 25,
    },
    Case {
        name: "witness_only_25",
        mode: Mode::WitnessOnly,
        target: 25,
    },
    Case {
        name: "complete_unselected_25",
        mode: Mode::BothUnselected,
        target: 25,
    },
    Case {
        name: "selected_no_reply_25",
        mode: Mode::SelectedNoReply,
        target: 25,
    },
    Case {
        name: "after_reply_25",
        mode: Mode::AfterReply,
        target: 25,
    },
    Case {
        name: "complete_unselected_26",
        mode: Mode::BothUnselected,
        target: 26,
    },
    Case {
        name: "selected_no_reply_26",
        mode: Mode::SelectedNoReply,
        target: 26,
    },
    Case {
        name: "pending_after_reply_29",
        mode: Mode::AfterReply,
        target: 29,
    },
];

pub(super) struct Outcome {
    pub structural: String,
    pub detail: String,
}

pub(super) fn exercise(root: &Path) -> Result<Outcome> {
    let protocol_sha = digest(PLAN);
    ensure(protocol_sha == super::PROTOCOL_SHA256, BAD)?;
    let mut rows: Vec<Value> = Vec::new();
    let mut case_digests: Vec<Value> = Vec::new();
    let (mut old_total, mut retried_total, mut appended_polls, mut new_total) =
        (0u64, 0u64, 0u64, 0u64);
    let (mut acks, mut visible_count, mut largest_diff, mut max_debt) = (0u64, 0u64, 0u64, 0u64);
    let (mut source_outcome_count, mut primaries_removed, mut restores) = (0u64, 0u64, 0u64);
    let (mut selection_last_bytes, mut selected_payload_bytes, mut base_bytes) = (0u64, 0u64, 0u64);
    let mut pending_replayed = 0u64;
    let mut selected_25: Option<(u64, u64)> = None;
    let mut selected_26: Option<(u64, u64)> = None;
    let mut last_base_sha = String::new();
    for case in CASES {
        let dir = root.join(case.name);
        ensure(!dir.exists(), BAD)?;
        create_private_root(&dir)?;
        let base = small_base(&dir)?;
        last_base_sha = base.sha256.clone();
        let run = child::run_case(&dir, case.mode, case.target, &base.sha256, base.store.head)?;
        ensure(run.code == CHILD_EXIT, BAD)?;
        check_private_root(&dir)?;
        let source_path = dir.join("source");
        let source_db = Store::open(&source_path, CACHE)?;
        let source_info = source_db.info()?;
        let source_outcome = source_db
            .outcome(&format!("mooring/{}", case.target))?
            .is_some();
        let source_status = source_db.subscriber(LANE)?.status()?;
        drop(source_db);
        let expected_outcome = case.mode != Mode::BeforeCommit && case.target % 8 != 5;
        ensure(source_outcome == expected_outcome, BAD)?;
        source_outcome_count += u64::from(source_outcome);
        let through = if case.mode == Mode::BeforeCommit {
            case.target - 1
        } else {
            case.target
        };
        ensure(
            source_info.store_id == base.store.store_id
                && source_info.head == base.store.head + committed_through(through),
            BAD,
        )?;
        check_private_root(&dir)?;
        fs::remove_dir_all(&source_path)?;
        primaries_removed += 1;
        ensure(!source_path.exists() && dir.join("protected").is_dir(), BAD)?;
        let package = dir.join("protected");
        ensure(verify(&package, BackupOptions::default())? == base, BAD)?;
        let (selection_bytes, selected) = read_selection(&dir)?;
        ensure(selected.base == base.sha256, BAD)?;
        let expected_selected_n = if case.mode.retains() {
            case.target
        } else {
            case.target - 1
        };
        ensure(selected.n == expected_selected_n && selected.n > 0, BAD)?;
        let pair = Pair::open(&dir, false)?;
        ensure(pair.marker.read(selected.n)? == selection_bytes, BAD)?;
        let raw = pair.fetch(&selected)?;
        ensure(digest(&raw) == selected.hash, BAD)?;
        let selected_len = raw.len() as u64;
        let largest = largest_readable(&pair, &base.sha256)?.ok_or(BAD)?;
        let visible = largest != selected;
        if case.mode == Mode::BothUnselected {
            ensure(visible && largest.n == case.target, BAD)?;
            visible_count += 1;
            largest_diff += 1;
        } else {
            ensure(!visible && largest == selected, BAD)?;
        }
        drop(pair);
        let (index, debt) = Pair::recover(&dir, &base.sha256, &selected)?;
        ensure(index.cursor == selected, BAD)?;
        let expected_debt = if case.mode.retains() { 2 } else { 1 };
        ensure(debt == expected_debt && debt <= LIMIT, BAD)?;
        max_debt = max_debt.max(debt);
        let fresh = dir.join("recovered");
        ensure(!fresh.exists(), BAD)?;
        let copy = restore(&package, &fresh, BackupOptions::default())?;
        ensure(copy == base, BAD)?;
        restores += 1;
        let written = index.materialize(&fresh)?;
        ensure(written == index.rows && written > 0, BAD)?;
        drop(index);
        let mut rec = Store::open(&fresh, CACHE)?;
        ensure(rec.info()?.store_id == base.store.store_id, BAD)?;
        let selected_head = base.store.head + committed_through(selected.n);
        ensure(rec.info()?.head == selected_head, BAD)?;
        let old = run.old;
        let missing = case.mode != Mode::AfterReply;
        let expected_old = if missing {
            case.target - 1
        } else {
            case.target
        };
        ensure(old.len() as u64 == expected_old, BAD)?;
        old_total += old.len() as u64;
        let mut full = Vec::with_capacity(old.len() + 2);
        let mut new_lines = Vec::with_capacity(old.len() + 2);
        for line in &old {
            full.push(WireReply::decode(line)?.into_reply());
            new_lines.push(line.clone());
        }
        let mut retried = 0u64;
        if missing {
            let request = target_request(case.target)?;
            let expected_status = match case.target % 8 {
                0 | 2 => TransactionStatus::ReadOnly,
                _ => TransactionStatus::Committed,
            };
            let existing = rec.outcome(&request.request_id)?;
            ensure(existing.is_some() == case.mode.retains(), BAD)?;
            // Reconstruct the original client pin from the fixed schedule,
            // never from a potentially incomplete restored registry.
            let cut = Cut {
                store_id: base.store.store_id,
                sequence: base.store.head + committed_through(case.target - 1),
            };
            let outcome = match existing {
                Some(prior) => {
                    ensure(
                        prior.store_id == cut.store_id && prior.base == Some(cut.sequence),
                        BAD,
                    )?;
                    let before = rec.info()?;
                    let outcome = rec.transact(cut, &request)?;
                    ensure(outcome == prior, BAD)?;
                    let again = rec.transact(cut, &request)?;
                    ensure(again == prior && rec.info()? == before, BAD)?;
                    outcome
                }
                None => {
                    let before = rec.info()?;
                    let outcome = rec.transact(cut, &request)?;
                    ensure(
                        rec.outcome(&request.request_id)?.as_ref() == Some(&outcome),
                        BAD,
                    )?;
                    let after_first = rec.info()?;
                    let again = rec.transact(cut, &request)?;
                    ensure(again == outcome && rec.info()? == after_first, BAD)?;
                    if expected_status == TransactionStatus::Committed {
                        ensure(
                            after_first.head == before.head + 1
                                && after_first.events == before.events + 2,
                            BAD,
                        )?;
                    } else {
                        ensure(
                            after_first.head == before.head && after_first.events == before.events,
                            BAD,
                        )?;
                    }
                    outcome
                }
            };
            ensure(
                outcome.store_id == base.store.store_id
                    && outcome.base == Some(cut.sequence)
                    && outcome.status == expected_status
                    && outcome.events
                        == if expected_status == TransactionStatus::Committed {
                            2
                        } else {
                            0
                        }
                    && outcome.sequence
                        == if expected_status == TransactionStatus::Committed {
                            Some(cut.sequence + 1)
                        } else {
                            None
                        },
                BAD,
            )?;
            let reply = Reply::Decision(cut, request, outcome);
            let line = encode_reply(&reply)?;
            full.push(reply);
            new_lines.push(line);
            retried += 1;
            retried_total += 1;
        }
        let status_replay = rec.subscriber(LANE)?.status()?;
        if case.mode.retains() {
            ensure(status_replay == source_status, BAD)?;
        }
        let delivery = rec.subscriber(LANE)?.poll(PageLimits::default())?;
        ensure(delivery.token.is_some(), BAD)?;
        let reply = Reply::Offered(delivery);
        let poll_line = encode_reply(&reply)?;
        if case.name == "pending_after_reply_29" {
            ensure(old.last() == Some(&poll_line), BAD)?;
            pending_replayed += 1;
        }
        full.push(reply);
        new_lines.push(poll_line.clone());
        appended_polls += 1;
        ensure(new_lines[..old.len()] == old[..], BAD)?;
        ensure(new_lines.last() == Some(&poll_line), BAD)?;
        new_total += new_lines.len() as u64;
        acks += full
            .iter()
            .filter(|r| matches!(r, Reply::Acknowledged(_)))
            .count() as u64;
        compare_replies(&mut rec, base.store, &full)?;
        let (mut expected_head, mut expected_events) = (base.store.head, base.store.events);
        for reply in &full {
            if let Reply::Decision(_, _, outcome) = reply
                && outcome.sequence.is_some()
            {
                expected_head += 1;
                expected_events += outcome.events as u64;
            }
        }
        let final_info = rec.info()?;
        ensure(
            final_info.head == expected_head && final_info.events == expected_events,
            BAD,
        )?;
        let final_status = rec.subscriber(LANE)?.status()?;
        ensure(final_status.acknowledged == status_replay.acknowledged, BAD)?;
        if case.mode == Mode::BeforeCommit {
            ensure(
                final_info.head == source_info.head + 1
                    && final_info.events == source_info.events + 2,
                BAD,
            )?;
        } else {
            ensure(final_info == source_info, BAD)?;
        }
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
        if case.name == "selected_no_reply_25" {
            selected_25 = Some((selected.n, final_info.head));
        }
        if case.name == "selected_no_reply_26" {
            selected_26 = Some((selected.n, final_info.head));
        }
        base_bytes += base.physical_bytes;
        selection_last_bytes += selection_bytes.len() as u64;
        selected_payload_bytes += selected_len;
        case_digests.push(json!({
            "name":case.name,
            "base_sha256":base.sha256,
            "selection_sha256":digest(&selection_bytes),
            "selected_payload_sha256":selected.hash
        }));
        rows.push(json!({
            "name":case.name,"mode":case.mode.as_str(),"target":case.target,
            "exit_code":run.code,"old_replies":old.len(),
            "retried_replies":retried,"new_replies":new_lines.len(),
            "selection_n":selected.n,"largest_readable_n":largest.n,
            "visible_before_selected":visible,"debt":debt,
            "source_outcome_present":source_outcome,
            "source_head":source_info.head,"source_events":source_info.events,
            "recovered_head":final_info.head,"recovered_events":final_info.events,
            "selection_bytes":selection_bytes.len(),
            "selected_payload_bytes":selected_len,
            "base_physical_bytes":base.physical_bytes,
            "acknowledged":status_replay.acknowledged,
            "pending_through":status_replay.pending_through
        }));
    }
    let (n25, h25) = selected_25.ok_or(BAD)?;
    let (n26, h26) = selected_26.ok_or(BAD)?;
    ensure(n25 == 25 && n26 == 26 && h25 == h26, BAD)?;
    let last = CASES[CASES.len() - 1];
    let ctrl = controls::run(&root.join(last.name), &last_base_sha)?;
    let (positions, selection_times, slot_writes, slot_readbacks) = {
        let (mut pos, mut sel, mut wr, mut rd) = (0u64, 0u64, 0u64, 0u64);
        for c in CASES {
            pos += c.target;
            let normal = c.target - 1;
            wr += normal * 2;
            rd += normal * 2;
            sel += 1 + normal;
            if c.mode.retains() {
                sel += 1;
                wr += 2;
                rd += 2;
            } else {
                match c.mode {
                    Mode::BodyOnly | Mode::WitnessOnly => {
                        wr += 1;
                        rd += 1;
                    }
                    Mode::BothUnselected => {
                        wr += 2;
                        rd += 2;
                    }
                    Mode::BeforeCommit | Mode::AfterCommit => {}
                    Mode::SelectedNoReply | Mode::AfterReply => unreachable!(),
                }
            }
        }
        (pos, sel, wr, rd)
    };
    let selection_dir_syncs = selection_times + CASES.len() as u64;
    ensure(
        positions == 256
            && old_total == 248
            && retried_total == 8
            && appended_polls == 10
            && new_total == 266
            && acks == 30
            && visible_count == 2
            && largest_diff == 2
            && max_debt == 2
            && source_outcome_count == 8
            && primaries_removed == 10
            && restores == 10
            && selection_times == 260
            && selection_dir_syncs == 270
            && slot_writes == 506
            && slot_readbacks == 506
            && pending_replayed == 1,
        BAD,
    )?;
    let structural = json!({
        "schema":"qoredb-labs/quay/v1",
        "protocol_sha256":protocol_sha,
        "synthetic":true,"hardware_timing":false,"promotion":false,
        "qualification_evidence":false,"deployment_authorized":false,
        "slots":SLOTS,"limit":LIMIT,"slot_wraps":2,
        "cases":CASES.len(),"positions":positions,"real_exits":CASES.len(),
        "old_replies":old_total,"retried_replies":retried_total,
        "new_replies":new_total,"appended_polls":appended_polls,
        "acks":acks,"fabricated_acks":0,
        "visible_before_selected":visible_count,"largest_differs":largest_diff,
        "max_unmerged":max_debt,"ninth_refused":ctrl.ninth,
        "same_head_25_26":true,"pending_replayed":pending_replayed,
        "source_local_commits":source_outcome_count,
        "selection_file_syncs":selection_times,
        "selection_dir_syncs":selection_dir_syncs,
        "selection_renames":selection_times,
        "selection_readbacks":selection_times,
        "slot_writes":slot_writes,"slot_readbacks":slot_readbacks,
        "restores":restores,"primaries_removed":primaries_removed,
        "damaged_slot_refusals":ctrl.damaged_slot,
        "stale_authority_refusals":ctrl.stale,
        "missing_authority_refusals":ctrl.missing,
        "wrong_base_refusals":ctrl.wrong_base,
        "destination_refusals":ctrl.destination,
        "second_store_refusals":ctrl.second_store,
        "controls_unchanged":ctrl.unchanged
    });
    let detail = json!({
        "schema":"qoredb-labs/quay/detail/v1",
        "costs":{
            "base_physical_bytes_total":base_bytes,
            "restored_copy_bytes_total":base_bytes,
            "selection_last_bytes_total":selection_last_bytes,
            "selected_payload_bytes_total":selected_payload_bytes,
            "selection_file_syncs":selection_times,
            "selection_dir_syncs":selection_dir_syncs,
            "slot_writes":slot_writes,
            "slot_readbacks":slot_readbacks
        },
        "digests":{
            "protocol_sha256":protocol_sha,
            "cases":case_digests
        },
        "cases":rows
    });
    Ok(Outcome {
        structural: serde_json::to_string(&structural).map_err(|_| BAD)?,
        detail: serde_json::to_string(&detail).map_err(|_| BAD)?,
    })
}
