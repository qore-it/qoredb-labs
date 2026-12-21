use super::*;

fn release(accepted: u8, applied: u8) -> bool {
    accepted == 3 && applied == 3
}

pub(super) fn release_checks() -> Result<(u64, u64, u64, u64)> {
    let mut released = 0;
    for acceptance in 0..4 {
        for application in 0..4 {
            released += u64::from(release(acceptance, application));
        }
    }
    let mut sequences = 0;
    let mut prefixes = 0;
    let mut early = 0;
    for events in orders() {
        let mut votes = 0;
        let mut applied = 0;
        for (step, event) in events.into_iter().enumerate() {
            match event {
                0 | 1 => votes |= 1 << event,
                _ if votes == 3 => applied |= 1 << (event - 2),
                _ => early += 1,
            }
            ensure(
                !release(votes, applied) || step == 3,
                "exposure before both applications",
            )?;
            prefixes += 1;
        }
        // A premature application was refused. Recover from the accepted contents.
        for voter in 0..2 {
            ensure(votes == 3, "incomplete protected pair")?;
            applied |= 1 << voter;
        }
        ensure(release(votes, applied), "failed to release after recovery")?;
        sequences += 1;
    }
    ensure(
        released == 1 && sequences == 24 && prefixes == 96 && early == 32,
        "release coverage",
    )?;
    Ok((16, released, sequences, prefixes))
}

#[derive(Default, Clone, Copy, PartialEq, Eq)]
struct Open {
    slots: [bool; 9],
    used: u8,
}

impl Open {
    fn add(&mut self, mask: u16) -> Attempt<()> {
        let mut next = *self;
        for (index, slot) in next.slots.iter_mut().enumerate() {
            if !*slot && mask & (1 << index) != 0 {
                if next.used >= 8 {
                    return Err(Refusal::Unavailable);
                }
                *slot = true;
                next.used += 1;
            }
        }
        *self = next;
        Ok(())
    }

    fn retire(&mut self, index: usize) {
        if std::mem::take(&mut self.slots[index]) {
            self.used -= 1;
        }
    }
}

#[derive(Default)]
pub(super) struct WindowCounts {
    pub masks: u64,
    pub transitions: u64,
    pub accepted: u64,
    pub rejected: u64,
    pub reset: u64,
    pub max_union: usize,
}

pub(super) fn window_checks() -> Result<WindowCounts> {
    let mut stats = WindowCounts::default();
    // The previous union is a sufficient state: exhaust every possible next category.
    for previous in 0..511u16 {
        let mut base = Open::default();
        base.add(previous).map_err(refused)?;
        stats.masks += 1;
        for incoming in 0..512u16 {
            let mut next = base;
            let result = next.add(incoming);
            let union = previous | incoming;
            let n = union.count_ones();
            stats.transitions += 1;
            if n > 8 {
                ensure(
                    result == Err(Refusal::Unavailable) && next == base,
                    "partial ninth-slot admission",
                )?;
                stats.rejected += 1;
                if previous.count_ones() == 8 && incoming.count_ones() == 1 {
                    next.retire(previous.trailing_zeros() as usize);
                    next.add(incoming).map_err(refused)?;
                    ensure(next.used == 8, "closed slot not reusable")?;
                    stats.reset += 1;
                }
            } else {
                ensure(
                    result == Ok(())
                        && u32::from(next.used) == n
                        && next
                            .slots
                            .iter()
                            .enumerate()
                            .all(|(i, &on)| on == (union & (1 << i) != 0)),
                    "union lost or double counted a position",
                )?;
                stats.accepted += 1;
                stats.max_union = stats.max_union.max(n as usize);
            }
        }
    }
    ensure(
        stats.masks == 511
            && stats.transitions == 511 * 512
            && stats.max_union == 8
            && stats.rejected == 3u64.pow(9) - 512
            && stats.reset == 9,
        "window coverage",
    )?;
    Ok(stats)
}
