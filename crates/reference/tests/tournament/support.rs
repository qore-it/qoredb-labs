//! Independent oracle and real-engine runner for tournament histories.

use qoredb::{
    VersionId,
    handoff::branches::{Action as BranchAction, Delivery, Document, Edit, Request, Select, Write},
    quorum::{Answer, Command, Leader, Mode, Network, Read, Transaction, Verdict},
};
use qoredb_goals::tournament::{Action, CONTROLS, Fault, Protocol, Task};
use qoredb_reference::{checked, local::Local, view};

pub const KEYS: [u8; 4] = [126, 127, 128, 129];
const MASK: u8 = 0x0f;

pub fn action_payload(task: Task, tx: usize, variant: usize) -> String {
    format!("tournament-{}-tx{tx}-payload-v{variant}", task.name)
}

fn interloper_payload(task: Task, key: u8, state: u8, variant: usize) -> String {
    format!(
        "tournament-{task_name}-interloper-{key}-state{state}-v{variant}",
        task_name = task.name
    )
}

fn interloper_time(state: u8, variant: usize) -> i64 {
    match state {
        0 => 0,
        1 if variant.is_multiple_of(2) => 1,
        1 => 5,
        2 if variant.is_multiple_of(2) => 6,
        2 => 19,
        _ => unreachable!("invalid generated state"),
    }
}

pub fn interloper_writes(task: Task, states: [u8; 4], variant: usize) -> Vec<Write> {
    states
        .into_iter()
        .enumerate()
        .filter(|&(_, state)| state != 0)
        .map(|(idx, state)| Write {
            key: KEYS[idx],
            time: interloper_time(state, variant),
            edit: Edit::Put(interloper_payload(task, KEYS[idx], state, variant)),
        })
        .collect()
}

/// Strongest independent model: execute actions in serial order over raw states.
/// State 0 absent, 1 present at time <= 5, 2 present later than 5.
pub fn expected_codes(task: Task, early: [u8; 4], current: [u8; 4], order: [u8; 4]) -> [u8; 4] {
    assert_eq!(early, [0; 4], "reads must be created against an empty view");
    let mut keys = current;
    let mut out = [0u8; 4];
    for (pos, &tx) in order.iter().enumerate() {
        let action = task.actions[usize::from(tx)];
        let latest = action.latest & MASK;
        let effective = action.effective & MASK;
        let conflict = (0..4).any(|idx| {
            let bit = 1u8 << idx;
            (latest & bit != 0 && keys[idx] != 0) || (effective & bit != 0 && keys[idx] == 1)
        });
        out[pos] = if conflict {
            2
        } else if let Some(write) = action.write {
            let idx = usize::from(write);
            if action.insert && keys[idx] != 0 {
                1
            } else {
                keys[idx] = 1;
                0
            }
        } else {
            3
        };
    }
    out
}

pub fn build_request(
    local: &mut Local,
    task: Task,
    tx: usize,
    variant: usize,
) -> Result<Transaction, String> {
    let action: Action = task.actions[tx];
    let payload = action_payload(task, tx, variant);
    let leader = local.service_mut();
    let mut ticket = checked(leader.begin(0, 0, 101 + tx as u64))?;
    for (idx, &key) in KEYS.iter().enumerate() {
        let bit = 1u8 << idx;
        if action.latest & MASK & bit != 0 {
            let point = checked(leader.point(&mut ticket, key, Select::Latest))?;
            if point.document.is_some() {
                return Err(format!(
                    "{} latest read observed genesis key {key}",
                    task.name
                ));
            }
        }
        if action.effective & MASK & bit != 0 {
            let point = checked(leader.point(&mut ticket, key, Select::Effective(5)))?;
            if point.document.is_some() {
                return Err(format!(
                    "{} effective read observed genesis key {key}",
                    task.name
                ));
            }
        }
    }
    if let Some(write) = action.write {
        let key = KEYS[usize::from(write)];
        if action.insert {
            checked(ticket.insert(key, 5, &payload))?;
        } else {
            checked(ticket.put(key, 5, &payload))?;
        }
    }
    Ok(ticket)
}

pub fn pinned_state<N: Network>(leader: &Leader<N>) -> Result<[u8; 4], String> {
    let cut = view(leader, 0, 0, None)?;
    let pair = |key: u8, select: Select| -> Result<bool, String> {
        let Answer::Point(point) = checked(leader.read(0, Read::Point(cut.clone(), key, select)))?
        else {
            return Err("pinned point returned another answer".into());
        };
        if point.view != cut || point.key != key || point.select != select {
            return Err("mismatched pinned observation".into());
        }
        Ok(point.document.is_some())
    };
    let mut out = [0u8; 4];
    for (idx, &key) in KEYS.iter().enumerate() {
        let latest = pair(key, Select::Latest)?;
        let effective = pair(key, Select::Effective(5))?;
        out[idx] = match (latest, effective) {
            (false, false) => 0,
            (true, true) => 1,
            (true, false) => 2,
            (false, true) => return Err(format!("impossible occupied prefix for key {key}")),
        };
    }
    Ok(out)
}

pub fn feed<N: Network>(leader: &Leader<N>) -> Result<Vec<Delivery>, String> {
    let current = view(leader, 0, 0, None)?;
    let mut cursor = None;
    let mut items = vec![];
    let mut pages = 0;
    loop {
        let Answer::Feed(page) =
            checked(leader.read(0, Read::Feed(current.clone(), cursor.take(), 3)))?
        else {
            return Err("feed returned another answer".into());
        };
        if page.view != current || page.items.len() > 3 {
            return Err("feed page changed view or limit".into());
        }
        pages += 1;
        if pages > 8 {
            return Err("feed did not terminate".into());
        }
        items.extend(page.items);
        match page.next {
            Some(next) => cursor = Some(next),
            None => return Ok(items),
        }
    }
}

fn expected_feed(
    task: Task,
    order: [u8; 4],
    variant: usize,
    codes: [u8; 4],
    writes: &[Write],
) -> (Vec<Delivery>, [Option<Document>; 4]) {
    let mut latest_ids: [Option<VersionId>; 4] = [None; 4];
    let mut final_docs: [Option<Document>; 4] = std::array::from_fn(|_| None);
    let mut out = vec![];
    let head_before = if writes.is_empty() {
        0
    } else {
        let mut docs = vec![];
        for (ordinal, write) in writes.iter().enumerate() {
            let idx = usize::from(write.key - KEYS[0]);
            let id = VersionId {
                transaction: 1,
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
        out.push(Delivery {
            branch: 0,
            position: 1,
            request: 100,
            changes: docs,
        });
        1u64
    };
    for (offset, &tx) in order.iter().enumerate() {
        if codes[offset] != 0 {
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
        out.push(Delivery {
            branch: 0,
            position,
            request: 101 + t as u64,
            changes: vec![doc],
        });
    }
    (out, final_docs)
}

pub fn code(verdict: Verdict) -> u8 {
    match verdict {
        Verdict::Committed => 0,
        Verdict::Exists => 1,
        Verdict::Conflict => 2,
        Verdict::ReadOnly => 3,
        Verdict::Policy => 4,
    }
}

pub fn run_case(
    task: Task,
    states: [u8; 4],
    order: [u8; 4],
    variant: usize,
    loss: Option<u8>,
) -> Result<(), String> {
    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../goals/tests/fixtures/tournament-074.json"
    ))
    .unwrap();
    let programs: Vec<[u8; 8]> = serde_json::from_value(fixture["programs"].clone()).unwrap();
    assert_eq!(programs.len(), 26);
    run_case_programs(
        task,
        states,
        order,
        variant,
        loss,
        CONTROLS.into_iter().chain(programs),
    )
}

pub fn check_programs<I: IntoIterator<Item = [u8; 8]>>(
    label: &str,
    task: Task,
    observed: [u8; 4],
    order: [u8; 4],
    actual_codes: [u8; 4],
    programs: I,
) -> Result<(), String> {
    for program in programs {
        let p = Protocol::compile(task, program).map_err(|e| e.to_string())?;
        for fault in [
            Fault::Clean,
            Fault::LostLeft,
            Fault::LostRight,
            Fault::Reterm,
        ] {
            let predicted = p.decide([0; 4], observed, order, fault);
            if predicted != Ok(actual_codes) {
                return Err(format!(
                    "{label}: {program:?} {fault:?} gave {predicted:?} instead of {actual_codes:?}"
                ));
            }
        }
        for fault in [Fault::Revoked, Fault::MissingInput] {
            if p.decide([0; 4], observed, order, fault).is_ok() {
                return Err(format!("{label}: {program:?} decided on {fault:?}"));
            }
        }
    }
    Ok(())
}

pub fn run_case_programs<I: IntoIterator<Item = [u8; 8]>>(
    task: Task,
    states: [u8; 4],
    order: [u8; 4],
    variant: usize,
    loss: Option<u8>,
    programs: I,
) -> Result<(), String> {
    let label = format!("{} states {states:?} order {order:?} v{variant}", task.name);
    let mut sorted = order;
    sorted.sort_unstable();
    if sorted != [0, 1, 2, 3] || states.iter().any(|&state| state > 2) {
        return Err(format!("{label}: invalid order or state"));
    }
    let expected = expected_codes(task, [0; 4], states, order);
    let root = tempfile::tempdir().map_err(|e| e.to_string())?;
    let db = root.path().join("db");
    let mut local = Local::create(&db, [10, 20, 30])?;
    if pinned_state(local.service())? != [0; 4] {
        return Err(format!("{label}: genesis view is not empty"));
    }
    let mut requests = Vec::with_capacity(4);
    for tx in 0..4 {
        requests.push(build_request(&mut local, task, tx, variant)?);
    }
    let writes = interloper_writes(task, states, variant);
    if writes.is_empty() {
        return Err(format!("{label}: history lacks a parent advance"));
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
    if receipt.sequence != 1 || receipt.events != writes.len() as u16 {
        return Err(format!(
            "{label}: unexpected interloper receipt {receipt:?}"
        ));
    }
    let head_before = 1u64;

    let unavailable = match loss {
        Some(mask) => {
            if ![1u8, 2, 4].contains(&mask) {
                return Err(format!("{label}: invalid single-voter loss mask {mask}"));
            }
            let before = local.traffic()?.unavailable;
            local.isolate(mask)?;
            Some(before)
        }
        None => None,
    };
    let observed = pinned_state(local.service())?;
    if observed != states {
        return Err(format!(
            "{label}: pinned current {observed:?} != desired {states:?}"
        ));
    }
    let before_certification = local.traffic()?.unavailable;
    let serial: Vec<Transaction> = order
        .iter()
        .map(|&tx| requests[usize::from(tx)].clone())
        .collect();
    let batch = checked(local.service_mut().certify(Mode::Ordered, &serial))?;
    if let Some(before) = unavailable
        && (before_certification <= before || local.traffic()?.unavailable <= before_certification)
    {
        return Err(format!(
            "{label}: isolated member not exercised during real reads and certification"
        ));
    }
    if batch.outcomes.len() != 4 || batch.reused.iter().any(|&reused| reused) {
        return Err(format!("{label}: unexpected fresh batch shape {batch:?}"));
    }
    let mut actual_codes = [0u8; 4];
    for (offset, decision) in batch.outcomes.iter().enumerate() {
        let actual = code(decision.verdict);
        actual_codes[offset] = actual;
        if actual != expected[offset] {
            return Err(format!(
                "{label} slot {}: real {actual} ({:?}) != oracle {}",
                order[offset], decision.verdict, expected[offset]
            ));
        }
        let want_position = head_before + 1 + offset as u64;
        if decision.receipt.sequence != want_position {
            return Err(format!(
                "{label}: position {} != {want_position}",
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
                "{label}: events {} != {want_events}",
                decision.receipt.events
            ));
        }
    }
    if actual_codes != expected {
        return Err(format!(
            "{label}: real codes {actual_codes:?} != oracle {expected:?}"
        ));
    }
    check_programs(&label, task, observed, order, actual_codes, programs)?;
    let head_after = head_before + 4;
    if local.head().slot != head_after {
        return Err(format!(
            "{label}: head {} != {head_after}",
            local.head().slot
        ));
    }
    let (want_feed, final_docs) = expected_feed(task, order, variant, expected, &writes);
    let got_feed = feed(local.service())?;
    if got_feed != want_feed {
        return Err(format!(
            "{label}: feed {got_feed:?} != expected {want_feed:?}"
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
            return Err(format!("{label}: final point returned another answer"));
        };
        if point.document != final_docs[idx] {
            return Err(format!(
                "{label}: final key {key} document {:?} != {:?}",
                point.document, final_docs[idx]
            ));
        }
    }
    let config = local.config();
    let saved_outcomes = batch.outcomes.clone();
    drop(local);

    let mut reopened = Local::open(&db, config, 2)?;
    if reopened.head().slot != head_after {
        return Err(format!(
            "{label}: reopen head {} != {head_after}",
            reopened.head().slot
        ));
    }
    let retry = checked(reopened.service_mut().certify(Mode::Ordered, &serial))?;
    if retry.reused != vec![true; 4] || retry.outcomes.as_slice() != saved_outcomes.as_slice() {
        return Err(format!(
            "{label}: retry after reopen changed: {retry:?} vs {saved_outcomes:?}"
        ));
    }
    let mut reversed = serial.clone();
    reversed.reverse();
    let reverse_retry = checked(reopened.service_mut().certify(Mode::Ordered, &reversed))?;
    if reverse_retry.reused != vec![true; 4]
        || !reverse_retry
            .outcomes
            .iter()
            .rev()
            .eq(saved_outcomes.iter())
    {
        return Err(format!("{label}: reversed retry changed outcomes"));
    }
    if reopened.head().slot != head_after {
        return Err(format!("{label}: retry moved head after reopen"));
    }
    let reopened_feed = feed(reopened.service())?;
    if reopened_feed != want_feed {
        return Err(format!(
            "{label}: reopened feed {reopened_feed:?} != expected {want_feed:?}"
        ));
    }
    Ok(())
}
