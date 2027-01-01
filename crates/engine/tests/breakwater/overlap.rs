//! Independent Outrigger timing and evidence reducer.
//!
//! It verifies recorded copy completions, periodic sync calls, explicit async
//! waits, original offer checkpoints and receiver phase order. Byte progress is
//! page-cache-visible evidence: overlap is neither a saving nor proof of
//! physical durability.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;

const COPY_BUFFER: u64 = 1 << 20;
const SYNC_BYTES: u64 = 64 * COPY_BUFFER;
const MAX_UNCONFIRMED: u64 = 128 * COPY_BUFFER;
const PACE_TICK_NS: u64 = 1_953_125;
const PERIOD_NS: u64 = 16_000_000;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Flow {
    pub policy: String,
    pub writes: Vec<[u64; 2]>,
    pub waits: Vec<[u64; 3]>,
}

fn check(ok: bool, message: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

fn number(row: &Value, key: &'static str) -> io::Result<u64> {
    row.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| io::Error::other(key))
}

fn through(writes: &[(u64, u64, u64)], at: u64) -> u64 {
    let count = writes.partition_point(|write| write.1 <= at);
    if count == 0 { 0 } else { writes[count - 1].0 }
}

fn boundary(writes: &[(u64, u64, u64)], bytes: u64) -> io::Result<(usize, u64)> {
    let index = writes
        .binary_search_by_key(&bytes, |write| write.0)
        .map_err(|_| io::Error::other("missing exact sync boundary write"))?;
    Ok((index, writes[index].1))
}

impl Flow {
    pub fn analyze(
        &self,
        steps: &[[u64; 3]],
        receiver: [u64; 4],
        row: &Value,
    ) -> io::Result<Value> {
        let policy = self.policy.as_str();
        check(
            matches!(policy, "Deferred" | "End" | "Serial" | "Overlap"),
            "unknown copy policy",
        )?;
        let mode = row
            .get("mode")
            .and_then(Value::as_str)
            .ok_or_else(|| io::Error::other("row mode"))?;
        let expected_mode = if policy == "Deferred" {
            "Alone"
        } else {
            "Paced"
        };
        check(mode == expected_mode, "row mode does not match policy")?;
        let offers = row
            .get("clock")
            .and_then(|clock| clock.get("offers"))
            .and_then(Value::as_u64)
            .ok_or_else(|| io::Error::other("clock offers"))?;
        check(offers == 32 || offers == 4096, "unsupported offer count")?;
        let window_end = offers
            .checked_mul(PERIOD_NS)
            .ok_or_else(|| io::Error::other("window overflow"))?;
        let copy_start = number(row, "copy_start_ns")?;
        let completion = number(row, "completion_ns")?;
        let copy_bytes = number(row, "copy_bytes")?;
        let in_window_row = number(row, "in_window_bytes")?;
        check(copy_bytes > 0, "empty copy")?;
        let rows = row
            .get("checkpoints")
            .and_then(Value::as_array)
            .ok_or_else(|| io::Error::other("checkpoints"))?;
        check(rows.len() == 8, "checkpoint count")?;

        let [sync_start, sync_end, publish_start, publish_end] = receiver;
        check(
            copy_start <= sync_start
                && sync_start <= sync_end
                && sync_end <= publish_start
                && publish_start <= publish_end
                && publish_end <= completion,
            "receiver phase order",
        )?;

        let paced = policy != "Deferred";
        check(!self.writes.is_empty(), "missing write completions")?;
        let mut writes: Vec<(u64, u64, u64)> = Vec::with_capacity(self.writes.len());
        let mut previous_bytes = 0u64;
        let mut previous_time = None;
        for &[bytes, at] in &self.writes {
            let chunk = bytes
                .checked_sub(previous_bytes)
                .ok_or_else(|| io::Error::other("write order"))?;
            check(
                chunk > 0 && chunk <= COPY_BUFFER,
                "invalid write chunk size",
            )?;
            check(at >= copy_start, "write before copy start")?;
            if let Some(previous) = previous_time {
                check(at > previous, "write times not strictly increasing")?;
            }
            if paced {
                let elapsed = at
                    .checked_sub(copy_start)
                    .ok_or_else(|| io::Error::other("pacing interval overflow"))?;
                let buffers = elapsed / PACE_TICK_NS + 1;
                let allowed = buffers
                    .checked_mul(COPY_BUFFER)
                    .ok_or_else(|| io::Error::other("pacing bound overflow"))?;
                check(bytes <= allowed, "paced writes exceed elapsed bound")?;
            }
            writes.push((bytes, at, chunk));
            previous_bytes = bytes;
            previous_time = Some(at);
        }
        check(previous_bytes == copy_bytes, "final write size mismatch")?;
        check(
            writes.last().unwrap().1 <= sync_start,
            "write completion after final sync started",
        )?;

        let mut checkpoint_end = 0u64;
        let mut issued_before = 0u64;
        let mut replied_before = 0u64;
        let mut submitted_before = 0u64;
        for (index, entry) in rows.iter().enumerate() {
            let fields = entry
                .as_array()
                .ok_or_else(|| io::Error::other("checkpoint shape"))?;
            check(fields.len() == 4, "checkpoint fields")?;
            let value = |i: usize| {
                fields[i]
                    .as_u64()
                    .ok_or_else(|| io::Error::other("checkpoint value"))
            };
            let due = value(0)?;
            let unissued = value(1)?;
            let unanswered = value(2)?;
            let submitted = value(3)?;
            let expected_due = (offers / 8)
                .checked_mul(index as u64 + 1)
                .ok_or_else(|| io::Error::other("checkpoint due overflow"))?;
            check(due == expected_due, "checkpoint due mismatch")?;
            check(
                unissued <= due && unanswered <= due && unanswered >= unissued,
                "checkpoint offer counts",
            )?;
            let issued = due - unissued;
            let replied = due - unanswered;
            check(
                issued >= issued_before && replied >= replied_before,
                "checkpoint offer order",
            )?;
            issued_before = issued;
            replied_before = replied;
            let at = due
                .checked_mul(PERIOD_NS)
                .ok_or_else(|| io::Error::other("checkpoint time overflow"))?;
            let expected = through(&writes, at);
            check(submitted == expected, "checkpoint byte coverage mismatch")?;
            check(submitted >= submitted_before, "checkpoint byte order")?;
            submitted_before = submitted;
            checkpoint_end = expected;
        }
        check(in_window_row == checkpoint_end, "in-window byte mismatch")?;
        if policy == "Deferred" {
            check(
                copy_start >= window_end,
                "deferred copy started before arrivals ended",
            )?;
            check(checkpoint_end == 0, "deferred copy wrote in window")?;
        }

        let periodic = policy == "Serial" || policy == "Overlap";
        if periodic {
            let expected = copy_bytes / SYNC_BYTES;
            check(steps.len() as u64 == expected, "periodic sync count")?;
        } else {
            check(steps.is_empty(), "unexpected periodic sync call")?;
        }
        if policy == "Overlap" {
            check(self.waits.len() == steps.len(), "async wait count")?;
        } else {
            check(self.waits.is_empty(), "unexpected async wait")?;
        }

        let mut step_total = 0u64;
        let mut max_step = 0u64;
        let mut previous_sync_end = None;
        for (index, step) in steps.iter().enumerate() {
            let [bytes, start, end] = *step;
            let expected = (index as u64 + 1)
                .checked_mul(SYNC_BYTES)
                .ok_or_else(|| io::Error::other("sync boundary overflow"))?;
            check(
                bytes == expected && bytes <= copy_bytes,
                "unordered or mismatched sync boundary",
            )?;
            check(start <= end, "sync interval order")?;
            let span = end
                .checked_sub(start)
                .ok_or_else(|| io::Error::other("sync duration overflow"))?;
            step_total = step_total
                .checked_add(span)
                .ok_or_else(|| io::Error::other("sync total overflow"))?;
            max_step = max_step.max(span);
            let (write_index, boundary_at) = boundary(&writes, bytes)?;
            check(start >= boundary_at, "sync started before boundary write")?;
            check(end <= sync_start, "periodic sync after final sync")?;
            if let Some(previous) = previous_sync_end {
                check(start >= previous, "periodic sync calls overlap")?;
            }
            if policy == "Serial"
                && let Some(next) = writes.get(write_index + 1)
            {
                check(next.1 >= end, "write completed during synchronous sync")?;
            }
            previous_sync_end = Some(end);
        }

        let mut wait_total = 0u64;
        let mut drain_ns = 0u64;
        if policy == "Overlap" {
            let mut previous_wait_end = None;
            for index in 0..steps.len() {
                let [wait_boundary, start, end] = self.waits[index];
                let [sync_boundary, sync_call_start, sync_call_end] = steps[index];
                check(start <= end, "wait interval order")?;
                let span = end
                    .checked_sub(start)
                    .ok_or_else(|| io::Error::other("wait duration overflow"))?;
                wait_total = wait_total
                    .checked_add(span)
                    .ok_or_else(|| io::Error::other("wait total overflow"))?;
                check(
                    wait_boundary == sync_boundary,
                    "wait boundary does not match sync boundary",
                )?;
                check(end >= sync_call_end, "result received before sync finished")?;
                check(end <= sync_start, "async wait after final sync")?;
                if let Some(previous) = previous_wait_end {
                    check(start >= previous, "explicit awaits overlap")?;
                    check(
                        sync_call_start >= previous,
                        "next sync submitted before previous result",
                    )?;
                }
                if index + 1 < steps.len() {
                    let next_boundary = sync_boundary
                        .checked_add(SYNC_BYTES)
                        .ok_or_else(|| io::Error::other("next boundary overflow"))?;
                    check(
                        next_boundary == steps[index + 1][0],
                        "wait next boundary mismatch",
                    )?;
                    let (_, reached) = boundary(&writes, next_boundary)?;
                    check(start >= reached, "await before next boundary completed")?;
                    let after = writes.partition_point(|write| write.0 <= next_boundary);
                    if let Some(write) = writes.get(after) {
                        check(write.1 >= end, "write beyond next boundary before result")?;
                    }
                } else {
                    let eof = writes.last().unwrap().1;
                    check(start >= eof, "drain await before copy EOF")?;
                }
                let inside = writes.partition_point(|write| write.1 <= start);
                if let Some(write) = writes.get(inside) {
                    check(write.1 >= end, "write completed during explicit await")?;
                }
                if index + 1 == steps.len() {
                    drain_ns = span;
                }
                previous_wait_end = Some(end);
            }
        }

        let mut credits: Vec<(u64, u64)> = Vec::new();
        if policy == "Serial" {
            for &[bytes, _, end] in steps {
                credits.push((end, bytes));
            }
        } else if policy == "Overlap" {
            for wait in &self.waits {
                credits.push((wait[2], wait[0]));
            }
        }
        let mut peak_unconfirmed = 0u64;
        let mut credit = 0u64;
        let mut next_credit = 0;
        for &(bytes, at, _) in &writes {
            while credits
                .get(next_credit)
                .is_some_and(|&(when, _)| when <= at)
            {
                credit = credit.max(credits[next_credit].1);
                next_credit += 1;
            }
            let pending = bytes
                .checked_sub(credit)
                .ok_or_else(|| io::Error::other("unconfirmed credit mismatch"))?;
            peak_unconfirmed = peak_unconfirmed.max(pending);
        }
        if policy == "Overlap" {
            check(
                peak_unconfirmed <= MAX_UNCONFIRMED,
                "unconfirmed span exceeds 128 MiB",
            )?;
        }

        let mut overlapped_steps = 0u64;
        let mut overlapped_bytes = 0u64;
        for &[bytes, start, end] in steps {
            let low = writes.partition_point(|write| write.1 <= start);
            let high = writes.partition_point(|write| write.1 < end);
            let mut overlapped = false;
            if low < high {
                for &(written, _, chunk) in &writes[low..high] {
                    if written > bytes {
                        overlapped = true;
                        overlapped_bytes = overlapped_bytes
                            .checked_add(chunk)
                            .ok_or_else(|| io::Error::other("overlapped bytes overflow"))?;
                    }
                }
            }
            overlapped_steps += u64::from(overlapped);
        }

        let final_ns = sync_end
            .checked_sub(sync_start)
            .ok_or_else(|| io::Error::other("final sync overflow"))?;
        let finalization_ns = publish_end
            .checked_sub(sync_start)
            .ok_or_else(|| io::Error::other("finalization overflow"))?;
        let publication_ns = publish_end
            .checked_sub(publish_start)
            .ok_or_else(|| io::Error::other("publication overflow"))?;
        let manifest_tail_ns = completion
            .checked_sub(publish_end)
            .ok_or_else(|| io::Error::other("manifest tail overflow"))?;

        Ok(json!({
            "policy": policy,
            "mode": mode,
            "copy_start_ns": copy_start,
            "completion_ns": completion,
            "copy_bytes": copy_bytes,
            "in_window_bytes": checkpoint_end,
            "steps": steps.len() as u64,
            "step_ns": step_total,
            "max_step_ns": max_step,
            "final_ns": final_ns,
            "wait_ns": wait_total,
            "drain_ns": drain_ns,
            "peak_unconfirmed": peak_unconfirmed,
            "overlapped_steps": overlapped_steps,
            "overlapped_bytes": overlapped_bytes,
            "finalization_ns": finalization_ns,
            "publication_ns": publication_ns,
            "manifest_tail_ns": manifest_tail_ns,
            "receiver_ns": receiver,
        }))
    }
}

#[cfg(test)]
#[path = "overlap/tests.rs"]
mod tests;
