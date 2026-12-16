//! Derive every expected prefix and preview charge from the common sealed control.
use super::*;
use inventory::window::{LIMIT_RANGES, Plan, replay};

pub(super) fn widths(n: usize, epoch: usize, limit: usize) -> Vec<u8> {
    (0..n)
        .map(|i| limit.min(n - i).min(epoch - i % epoch) as u8)
        .collect()
}

#[derive(Serialize)]
pub(super) struct Schedule {
    pub mode: &'static str,
    pub lengths: Vec<u64>,
    pub widths: Vec<u8>,
    pub loads: Loads,
    pub plan: Option<Plan>,
    pub preview_bytes: u64,
    pub repeated_preview_bytes: u64,
    pub marker: u64,
    pub backlog: usize,
    #[serde(skip)]
    id: StoreId,
    #[serde(skip)]
    layouts: Vec<Value>,
}

impl Schedule {
    pub fn new(mode: &'static str, id: StoreId, inv: &Inventory, backlog: usize) -> Result<Self> {
        let lengths = lengths(inv);
        let n = lengths.len();
        ensure(
            n > 0 && (1..=n).contains(&backlog),
            "invalid sealed backlog",
        )?;
        let widths = match mode {
            "balanced" => Vec::new(),
            "online" => vec![1; n],
            "window" => widths(n, backlog, LIMIT_RANGES),
            _ => return Err(GoalError::Invalid("unrecognized planning policy".into())),
        };
        let plan = (!widths.is_empty())
            .then(|| replay(mode, &lengths, &widths))
            .transpose()?;
        let preview_bytes = if mode == "window" {
            lengths
                .chunks(backlog)
                .map(|chunk| chunk[1..].iter().sum::<u64>())
                .sum()
        } else {
            0
        };
        let repeated_preview_bytes = widths
            .iter()
            .map(|&w| u64::from(w - 1) * oracle::PROOF)
            .sum();
        let marker = if plan.is_some() { 172 } else { MARKER };
        let mut loads = Loads::default();
        let mut bytes = 0;
        let mut masks = [0u64; 16];
        let mut layouts = Vec::new();
        for i in 0..=n {
            if i > 0 {
                let len = lengths[i - 1];
                bytes += len;
                let name = &inv.objects[i - 1].0;
                if let Some(p) = &plan {
                    let mask = p.masks[i - 1];
                    let h = len.div_ceil(2);
                    let slots = inventory::window::roles(name, mask)?;
                    masks[usize::from(mask)] += h;
                    loads.buckets[usize::from(mask & 7)] += h;
                    loads.ranges += 1;
                    loads.odd += len % 2;
                    for a in slots {
                        loads.slots[a] += h;
                        for b in slots {
                            if a != b {
                                loads.links[a][b] += h;
                            }
                        }
                    }
                } else {
                    loads.place(mode, name, len)?;
                }
            }
            let mut row = status(mode, id, (i * WIDTH) as u64, bytes, &loads);
            if plan.is_some() {
                row["mask_bytes"] = json!(masks);
                row["marker_bytes"] = json!(if i == 0 { 0 } else { marker });
            }
            layouts.push(row);
        }
        if let Some(p) = &plan {
            ensure(
                p.loads == masks
                    && p.slot_bytes == loads.slots
                    && p.links == loads.links
                    && p.peak == peak(&loads),
                "direct slot census differs from mask replay",
            )?;
        }
        Ok(Self {
            mode,
            lengths,
            widths,
            loads,
            plan,
            preview_bytes,
            repeated_preview_bytes,
            marker,
            backlog,
            id,
            layouts,
        })
    }

    pub fn layout(&self, end: usize, head: usize) -> Value {
        let mut row = self.layouts[end].clone();
        row["head"] = json!(head);
        row
    }

    pub fn counters(&self, v: &Value, start: usize, end: usize, head: usize) -> Result<()> {
        let value = |key: &str| {
            v[key]
                .as_u64()
                .ok_or_else(|| GoalError::Invalid("missing planner time".into()))
        };
        let time = value("planning_us")?;
        let max = value("max_planning_us")?;
        let count = if self.plan.is_some() { end - start } else { 0 };
        let after = start + count;
        let steps = self
            .plan
            .as_ref()
            .map_or(&[][..], |p| &p.decisions[start..after]);
        let slice = if count == 0 {
            &[][..]
        } else {
            &self.widths[start..after]
        };
        let lookups = if self.mode == "window" && self.backlog > 1 {
            count.saturating_sub(1)
        } else {
            0
        };
        let preview = if lookups > 0 {
            self.lengths[start + 1..end].iter().sum::<u64>()
        } else {
            0
        };
        let last = self
            .plan
            .as_ref()
            .and_then(|p| p.masks[start..after].last());
        let expected = json!({"store_id":self.id,"head":head,"external_through":end*WIDTH,
            "external_ranges":end,"mode":self.mode,"limit":match self.mode{"window"=>LIMIT_RANGES,"online"=>1,_=>0},
            "decisions":count,"visible_ranges":slice.iter().copied().map(u64::from).sum::<u64>(),
            "preview_ranges":lookups,"preview_bytes":preview,"max_visible":slice.iter().max().copied().unwrap_or(0),
            "max_backlog":count.min(self.backlog),"edits":steps.iter().sum::<u64>(),
            "planning_us":time,"max_planning_us":max,"last_visible":slice.last().copied().unwrap_or(0),"last_mask":last});
        ensure(
            max <= time && u128::from(time) <= u128::from(max) * count as u128 && v == &expected,
            "planner did not reproduce the sealed horizon, preview charges or selected mask",
        )
    }
}

pub(super) fn lengths(inv: &Inventory) -> Vec<u64> {
    inv.objects
        .iter()
        .map(|(_, end)| inv.sizes[*end as usize - 1].1)
        .collect()
}

#[derive(Default, Serialize, Debug, PartialEq, Eq)]
pub(super) struct Rebind {
    pub starts: u64,
    pub local_bytes: u64,
    pub external_bytes: u64,
    pub route_bytes: u64,
}

impl Rebind {
    pub fn price(s: &Schedule, marker: u64, reference: u64) -> Self {
        if s.backlog == 1 {
            return Self::default();
        }
        let mut bill = Self::staged(&s.lengths, s.backlog, marker);
        bill.route_bytes += 7 * reference * (bill.starts / 2);
        bill
    }

    fn staged(lengths: &[u64], backlog: usize, marker: u64) -> Self {
        // Price cold boundary reads, not a scan. The initial empty open is common.
        let mut bill = Self::default();
        for i in (0..lengths.len()).step_by(backlog) {
            let last = (i + backlog).min(lengths.len()) - 1;
            bill.local_bytes += lengths[last];
            if i == 0 {
                bill.starts += 1;
                bill.local_bytes += lengths[0];
                bill.route_bytes += 16 * 112;
            } else {
                bill.starts += 2;
                let cold_pair = lengths[0].div_ceil(2) + lengths[i - 1].div_ceil(2);
                bill.external_bytes += 4 * cold_pair;
                bill.route_bytes += 2 * 16 * (268 + marker) + 7 * oracle::PROOF;
            }
        }
        bill
    }

    pub fn bytes(&self) -> u64 {
        self.local_bytes + self.external_bytes + self.route_bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn horizons_end_at_every_cold_drain_including_the_short_tail() {
        assert_eq!(widths(12, 5, 3), [3, 3, 3, 2, 1, 3, 3, 3, 2, 1, 2, 1]);
        assert_eq!(widths(10, 1, 9), [1; 10]);
        assert_eq!(widths(11, 11, 9), [9, 9, 9, 8, 7, 6, 5, 4, 3, 2, 1]);
    }

    #[test]
    fn opening_a_second_epoch_pays_for_both_prior_boundaries_twice() {
        let bill = Rebind::staged(&[103, 104, 107, 540], 3, 172);
        assert_eq!(bill.starts, 3);
        assert_eq!(bill.external_bytes, 4 * (52 + 54));
        assert_eq!(bill.local_bytes, 103 + 107 + 540);
        assert_eq!(bill.route_bytes, 16 * 112 + 32 * 440 + 7 * 332);
        assert_eq!(bill.bytes(), 16 * 112 + 32 * 440 + 7 * 332 + 424 + 750);
    }
}
