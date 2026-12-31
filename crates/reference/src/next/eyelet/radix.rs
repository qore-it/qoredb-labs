//! Deterministic, std-only pricing control for a persistent radix-4 selector.
//!
//! Fixed triples only: each immutable JSON pack holds three decisions and is
//! numbered from zero. A level-1 leaf holds up to four compact 45 B locator
//! entries (position is implicit in the fixed triples). Higher nodes hold up
//! to four 52 B child links. Each node has a 38 B header and only populated
//! slots, so its size is dense and variable. Shape depends only on the pack
//! count and height; no retained directory of locators is simulated.

use std::collections::BTreeSet;

const HEADER: u64 = 38;
const LEAF_ENTRY: u64 = 45;
const INNER_LINK: u64 = 52;
const WIDTH: u64 = 4;

#[derive(Default)]
pub(in crate::next) struct Radix {
    packs: u64,
    lookup_visits: u64,
    append_visits: u64,
    read_bytes: u64,
    shared_reads: u64,
    shared_bytes: u64,
    writes: u64,
    write_bytes: u64,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(in crate::next) struct Bill {
    pub packs: u64,
    pub height: u64,
    pub live_bytes: u64,
    pub lookup_visits: u64,
    pub append_visits: u64,
    pub read_bytes: u64,
    pub shared_reads: u64,
    pub shared_bytes: u64,
    pub writes: u64,
    pub write_bytes: u64,
}

impl Radix {
    /// Record selected lookups against the previous root, then optionally
    /// publish one added pack. `positions` are 1-based pack lookups; a
    /// position with no entry is skipped with no cold read or scan.
    pub(in crate::next) fn observe(&mut self, positions: &[u64], append: bool) {
        let packs = self.packs;
        let height = height_for(packs);
        let mut seen = BTreeSet::new();

        if height > 0 {
            for &position in positions {
                let Some(pack) = position.checked_sub(1) else {
                    continue;
                };
                if pack >= packs {
                    continue;
                }
                for level in (1..=height).rev() {
                    let index = (pack as u128 / pow4(level)) as u64;
                    let bytes = node_bytes(level, index, packs);
                    self.lookup_visits += 1;
                    self.read_bytes += bytes;
                    if seen.insert((level, index)) {
                        self.shared_reads += 1;
                        self.shared_bytes += bytes;
                    }
                }
            }
        }

        if !append {
            return;
        }

        if packs == 0 {
            // First pack is a level-1 root leaf; no existing node is read.
            self.writes += 1;
            self.write_bytes += node_bytes(1, 0, 1);
            self.packs = 1;
            return;
        }

        let new_packs = packs.checked_add(1).expect("radix address exhausted");
        let capacity = pow4(height);
        if packs as u128 == capacity {
            // Height growth: the paid root descriptor already identifies the
            // old root, so it stays untouched and every new path level is
            // emitted. No existing node page is read.
            for level in 1..=height + 1 {
                let index = (packs as u128 / pow4(level)) as u64;
                self.writes += 1;
                self.write_bytes += node_bytes(level, index, new_packs);
            }
        } else {
            // Path copy: read only existing nodes on the old path, then emit
            // full changed nodes along the new path. A node read more than
            // once in this publication counts once in shared input totals.
            for level in 1..=height {
                let block = pow4(level);
                let index = (packs as u128 / block) as u64;
                if (index as u128) * block < packs as u128 {
                    let bytes = node_bytes(level, index, packs);
                    self.append_visits += 1;
                    self.read_bytes += bytes;
                    if seen.insert((level, index)) {
                        self.shared_reads += 1;
                        self.shared_bytes += bytes;
                    }
                }
            }
            for level in 1..=height {
                let index = (packs as u128 / pow4(level)) as u64;
                self.writes += 1;
                self.write_bytes += node_bytes(level, index, new_packs);
            }
        }
        self.packs = new_packs;
    }

    /// Return the current shape and interval work totals, resetting only the
    /// work counters. Bytes are literal node bytes; the caller derives 4 KiB
    /// block charges and append readback verification from the emitted nodes.
    pub(in crate::next) fn finish(&mut self) -> Bill {
        let bill = Bill {
            packs: self.packs,
            height: height_for(self.packs),
            live_bytes: live_bytes(self.packs),
            lookup_visits: self.lookup_visits,
            append_visits: self.append_visits,
            read_bytes: self.read_bytes,
            shared_reads: self.shared_reads,
            shared_bytes: self.shared_bytes,
            writes: self.writes,
            write_bytes: self.write_bytes,
        };
        self.lookup_visits = 0;
        self.append_visits = 0;
        self.read_bytes = 0;
        self.shared_reads = 0;
        self.shared_bytes = 0;
        self.writes = 0;
        self.write_bytes = 0;
        bill
    }
}

fn pow4(level: u64) -> u128 {
    4u128.pow(level as u32)
}

fn height_for(packs: u64) -> u64 {
    if packs == 0 {
        return 0;
    }
    let mut capacity = WIDTH as u128;
    let mut height = 1;
    while capacity < packs as u128 {
        capacity *= WIDTH as u128;
        height += 1;
    }
    height
}

fn node_bytes(level: u64, index: u64, packs: u64) -> u64 {
    let block = pow4(level);
    let start = index as u128 * block;
    let remaining = (packs as u128).saturating_sub(start).min(block);
    if level == 1 {
        let entries = remaining.min(WIDTH as u128) as u64;
        HEADER + LEAF_ENTRY * entries
    } else {
        let child_span = block / WIDTH as u128;
        let children = remaining.div_ceil(child_span).min(WIDTH as u128) as u64;
        HEADER + INNER_LINK * children
    }
}

fn live_bytes(packs: u64) -> u64 {
    if packs == 0 {
        return 0;
    }
    let height = height_for(packs);
    let packs = packs as u128;
    let mut total = 0u128;
    for level in 1..=height {
        let block = pow4(level);
        let slot = (if level == 1 { LEAF_ENTRY } else { INNER_LINK }) as u128;
        let full_bytes = HEADER as u128 + slot * WIDTH as u128;
        let full = packs / block;
        let remainder = packs % block;
        total += full * full_bytes;
        if remainder > 0 {
            let child_span = if level == 1 { 1 } else { block / WIDTH as u128 };
            let children = remainder.div_ceil(child_span);
            total += HEADER as u128 + slot * children;
        }
    }
    total.try_into().expect("radix byte meter overflow")
}

#[cfg(test)]
mod tests;
