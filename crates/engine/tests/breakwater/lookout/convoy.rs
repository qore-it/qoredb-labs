//! Convoy audit walk: accepted cohort writes plus the mooring slot 7 change.
use super::*;

const CONVOY_STARTS: [u64; 4] = [1, 5, 6, 8];
const CONVOY_WIDTHS: [u64; 4] = [4, 1, 2, 1];

fn convoy_mask(block: u64) -> u64 {
    match block % 4 {
        0 | 2 => 0b1111,
        1 if block % 16 == 1 => 0b0101,
        1 => 0b1111,
        _ => 0b0001,
    }
}

fn convoy_key(block: u64, member: u64, joint: u64) -> String {
    let shape = block % 4;
    let p = if shape == 3 { 0 } else { member };
    let p = if shape == 2 && joint == 1 {
        (p + 1) % 4
    } else {
        p
    };
    let (p, member) = if joint == 0 && (shape == 3 || (block % 16 == 1 && member == 1)) {
        (0, 0)
    } else {
        (p, member)
    };
    format!("site/{:04}/x/{block}/{member}/{joint}", 1024 * p)
}

fn convoy_change_bytes(block: u64, member: u64, slot: u64) -> u64 {
    let mut sum = 0;
    for joint in 0..2 {
        let key = convoy_key(block, member, joint);
        sum += format!("mooring {slot} {key} {}", "abc ".repeat(64)).len() as u64;
    }
    sum
}

impl Walk {
    fn check_groups_convoy(&self, groups: &[[u64; 3]]) -> io::Result<(u64, u64, Vec<u64>)> {
        check(
            !groups.is_empty() && groups.len().is_multiple_of(4),
            "group count",
        )?;
        let blocks = (groups.len() / 4) as u64;
        let offers = blocks
            .checked_mul(8)
            .ok_or_else(|| io::Error::other("offer count overflow"))?;
        let horizon = offers
            .checked_mul(PERIOD_NS)
            .ok_or_else(|| io::Error::other("horizon overflow"))?;
        let mut previous_reply = 0;
        let mut service = 0u64;
        let mut scheduled = Vec::new();
        for (index, group) in groups.iter().enumerate() {
            let block = (index / 4) as u64;
            let slot = index % 4;
            let first = block * 8 + CONVOY_STARTS[slot];
            let width = CONVOY_WIDTHS[slot];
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
            if slot == 0 {
                let mask = convoy_mask(block);
                for member in 0..4u64 {
                    if mask & (1 << member) != 0 {
                        let offer = block * 8 + member + 1;
                        let bytes = convoy_change_bytes(block, member, offer);
                        scheduled.push((reply, bytes));
                    }
                }
            } else if slot == 2 {
                let mooring = block * 8 + 7;
                scheduled.push((reply, change_bytes(mooring)));
            }
        }
        check(self.commits.len() == scheduled.len(), "commit count")?;
        let mut previous_commit = 0;
        let mut write_bytes = Vec::with_capacity(scheduled.len());
        for (index, (commit, &(reply, bytes))) in self.commits.iter().zip(&scheduled).enumerate() {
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
            write_bytes.push(bytes);
        }
        Ok((horizon, service, write_bytes))
    }

    pub fn analyze_convoy(&self, groups: &[[u64; 3]], row: &Value) -> io::Result<Value> {
        check(self.lane == "Separate", "convoy needs the Separate audit")?;
        let sizes = profile(self.initial, self.seed)?;
        self.check_warm(sizes.0, sizes.1)?;
        let checked = self.check_groups_convoy(groups)?;
        self.finish(groups, row, true, sizes, checked)
    }
}

#[cfg(test)]
#[path = "convoy_scale_tests.rs"]
mod scale_tests;
#[cfg(test)]
#[path = "convoy_tests.rs"]
mod tests;
