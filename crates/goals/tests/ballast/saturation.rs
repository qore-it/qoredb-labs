//! A complete core consumes all of its own slots even with free reorientation.
use super::{DAY, WEEK, logs};
use serde_json::{Value, json};

pub const RAM: u128 = 2_048_000_000_000;

#[derive(Clone, Copy)]
pub struct Load {
    pub slots: u128,
    pub old: u128,
    pub stock: u128,
    pub target: u128,
    pub n: u128,
    leaves: [u128; 2],
    offered: [u128; 2],
}

impl Load {
    pub fn new(n: u128, slots: u128, old: u128, split: bool) -> Self {
        assert!(old * 2 > slots && old < slots);
        assert!(n.is_multiple_of(1801) && WEEK.is_multiple_of(1801));
        let mix = if split { [1351, 450] } else { [1801, 0] };
        let core = 4 * slots * slots;
        let leaves = mix.map(|m| (n / 1801 * m).saturating_sub(core) / old);
        let offered = std::array::from_fn(|i| leaves[i].min(WEEK / 1801 * mix[i]));
        let live = if split { 2 } else { 1 };
        let count: u128 = leaves.iter().sum();
        let target: u128 = offered.iter().sum();
        let unused = n - live * core - count * old;
        assert!(unused < live * old && target > DAY);
        assert!(count + live * 4 * slots + 2 * (unused + WEEK - target) < 1 << 64);
        assert!(n + WEEK < 1 << 48);
        let stock = count + live * 4 * slots;
        // Ignore spare names from the partial final leaves.
        assert!(stock >= n.div_ceil(slots));
        Self {
            slots,
            old,
            stock,
            target,
            n,
            leaves,
            offered,
        }
    }

    pub fn outputs(self, pending: u128) -> u128 {
        let forced = self.target.saturating_sub(pending);
        let spare = forced * (self.slots - self.old - 1);
        forced
            + (WEEK - pending - forced)
                .saturating_sub(spare)
                .div_ceil(self.slots)
    }

    // Exempt e individual assignments from endpoint capacity, even at
    // zero storage cost. One missing core edge frees at most one slot.
    pub fn waived(self, e: u128) -> (u128, u128) {
        let stock = self
            .stock
            .saturating_sub(e)
            .max((self.n - e).div_ceil(self.slots));
        let forced = self.target.saturating_sub(DAY + e);
        let spare = forced * (self.slots - self.old - 1);
        let outputs = forced
            + (WEEK - DAY)
                .saturating_sub(e + forced + spare)
                .div_ceil(self.slots);
        (stock, outputs)
    }

    pub fn report(self) -> Value {
        let pages = self.stock + self.outputs(DAY);
        let bits = u128::BITS - (pages - 1).leading_zeros();
        json!({"capacity":self.slots,"old_per_leaf":self.old,
            "leaves":self.leaves,"targeted":self.offered,"other_fresh":WEEK-self.target,
            "cold_targets":self.target-DAY,"stock":self.stock,
            "outputs":self.outputs(DAY),"drain_outputs":self.outputs(0),
            "first_week_page_bits_no_reuse":bits,"literal_locator_bytes":51*self.stock,
            "seals_alone":32*self.stock})
    }

    pub fn transfer(self, h: u128) -> Transfer {
        assert_eq!(self.slots, self.old + 1);
        assert!(h <= self.target);
        let left = [h.saturating_sub(self.offered[1]), h.min(self.offered[0])];
        let names = self.leaves.map(|v| v * self.old);
        let remaining = left.map(|x| {
            let hot = [x, h - x];
            std::array::from_fn(|i| names[i] - self.old * (self.offered[i] - hot[i]))
        });
        // The factorial product increases away from the balanced
        // division of the remainder. Maximize at a feasible endpoint.
        let worst = remaining
            .into_iter()
            .max_by_key(|v: &[u128; 2]| v[0].abs_diff(v[1]))
            .unwrap();
        assert_eq!(
            names.iter().sum::<u128>() - worst.iter().sum::<u128>(),
            self.old * (self.target - h)
        );
        let numerator = names.map(factorial);
        let denominator = worst.map(factorial);
        let lower: i128 = (0..2).map(|i| numerator[i].0 - denominator[i].1).sum();
        let upper: i128 = (0..2).map(|i| numerator[i].1 - denominator[i].0).sum();
        let (lo, hi) = logs::ln(2);
        assert!(0 < lower && lower <= upper);
        let bits = (lower as u128).div_ceil(hi as u128);
        let ceiling = (upper as u128).div_ceil(lo as u128);
        assert!(((bits - 1) as i128) * hi < lower && (bits as i128) * hi >= lower);
        assert!(bits <= ceiling && ceiling - bits < 256);
        let bytes = bits.div_ceil(8).saturating_sub(RAM);
        assert!(bytes > 0 && 8 * (RAM + bytes - 1) < bits && bits <= 8 * (RAM + bytes));
        Transfer {
            bytes,
            report: json!({"permuted":names,"unseen_at_extremes":remaining,
            "maximizing_unseen":worst,"required_bits":bits,"bound_upper_bits":ceiling,
            "memory_bytes":RAM,"after_ram_bytes":bytes,
            "after_ram_sector_equivalents":bytes.div_ceil(512)}),
        }
    }
}

pub struct Transfer {
    pub bytes: u128,
    pub report: Value,
}

fn factorial(n: u128) -> (i128, i128) {
    if n < 2 {
        return (0, 0);
    }
    let (low, high) = logs::ln(n);
    let minus = (n - 1) as i128 * logs::SCALE as i128;
    (n as i128 * low - minus, (n + 1) as i128 * high - minus)
}

pub fn controls() -> Value {
    let mut cases = 0;
    for a in 1..=10u128 {
        for b in 0..=10u128 {
            for x in 0..=a {
                for y in 0..=b {
                    for h in 0..=x + y {
                        let score = |i| {
                            (1..=a - x + i).product::<u128>()
                                * (1..=b - y + (h - i)).product::<u128>()
                        };
                        let (l, r) = (h.saturating_sub(y), h.min(x));
                        assert_eq!((l..=r).map(score).max(), Some(score(l).max(score(r))));
                        cases += 1;
                    }
                }
            }
        }
    }
    let mut oriented = 0;
    for b in [28, 36] {
        let mut counts = vec![0; 4 * b];
        for i in 0..2 * b {
            for j in 0..2 * b {
                counts[if (i + j) % (2 * b) < b { i } else { 2 * b + j }] += 1;
                oriented += 1;
            }
        }
        assert!(counts.iter().all(|&v| v == b));
    }
    json!({"deferral_maxima":cases,"cyclic_core_edges":oriented})
}
