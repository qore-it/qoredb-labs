//! Independent Lookout audit evidence reducer.
//!
//! It checks the live page chain against Basin Pair groups and the generated
//! transaction shapes, then reconstructs exact debt, lag and verification age
//! at the original 16 ms-offer horizon. Drain pages are checked and charged,
//! but work completed after the horizon earns no credit.
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::io;

#[path = "lookout/convoy.rs"]
mod convoy;

const PERIOD_NS: u64 = 16_000_000;
const PAGE_GAP_NS: u64 = 8_000_000;
const PAGE_ROWS: u64 = 32;
const PAGE_DECODED: u64 = 32 * 1024 * 1024;
const EXAMINED: u64 = 256;
const SYNC_BYTES: u64 = 64 * 1024 * 1024;
const MAX_END_DEBT: u64 = 8;
const MAX_PEAK_GROWTH: u64 = 128;
const MAX_AGE_NS: u64 = 2_000_000_000;
const STARTS: [u64; 5] = [1, 3, 5, 6, 8];
const WIDTHS: [u64; 5] = [2, 2, 1, 2, 1];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Walk {
    pub lane: String,
    pub initial: u64,
    pub seed: u64,
    pub warm_ns: u64,
    pub warm_pages: u64,
    pub warm_events: u64,
    pub warm_bytes: u64,
    pub commits: Vec<[u64; 2]>,
    pub pages: Vec<[u64; 8]>,
    pub steps: Vec<[u64; 3]>,
}

fn check(ok: bool, message: &'static str) -> io::Result<()> {
    if ok {
        Ok(())
    } else {
        Err(io::Error::other(message))
    }
}

fn num(row: &Value, key: &'static str) -> io::Result<u64> {
    row.get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| io::Error::other(key))
}

// Mirrors the independently generated Mooring/Basin change payload sizes.
fn change_bytes(slot: u64) -> u64 {
    let mut sum = 0;
    for key in ["current".to_owned(), format!("lane/{}", slot % 17)] {
        sum += format!("mooring {slot} {key} {}", "abc ".repeat(64)).len() as u64;
    }
    sum
}

fn profile(initial: u64, seed: u64) -> io::Result<(u64, u64)> {
    match (initial, seed) {
        (25_000, 64) => Ok((4, 4_000_000)),
        (4, 2) => Ok((1, 1)),
        _ => Err(io::Error::other("unsupported Lookout profile")),
    }
}

impl Walk {
    fn check_warm(&self, old_events: u64, old_bytes: u64) -> io::Result<()> {
        check(
            self.seed > 0 && self.seed <= self.initial,
            "invalid initial seed",
        )?;
        let warm = self.initial - self.seed;
        let events = warm
            .checked_mul(old_events)
            .ok_or_else(|| io::Error::other("warm events overflow"))?;
        let bytes = warm
            .checked_mul(old_bytes)
            .ok_or_else(|| io::Error::other("warm bytes overflow"))?;
        check(
            self.warm_events == events && self.warm_bytes == bytes,
            "warm totals do not match the uncovered base",
        )?;
        let least = warm.div_ceil(PAGE_ROWS.min(PAGE_DECODED / old_bytes));
        check(
            self.warm_pages >= least
                && self.warm_pages <= warm
                && self.warm_ns >= (self.warm_pages - 1) * PAGE_GAP_NS,
            "warm page count",
        )
    }

    fn check_groups(&self, groups: &[[u64; 3]]) -> io::Result<(u64, u64, Vec<u64>)> {
        check(
            !groups.is_empty() && groups.len().is_multiple_of(5),
            "group count",
        )?;
        let blocks = (groups.len() / 5) as u64;
        let offers = blocks * 8;
        let horizon = offers
            .checked_mul(PERIOD_NS)
            .ok_or_else(|| io::Error::other("horizon overflow"))?;
        let mut previous_reply = 0;
        let mut service = 0u64;
        let mut scheduled = Vec::with_capacity((blocks * 3) as usize);
        for (index, group) in groups.iter().enumerate() {
            let block = (index / 5) as u64;
            let slot = index % 5;
            let first = block * 8 + STARTS[slot];
            let width = WIDTHS[slot];
            let [seen, issue, reply] = *group;
            check(seen == first, "group first offer")?;
            let due = (first + width - 2)
                .checked_mul(PERIOD_NS)
                .ok_or_else(|| io::Error::other("group due overflow"))?;
            check(issue >= due, "group issued before all members are due")?;
            check(issue >= previous_reply, "group service overlaps the last")?;
            check(reply >= issue, "group reply before issue")?;
            previous_reply = reply;
            service = service
                .checked_add(reply - issue)
                .ok_or_else(|| io::Error::other("service overflow"))?;
            let mut write = None;
            for pos in first..first + width {
                if matches!(pos % 8, 1 | 4 | 7) {
                    check(write.is_none(), "two writes in one group")?;
                    write = Some(pos);
                }
            }
            if let Some(slot) = write {
                scheduled.push((slot, reply));
            }
        }
        check(scheduled.len() as u64 == blocks * 3, "scheduled writes")?;
        check(self.commits.len() == scheduled.len(), "commit count")?;
        let mut previous_commit = 0;
        for (index, (commit, &(_, reply))) in self.commits.iter().zip(&scheduled).enumerate() {
            let sequence = self
                .initial
                .checked_add(index as u64 + 1)
                .ok_or_else(|| io::Error::other("commit head overflow"))?;
            check(commit[0] == sequence, "commit sequence chain")?;
            check(
                commit[1] == reply,
                "commit release is not the checked reply",
            )?;
            check(commit[1] >= previous_commit, "commit release order")?;
            previous_commit = commit[1];
        }
        let write_bytes = scheduled
            .iter()
            .map(|&(slot, _)| change_bytes(slot))
            .collect();
        Ok((horizon, service, write_bytes))
    }
    fn check_steps(&self, start: u64, finish: u64, bytes: u64) -> io::Result<(u64, u64)> {
        check(start <= finish, "copy interval")?;
        let expected = bytes / SYNC_BYTES;
        check(self.steps.len() as u64 == expected, "periodic sync count")?;
        let mut total = 0u64;
        let mut longest = 0u64;
        let mut previous_end = None;
        for (index, step) in self.steps.iter().enumerate() {
            let [position, from, to] = *step;
            let expected_position = ((index as u64) + 1)
                .checked_mul(SYNC_BYTES)
                .ok_or_else(|| io::Error::other("sync position overflow"))?;
            check(
                position == expected_position && position <= bytes,
                "periodic sync position",
            )?;
            check(
                from >= start && to >= from && to <= finish,
                "sync outside copy",
            )?;
            if let Some(end) = previous_end {
                check(from >= end, "periodic syncs overlap")?;
            }
            previous_end = Some(to);
            let elapsed = to - from;
            total = total
                .checked_add(elapsed)
                .ok_or_else(|| io::Error::other("sync time overflow"))?;
            longest = longest.max(elapsed);
        }
        Ok((total, longest))
    }

    fn expected_rows(
        &self,
        after: u64,
        through: u64,
        old_events: u64,
        old_bytes: u64,
        write_bytes: &[u64],
    ) -> io::Result<(u64, u64)> {
        let mut events = 0u64;
        let mut bytes = 0u64;
        for sequence in after + 1..=through {
            if sequence <= self.initial {
                events += old_events;
                bytes += old_bytes;
            } else {
                let index = (sequence - self.initial - 1) as usize;
                let &bytes_new = write_bytes
                    .get(index)
                    .ok_or_else(|| io::Error::other("page beyond final head"))?;
                events += 2;
                bytes = bytes
                    .checked_add(bytes_new)
                    .ok_or_else(|| io::Error::other("page logical bytes overflow"))?;
            }
        }
        Ok((events, bytes))
    }

    fn check_pages(
        &self,
        groups: &[[u64; 3]],
        old_events: u64,
        old_bytes: u64,
        write_bytes: &[u64],
        final_head: u64,
    ) -> io::Result<()> {
        let mut cursor = self.initial - self.seed;
        let mut previous_start = None;
        let mut previous_credit = None;
        for page in &self.pages {
            let [
                start,
                credit,
                target,
                after,
                through,
                events,
                logical,
                decoded,
            ] = *page;
            check(after == cursor, "page cursor chain")?;
            check(through > after && through <= target, "page coverage")?;
            check(through <= final_head, "page beyond final head")?;
            check(credit >= start, "page credit before start")?;
            let published = self
                .initial
                .checked_add(self.commits.partition_point(|c| c[1] <= start) as u64)
                .ok_or_else(|| io::Error::other("published head overflow"))?;
            check(target <= published, "future audit cut")?;
            let rows = through - after;
            check((1..=PAGE_ROWS).contains(&rows), "page row count")?;
            check(events > 0 && events <= EXAMINED, "page event count")?;
            check(
                decoded > 0 && logical <= decoded && decoded <= PAGE_DECODED,
                "page decoded bytes",
            )?;
            let (want_events, want_logical) =
                self.expected_rows(after, through, old_events, old_bytes, write_bytes)?;
            check(
                events == want_events && logical == want_logical,
                "page payload counts",
            )?;
            if let Some(previous) = previous_start {
                check(
                    start >= previous && start - previous >= PAGE_GAP_NS,
                    "page start interval",
                )?;
            }
            if let Some(previous) = previous_credit {
                check(start >= previous, "audit pages overlap")?;
            }
            previous_start = Some(start);
            previous_credit = Some(credit);
            cursor = through;
        }
        check(cursor == final_head, "drain did not reach the final head")?;
        if self.lane == "Inline" {
            for page in &self.pages {
                let (start, credit) = (page[0], page[1]);
                let at = groups.partition_point(|g| g[2] <= start);
                check(
                    groups.get(at).is_none_or(|g| g[1] >= credit),
                    "inline audit page overlaps foreground service",
                )?;
            }
        }
        Ok(())
    }
    pub fn analyze(&self, groups: &[[u64; 3]], row: &Value) -> io::Result<Value> {
        self.analyze_for(groups, row, true)
    }
    pub fn analyze_for(
        &self,
        groups: &[[u64; 3]],
        row: &Value,
        periodic: bool,
    ) -> io::Result<Value> {
        check(
            matches!(self.lane.as_str(), "Inline" | "Separate"),
            "unknown audit lane",
        )?;
        let sizes = profile(self.initial, self.seed)?;
        self.check_warm(sizes.0, sizes.1)?;
        let checked = self.check_groups(groups)?;
        self.finish(groups, row, periodic, sizes, checked)
    }
    fn finish(
        &self,
        groups: &[[u64; 3]],
        row: &Value,
        periodic: bool,
        sizes: (u64, u64),
        checked: (u64, u64, Vec<u64>),
    ) -> io::Result<Value> {
        let (old_events, old_bytes) = sizes;
        let (horizon, service, write_bytes) = checked;
        let row_service = num(row, "service_ns")?;
        check(row_service == service, "row service mismatch")?;
        let final_head = self
            .initial
            .checked_add(self.commits.len() as u64)
            .ok_or_else(|| io::Error::other("final head overflow"))?;
        let final_events = self
            .initial
            .checked_mul(old_events)
            .and_then(|base| {
                (self.commits.len() as u64)
                    .checked_mul(2)
                    .and_then(|added| base.checked_add(added))
            })
            .ok_or_else(|| io::Error::other("events overflow"))?;
        let new_bytes = write_bytes
            .iter()
            .try_fold(0u64, |sum, &b| sum.checked_add(b))
            .ok_or_else(|| io::Error::other("logical bytes overflow"))?;
        let final_logical = self
            .initial
            .checked_mul(old_bytes)
            .and_then(|n| n.checked_add(new_bytes))
            .ok_or_else(|| io::Error::other("logical bytes overflow"))?;
        if let Some(value) = row.get("logical") {
            check(
                value.as_u64() == Some(final_logical),
                "row logical mismatch",
            )?;
        }
        if let Some(value) = row.get("head") {
            check(value.as_u64() == Some(final_head), "row head mismatch")?;
        }
        if let Some(value) = row.get("events") {
            check(value.as_u64() == Some(final_events), "row event mismatch")?;
        }
        let copy_start = num(row, "copy_start_ns")?;
        let completion = num(row, "completion_ns")?;
        let physical = num(row, "copy_bytes")?;
        let (step_ns, max_step_ns) =
            self.check_steps(copy_start, completion, if periodic { physical } else { 0 })?;
        self.check_pages(groups, old_events, old_bytes, &write_bytes, final_head)?;

        let mut applied_at_horizon = self.initial - self.seed;
        let mut audit_ns = 0u64;
        let mut credited_pages = 0u64;
        let mut late_pages = 0u64;
        for page in &self.pages {
            audit_ns = audit_ns
                .checked_add(page[1] - page[0])
                .ok_or_else(|| io::Error::other("audit time overflow"))?;
            if page[1] <= horizon {
                applied_at_horizon = page[4];
                credited_pages += 1;
            } else {
                late_pages += 1;
            }
        }
        let live_target = self
            .initial
            .checked_add(self.commits.partition_point(|c| c[1] <= horizon) as u64)
            .ok_or_else(|| io::Error::other("live head overflow"))?;
        check(
            applied_at_horizon <= live_target,
            "credit beyond acknowledged head",
        )?;
        let end_debt = final_head - applied_at_horizon;
        let live_debt = live_target - applied_at_horizon;

        let mut events: Vec<(u64, u8, u64)> = Vec::new();
        for commit in &self.commits {
            if commit[1] <= horizon {
                events.push((commit[1], 1, commit[0]));
            }
        }
        for page in &self.pages {
            if page[1] <= horizon {
                events.push((page[1], 0, page[4]));
            }
        }
        events.sort_unstable_by_key(|event| event.0);
        let mut target = self.initial;
        let mut applied = self.initial - self.seed;
        let mut peak_lag = target - applied;
        let mut index = 0;
        while index < events.len() {
            let at = events[index].0;
            while index < events.len() && events[index].0 == at {
                let (_, kind, value) = events[index];
                if kind == 0 {
                    applied = applied.max(value);
                } else {
                    target = target.max(value);
                }
                index += 1;
            }
            peak_lag = peak_lag.max(target.saturating_sub(applied));
        }

        let verified: Vec<(u64, u64)> = self
            .pages
            .iter()
            .filter(|page| page[1] <= horizon)
            .map(|page| (page[4], page[1]))
            .collect();
        let verify_time = |sequence: u64| -> u64 {
            if sequence > applied_at_horizon {
                return horizon;
            }
            let position = verified.partition_point(|&(through, _)| through < sequence);
            verified
                .get(position)
                .map_or(horizon, |&(_, credit)| credit)
        };
        let mut max_age_ns = 0u64;
        for sequence in self.initial - self.seed + 1..=self.initial {
            max_age_ns = max_age_ns.max(verify_time(sequence));
        }
        for commit in &self.commits {
            if commit[1] <= horizon {
                let verified_at = verify_time(commit[0]);
                check(
                    verified_at >= commit[1],
                    "verification predates its protected reply",
                )?;
                max_age_ns = max_age_ns.max(verified_at - commit[1]);
            }
        }

        let drain_ns = self
            .pages
            .last()
            .map_or(0, |page| page[1].saturating_sub(horizon));
        let occupancy_ns = row_service
            .checked_add(if self.lane == "Inline" { audit_ns } else { 0 })
            .ok_or_else(|| io::Error::other("occupancy overflow"))?;
        let end_met = end_debt <= MAX_END_DEBT;
        let peak_met = peak_lag <= self.seed.saturating_add(MAX_PEAK_GROWTH);
        let age_met = max_age_ns <= MAX_AGE_NS;
        let audit_met = end_met && peak_met && age_met;
        let audited_events: u64 = self.pages.iter().map(|page| page[5]).sum();
        let audited_logical: u64 = self.pages.iter().map(|page| page[6]).sum();
        let audited_decoded: u64 = self.pages.iter().map(|page| page[7]).sum();

        Ok(json!({
            "audit_met": audit_met,
            "end_debt": end_debt,
            "live_debt": live_debt,
            "peak_lag": peak_lag,
            "max_age_ns": max_age_ns,
            "through": final_head,
            "pages": self.pages.len(),
            "audit_ns": audit_ns,
            "occupancy_ns": occupancy_ns,
            "steps": self.steps.len(),
            "step_ns": step_ns,
            "max_step_ns": max_step_ns,
            "drain_ns": drain_ns,
            "lane": self.lane.as_str(),
            "horizon_ns": horizon,
            "full_head": final_head,
            "live_head": live_target,
            "applied_head": applied_at_horizon,
            "credited_pages": credited_pages,
            "late_pages": late_pages,
            "service_ns": row_service,
            "events": audited_events,
            "logical_bytes": audited_logical,
            "decoded_bytes": audited_decoded,
            "copy_bytes": physical,
            "end_met": end_met,
            "peak_met": peak_met,
            "age_met": age_met
        }))
    }
}

#[cfg(test)]
#[path = "lookout/tests.rs"]
mod tests;
