use qoredb_goals::GoalError;
use serde_json::{Value, json};

use super::{DEADLINE, GROUPS, PERIOD, add, array, fail, number};

pub(super) fn bill(work: &Value) -> Result<Value, GoalError> {
    let requests = array(&work["offers"], "mixed offers")?;
    if requests.len() != GROUPS as usize || work["isolated_refused"] != json!(true) {
        return Err(fail("bad mixed arrivals"));
    }
    let mut ack_times = Vec::new();
    let mut reads = Vec::new();
    let mut total = 0u64;
    let mut prior = 0u64;
    let mut max_lag = 24u64;
    let mut voter = [0u64; 3];
    for (index, row) in requests.iter().enumerate() {
        let due = index as u64 * PERIOD;
        let sent = number(&row["sent_ns"], "sent_ns")?;
        let start = number(&row["start_ns"], "start_ns")?;
        let submit = number(&row["submit_ns"], "submit_ns")?;
        let ack = number(&row["ack_ns"], "ack_ns")?;
        let end = number(&row["checked_ns"], "checked_ns")?;
        let first = 24u64 + 4 * index as u64;
        let useful = number(&row["accepted_bytes"], "accepted_bytes")?;
        let lag = number(&row["copy_backlog"], "copy_backlog")?;
        let learner = number(&row["learner_at_ack"], "learner_at_ack")?;
        let read_ns = number(&row["read_ns"], "read_ns")?;
        let sequence = [due, sent, start, submit, ack, end];
        if row["due_ns"] != json!(due)
            || row["offer"] != json!(index)
            || row["through"] != json!(first + 4)
            || useful == 0
            || start < prior
            || learner.checked_add(lag) != Some(first + 4)
            || !sequence.is_sorted()
            || read_ns > end - ack
        {
            return Err(fail(format!("invalid mixed schedule row {index}")));
        }
        let leader = array(&row["leader_ns"], "leader_ns")?;
        if leader.len() != 3 {
            return Err(fail("invalid voter timing row"));
        }
        for id in 0..3 {
            let value = number(&leader[id], "leader_ns")?;
            voter[id] = add(voter[id], value, "leader_ns")?;
        }
        total = add(total, useful, "mixed useful")?;
        prior = end;
        max_lag = max_lag.max(lag);
        ack_times.push(ack - due);
        reads.push(read_ns);
    }
    let span = number(&requests[requests.len() - 1]["ack_ns"], "last ack_ns")?.max(GROUPS * PERIOD);
    let drain = number(&work["drained_ns"], "drained_ns")?;
    if drain < prior {
        return Err(fail("drain precedes final ACK"));
    }
    let rate = total
        .checked_mul(1_000_000_000)
        .ok_or_else(|| fail("mixed rate overflow"))?
        / span;
    ack_times.sort_unstable();
    reads.sort_unstable();
    let timely = ack_times.iter().filter(|&&n| n <= DEADLINE).count() as u64;
    let p99 = ack_times[11];
    let admitted = timely == GROUPS && drain <= PERIOD * GROUPS;
    if work["timely"] != json!(timely)
        || work["rate_bps"] != json!(rate)
        || work["useful"] != json!(total)
        || work["p50_ns"] != json!(ack_times[5])
        || work["p99_ns"] != json!(p99)
        || work["duration_ns"] != json!(span)
        || work["peak_backlog"] != json!(max_lag)
        || work["screen"] != json!(admitted)
    {
        return Err(fail("unreconciled foreground billing"));
    }
    let transfers = array(&work["transfers"], "mixed transfers")?;
    let mut copied = 0u64;
    let mut bytes = 0u64;
    for transfer in transfers {
        let window = &transfer["window"];
        let through = number(&window["through"]["slot"], "transfer through")?;
        let target = number(&transfer["target"], "transfer target")?;
        let end = number(&transfer["end_ns"], "transfer end_ns")?;
        let start = number(&transfer["start_ns"], "transfer start_ns")?;
        if window["before"] != json!(copied)
            || !(copied + 1..=copied + 4).contains(&through)
            || through > target
            || end > drain
            || start > end
        {
            return Err(fail("uncovered transfer interval"));
        }
        copied = through;
        bytes = add(
            bytes,
            number(&window["bytes"], "transfer bytes")?,
            "transfer bytes",
        )?;
    }
    let mut concurrent = 0u64;
    for row in requests {
        let ack = number(&row["ack_ns"], "ack_ns")?;
        let start = number(&row["start_ns"], "start_ns")?;
        let mut overlaps = false;
        for transfer in transfers {
            let ts = number(&transfer["start_ns"], "transfer start_ns")?;
            let te = number(&transfer["end_ns"], "transfer end_ns")?;
            if ts < ack && start < te {
                overlaps = true;
                break;
            }
        }
        if overlaps {
            concurrent += 1;
        }
    }
    if copied != 72
        || work["copied"] != json!(copied)
        || work["repair_bytes"] != json!(bytes)
        || work["overlapped_groups"] != json!(concurrent)
    {
        return Err(fail("incomplete replacement"));
    }
    let audit = array(&work["audit"], "mixed audit")?;
    let mut peak = 0u64;
    for member in [1, 2] {
        let history: Vec<&Value> = audit
            .iter()
            .filter(|row| row["member"] == json!(member))
            .collect();
        let last = history.last().ok_or_else(|| fail("missing audit trail"))?;
        if history.len() != 15
            || last["domain_slot"] != json!(72)
            || last["progress"]["target"]["sequence"] != last["progress"]["audited_through"]
        {
            return Err(fail("unclosed audit debt"));
        }
        for row in history {
            if !row["progress"]["failure"].is_null() {
                return Err(fail("ledger audit failed"));
            }
            peak = peak.max(number(&row["progress"]["peak_lag"], "audit peak_lag")?);
        }
    }
    Ok(json!({
        "groups": requests.len(),
        "positions": 48,
        "useful": total,
        "rate_bps": rate,
        "drained_bps": total
            .checked_mul(1_000_000_000)
            .ok_or_else(|| fail("mixed drain rate overflow"))?
            / drain.max(span),
        "timely": timely,
        "p50_ns": ack_times[5],
        "p99_ns": p99,
        "read_p99_ns": reads[11],
        "screen": admitted,
        "copy_bytes": bytes,
        "peak_backlog": max_lag,
        "overlapped_groups": concurrent,
        "audit_peak": peak,
        "service_ns": voter,
    }))
}
