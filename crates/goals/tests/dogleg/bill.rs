use super::{
    CHILDREN, DAY, SLOTS, WEEK,
    ledger::{Params, RECEIPT_CHECKS},
    planes::{self, Code, Fixed, TRIANGLES, UNIT},
};
use serde_json::{Value, json};

const PROBE: u128 = 512 * RECEIPT_CHECKS * UNIT;

#[derive(Clone, Copy)]
struct Layout(u8, Code, Code, Code);

impl Layout {
    fn report(self) -> Value {
        json!([self.0, self.1.name(), self.2.name(), self.3.name()])
    }
    fn pair(self) -> u128 {
        self.1.output(512) + self.2.output(512)
    }
}

#[derive(Default)]
struct Best {
    trials: usize,
    fits: usize,
    best: Option<(u128, Layout)>,
    headroom: Option<(u128, u128, Layout)>,
}

impl Best {
    fn add(&mut self, rate: u128, layout: Layout, cap: u128) {
        self.trials += 1;
        if self.best.is_none_or(|(b, _)| b > rate) {
            self.best = Some((rate, layout));
        }
        if rate <= cap {
            self.fits += 1;
            let n = (cap - rate) / layout.pair();
            if self.headroom.is_none_or(|(old, ..)| n > old) {
                self.headroom = Some((n, rate, layout));
            }
        }
    }
    fn report(self, cap: u128) -> Value {
        let (cost, layout) = self.best.unwrap();
        let headroom = self.headroom.map(|(n, rate, who)| {
            let bill = rate + n * who.pair();
            assert!(bill <= cap && bill + who.pair() > cap);
            json!({"pairs":n,"layout":who.report(),"last_bps":bill.div_ceil(UNIT),
                "next_bps":(bill+who.pair()).div_ceil(UNIT)})
        });
        json!({"peak_bps":cost.div_ceil(UNIT),"layout":layout.report(),"fits":self.fits,
            "layouts":self.trials,"margin_bps":(cap/UNIT) as i64-cost.div_ceil(UNIT) as i64,
            "extra_pairs_per_week":headroom})
    }
}

pub fn price(p: &Params, f: &Fixed, width: u128) -> Value {
    let capacity = SLOTS * CHILDREN;
    let parents = f.n.div_ceil(capacity);
    let leaves = f.n.div_ceil(SLOTS);
    let sectors = parents + leaves;
    assert!(sectors * 512 + width * f.n <= 144 * f.n + 512);
    // Bobbin's u32/u32 handle cannot simply be carried over. Check
    // the field widths for densely numbered parents in the same 8 B.
    let bits = |count: u128| u128::BITS - (count - 1).leading_zeros();
    let handle = [bits(parents), bits(capacity)];
    assert!(handle[0] > 32 && handle[0] + handle[1] <= 64);
    let offered = WEEK - DAY;
    let group = 1 + DAY / parents;
    let forced = offered.div_ceil(group);
    assert_eq!(group, 1);
    let codes = planes::codes(true);
    let stock = |count: u128| {
        codes
            .iter()
            .map(|c| c.retained(p, count * 512))
            .collect::<Vec<_>>()
    };
    let directory = stock(parents);
    let membership = stock(leaves);
    let tape = codes
        .iter()
        .map(|c| c.retained(p, width * f.n))
        .collect::<Vec<_>>();
    let mut independent = Best::default();
    let mut aligned = Best::default();
    let mut rotated = Best::default();
    let mut scattered = Best::default();
    let mut cheapest_limit: Option<(u128, u128, Layout)> = None;
    for (di, &dir) in codes.iter().enumerate() {
        for (mi, &leaf) in codes.iter().enumerate() {
            let old: [u128; 5] = std::array::from_fn(|j| directory[di][j] + membership[mi][j]);
            let growth =
                dir.output(WEEK.div_ceil(capacity) * 512) + leaf.output(WEEK.div_ceil(SLOTS) * 512);
            let paired = dir.id == leaf.id && dir.id <= TRIANGLES;
            let reads: [u128; 5] =
                std::array::from_fn(|j| (dir.probes[j] + leaf.probes[j]) * PROBE);
            for (ai, &answer) in codes.iter().enumerate() {
                let steady = growth + answer.output(WEEK * width) + f.nav;
                let hot = answer.output(offered * width) + f.nav;
                let base: [u128; 5] = std::array::from_fn(|j| old[j] + tape[ai][j]);
                for &(mask, other) in &f.without_receipts {
                    let layout = Layout(mask, dir, leaf, answer);
                    let (mut plain, mut equal, mut shifted) = (0, 0, 0);
                    for j in 0..5 {
                        let sum = other[j] + base[j];
                        plain = plain.max(sum);
                        equal = equal.max(sum + reads[j]);
                        if paired {
                            // Same direction and same four sites. Within
                            // the line only one of the two edges can fail.
                            shifted = shifted.max(sum + (dir.probes[j] + 1) * PROBE);
                        }
                    }
                    independent.add(equal + steady, layout, f.cap);
                    if paired {
                        aligned.add(equal + steady, layout, f.cap);
                        rotated.add(shifted + steady, layout, f.cap);
                    }
                    // No probe charge at all: an independent stress on
                    // changed units, not a sum of unrelated maxima.
                    let b = plain + hot;
                    scattered.add(b + layout.pair() * forced, layout, f.cap);
                    if b <= f.cap {
                        let count = (f.cap - b) / layout.pair();
                        if cheapest_limit.is_none_or(|(old, ..)| count > old) {
                            cheapest_limit = Some((count, b, layout));
                        }
                    }
                }
            }
        }
    }
    assert_eq!(independent.trials, 31 * 44 * 44 * 44);
    assert_eq!(rotated.trials, 31 * 31 * 44);
    let limit = cheapest_limit.map(|(n, b, l)| {
        let last = b + l.pair() * n;
        assert!(last <= f.cap && last + l.pair() > f.cap);
        json!({"pairs":n,"layout":l.report(),"last_bps":last.div_ceil(UNIT),
            "next_bps":(last+l.pair()).div_ceil(UNIT),"necessary_group":offered.div_ceil(n)})
    });
    json!({"capsule_bytes":width,"parents":parents,"leaves":leaves,"handle_bits":handle,
        "parent_seals_one_copy":parents*32,"independent":independent.report(f.cap),
        "aligned":aligned.report(f.cap),"rotated":rotated.report(f.cap),
        "first_outputs":forced,"free_probes_scattered":scattered.report(f.cap),
        "free_probes_limit":limit})
}
