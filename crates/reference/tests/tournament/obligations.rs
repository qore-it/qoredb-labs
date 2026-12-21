//! Real-engine obligations recipes on fresh tasks and a dependent caller.

use std::collections::BTreeSet;

use qoredb::{
    VersionId,
    handoff::branches::{Action as BranchAction, Delivery, Document, Edit, Request, Select},
    quorum::{Answer, Command, Mode, Read, Transaction, Verdict},
};
use qoredb_goals::tournament::obligations::{FRESH, codes};
use qoredb_reference::{checked, local::Local, view};

use super::support::{
    KEYS, action_payload, build_request, check_programs, code, expected_codes, feed,
    interloper_writes, pinned_state, run_case_programs,
};

const CASES: [([u8; 4], [u8; 4], usize); 12] = [
    ([2, 0, 1, 1], [0, 1, 2, 3], 0),
    ([0, 2, 1, 2], [3, 2, 1, 0], 1),
    ([1, 2, 0, 2], [1, 3, 0, 2], 2),
    ([2, 1, 2, 0], [2, 0, 3, 1], 3),
    ([0, 1, 2, 1], [3, 0, 1, 2], 4),
    ([1, 0, 2, 2], [0, 2, 3, 1], 5),
    ([2, 2, 0, 1], [2, 3, 0, 1], 0),
    ([1, 2, 1, 0], [1, 0, 3, 2], 1),
    ([0, 2, 2, 1], [0, 3, 2, 1], 2),
    ([2, 0, 2, 1], [3, 1, 2, 0], 3),
    ([1, 1, 0, 2], [1, 2, 0, 3], 4),
    ([0, 1, 1, 2], [2, 1, 3, 0], 5),
];

pub fn fresh_suite() -> Result<(), String> {
    let recipes = codes();
    if recipes.len() != 442 {
        return Err(format!(
            "obligations normalized codes {} != 442",
            recipes.len()
        ));
    }
    let unique: BTreeSet<_> = recipes.iter().copied().collect();
    if unique.len() != recipes.len() {
        return Err("obligations recipes contain non-normalized duplicates".into());
    }
    let names: BTreeSet<_> = FRESH.iter().map(|task| task.name).collect();
    if names.len() != FRESH.len() {
        return Err("fresh obligation task names are not distinct".into());
    }
    let masks = [Some(1u8), Some(2), Some(4)];
    let mut histories = 0usize;
    let mut failures = vec![];
    for (task_index, task) in FRESH.into_iter().enumerate() {
        for case in 0..2 {
            let index = task_index * 2 + case;
            let (states, order, variant) = CASES[index];
            let loss = masks[index % masks.len()];
            histories += 1;
            if let Err(error) =
                run_case_programs(task, states, order, variant, loss, recipes.iter().copied())
            {
                failures.push(format!("{} history {case}: {error}", task.name));
            }
        }
    }
    if failures.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "{} of {histories} fresh obligation history(ies) failed:\n{}",
            failures.len(),
            failures.join("\n")
        ))
    }
}

const SEED_KEY: u8 = 125;

pub fn dependent_caller() -> Result<(), String> {
    let first = dependent_seed(4, "alpha")?;
    let second = dependent_seed(9, "beta")?;
    if first.0 == second.0 || first.1 == second.1 {
        return Err(format!(
            "distinct real replies failed to change both task and order: {first:?} vs {second:?}"
        ));
    }
    Ok(())
}

fn dependent_seed(seed_time: i64, seed_label: &str) -> Result<(&'static str, [u8; 4]), String> {
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let db = root.path().join("db");
    let mut local = Local::create(&db, [10, 20, 30])?;
    let seed_payload = format!("obligations-dependent-seed-{seed_label}-t{seed_time}");
    let seed = {
        let leader = local.service_mut();
        let mut ticket = checked(leader.begin(0, 0, 400))?;
        checked(ticket.insert(SEED_KEY, seed_time, &seed_payload))?;
        ticket
    };
    let seed_batch = checked(
        local
            .service_mut()
            .certify(Mode::Ordered, std::slice::from_ref(&seed)),
    )?;
    if seed_batch.outcomes.len() != 1
        || seed_batch.outcomes[0].verdict != Verdict::Committed
        || seed_batch.outcomes[0].receipt.sequence != 1
        || seed_batch.outcomes[0].receipt.events != 1
        || local.head().slot != 1
    {
        return Err(format!("dependent seed outcome changed: {seed_batch:?}"));
    }
    let cut = view(local.service(), 0, 0, None)?;
    let Answer::Point(reply) = checked(
        local
            .service()
            .read(0, Read::Point(cut.clone(), SEED_KEY, Select::Latest)),
    )?
    else {
        return Err("dependent seed read returned another answer".into());
    };
    if reply.view != cut || reply.key != SEED_KEY || reply.select != Select::Latest {
        return Err("dependent seed read mismatched its request".into());
    }
    let seed_doc = reply
        .document
        .ok_or("dependent seed reply had no document")?;
    if seed_doc.key != SEED_KEY
        || seed_doc.time != seed_time
        || seed_doc.id
            != (VersionId {
                transaction: 1,
                ordinal: 0,
            })
        || seed_doc.previous.is_some()
        || seed_doc.edit != Edit::Put(seed_payload)
    {
        return Err(format!("dependent seed reply changed: {seed_doc:?}"));
    }
    let prefix_feed = feed(local.service())?;
    let want_prefix = Delivery {
        branch: 0,
        position: 1,
        request: 400,
        changes: vec![seed_doc.clone()],
    };
    if prefix_feed.as_slice() != [want_prefix] {
        return Err(format!(
            "dependent prefix feed {prefix_feed:?} != [{seed_doc:?}]"
        ));
    }

    let selector = usize::from(seed_doc.key) * 31
        + seed_doc.time as usize * 17
        + seed_doc.id.transaction as usize * 13
        + usize::from(seed_doc.id.ordinal) * 7
        + prefix_feed.len();
    let task = FRESH[selector % FRESH.len()];
    let next_tx =
        (selector / FRESH.len() + usize::from(seed_doc.key) + seed_doc.id.transaction as usize) % 4;
    let variant = (selector + seed_doc.time as usize) % 6;
    let mut remaining = vec![0u8, 1, 2, 3];
    remaining.remove(next_tx);
    let shift =
        (seed_doc.id.transaction as usize + prefix_feed.len() + usize::from(seed_doc.id.ordinal))
            % remaining.len();
    remaining.rotate_left(shift);
    let mut order = [0u8; 4];
    order[0] = next_tx as u8;
    order[1..].copy_from_slice(&remaining);
    let mut states: [u8; 4] = std::array::from_fn(|idx| {
        ((selector / (idx + 1) + idx * 2 + seed_doc.time as usize) % 3) as u8
    });
    if states == [0; 4] {
        states[0] = (selector % 2 + 1) as u8;
    }
    let peer = [1u8, 2, 4][selector % 3];

    let mut requests = Vec::with_capacity(4);
    for tx in 0..4 {
        requests.push(build_request(&mut local, task, tx, variant)?);
    }
    let writes = interloper_writes(task, states, variant);
    if writes.is_empty() {
        return Err("dependent history lacks a parent advance".into());
    }
    let base = view(local.service(), 0, 0, None)?;
    let command = Command {
        actor: 0,
        request: Request {
            id: 100,
            base,
            action: BranchAction::Update(writes.clone()),
        },
    };
    let receipt = checked(local.service_mut().commit(&command))?;
    if receipt.sequence != 2 || receipt.events != writes.len() as u16 {
        return Err(format!("dependent interloper receipt {receipt:?}"));
    }
    let head_before = 2u64;

    let before = local.traffic()?.unavailable;
    local.isolate(peer)?;
    let observed = pinned_state(local.service())?;
    if observed != states {
        return Err(format!(
            "dependent pinned state {observed:?} != selected {states:?}"
        ));
    }
    let before_certification = local.traffic()?.unavailable;
    let serial: Vec<Transaction> = order
        .iter()
        .map(|&tx| requests[usize::from(tx)].clone())
        .collect();
    let batch = checked(local.service_mut().certify(Mode::Ordered, &serial))?;
    if before_certification <= before || local.traffic()?.unavailable <= before_certification {
        return Err("dependent isolated member not exercised by reads and certification".into());
    }
    if batch.outcomes.len() != 4 || batch.reused.iter().any(|&reused| reused) {
        return Err(format!("dependent fresh batch shape {batch:?}"));
    }
    let expected = expected_codes(task, [0; 4], states, order);
    let mut actual_codes = [0u8; 4];
    for (offset, decision) in batch.outcomes.iter().enumerate() {
        let actual = code(decision.verdict);
        actual_codes[offset] = actual;
        if actual != expected[offset] {
            return Err(format!(
                "dependent slot {} real {actual} != oracle {}",
                order[offset], expected[offset]
            ));
        }
        let want_position = head_before + 1 + offset as u64;
        if decision.receipt.sequence != want_position {
            return Err(format!(
                "dependent position {} != {want_position}",
                decision.receipt.sequence
            ));
        }
        let want_events = if decision.verdict == Verdict::Committed {
            1
        } else {
            0
        };
        if decision.receipt.events != want_events {
            return Err(format!(
                "dependent events {} != {want_events}",
                decision.receipt.events
            ));
        }
    }
    let label = format!("dependent {} states {states:?} order {order:?}", task.name);
    check_programs(&label, task, observed, order, actual_codes, codes())?;

    let head_after = head_before + 4;
    if local.head().slot != head_after {
        return Err(format!(
            "dependent head {} != {head_after}",
            local.head().slot
        ));
    }
    let mut want_feed = prefix_feed;
    let mut latest_ids: [Option<VersionId>; 4] = [None; 4];
    let mut final_docs: [Option<Document>; 4] = std::array::from_fn(|_| None);
    let mut docs = vec![];
    for (ordinal, write) in writes.iter().enumerate() {
        let idx = usize::from(write.key - KEYS[0]);
        let id = VersionId {
            transaction: 2,
            ordinal: ordinal as u16,
        };
        let previous = latest_ids[idx];
        latest_ids[idx] = Some(id);
        let doc = Document {
            key: write.key,
            id,
            previous,
            time: write.time,
            edit: write.edit.clone(),
        };
        final_docs[idx] = Some(doc.clone());
        docs.push(doc);
    }
    want_feed.push(Delivery {
        branch: 0,
        position: 2,
        request: 100,
        changes: docs,
    });
    for (offset, &tx) in order.iter().enumerate() {
        if expected[offset] != 0 {
            continue;
        }
        let t = usize::from(tx);
        let write = task.actions[t]
            .write
            .expect("a committed action must have a write");
        let idx = usize::from(write);
        let position = head_before + 1 + offset as u64;
        let id = VersionId {
            transaction: position,
            ordinal: 0,
        };
        let previous = latest_ids[idx];
        latest_ids[idx] = Some(id);
        let doc = Document {
            key: KEYS[idx],
            id,
            previous,
            time: 5,
            edit: Edit::Put(action_payload(task, t, variant)),
        };
        final_docs[idx] = Some(doc.clone());
        want_feed.push(Delivery {
            branch: 0,
            position,
            request: 101 + t as u64,
            changes: vec![doc],
        });
    }
    let got_feed = feed(local.service())?;
    if got_feed != want_feed {
        return Err(format!(
            "dependent feed changed: {got_feed:?} != {want_feed:?}"
        ));
    }
    let final_cut = view(local.service(), 0, 0, None)?;
    for (idx, &key) in KEYS.iter().enumerate() {
        let Answer::Point(point) = checked(
            local
                .service()
                .read(0, Read::Point(final_cut.clone(), key, Select::Latest)),
        )?
        else {
            return Err("dependent final point returned another answer".into());
        };
        if point.document != final_docs[idx] {
            return Err(format!(
                "dependent final key {key} document {:?} != {:?}",
                point.document, final_docs[idx]
            ));
        }
    }
    let config = local.config();
    let saved = batch.outcomes.clone();
    drop(local);
    let mut reopened = Local::open(&db, config, 2)?;
    if reopened.head().slot != head_after {
        return Err(format!(
            "dependent reopen head {} != {head_after}",
            reopened.head().slot
        ));
    }
    let retry = checked(reopened.service_mut().certify(Mode::Ordered, &serial))?;
    if retry.reused != vec![true; 4] || retry.outcomes.as_slice() != saved.as_slice() {
        return Err(format!("dependent retry after reopen changed: {retry:?}"));
    }
    let mut reversed = serial.clone();
    reversed.reverse();
    let reverse_retry = checked(reopened.service_mut().certify(Mode::Ordered, &reversed))?;
    if reverse_retry.reused != vec![true; 4]
        || !reverse_retry.outcomes.iter().rev().eq(saved.iter())
    {
        return Err("dependent reversed retry outcomes changed".into());
    }
    if reopened.head().slot != head_after || feed(reopened.service())? != want_feed {
        return Err("dependent reopen changed head or feed".into());
    }
    Ok((task.name, order))
}
