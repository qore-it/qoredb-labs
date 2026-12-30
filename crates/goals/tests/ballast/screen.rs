use super::{
    DAY, WEEK,
    ledger::Params,
    planes::{self, Code, Fixed, UNIT, scaled},
    pressure::Pressure,
    saturation::Load,
};
use serde_json::{Value, json};

pub fn rate(v: u128) -> u128 {
    v.div_ceil(UNIT)
}

// Optimistic exclusion: minimize stock and new protection independently,
// with free old/new coexistence, free queries and zero conversion costs.
pub struct Prices {
    base: u128,
    nav: u128,
    cap: u128,
    kept: u128,
    output: u128,
}

impl Prices {
    pub fn new(p: &Params, f: &Fixed) -> Self {
        let kept = Code::new(planes::TRIANGLES + 9).retained(p, 1)[0];
        let output = Code::new(planes::TRIANGLES + 14).output(1);
        for c in planes::codes(true) {
            assert!(c.retained(p, 1).iter().all(|&v| v >= kept));
            assert!(c.output(1) >= output);
        }
        let base = f
            .without_receipts
            .iter()
            .map(|(_, v)| *v.iter().max().unwrap())
            .min()
            .unwrap()
            + f.nav;
        Self {
            base,
            nav: f.nav,
            cap: f.cap,
            kept,
            output,
        }
    }

    fn cost(&self, stock: u128, writes: u128) -> u128 {
        self.base + self.kept * stock + self.output * writes
    }

    fn membership(&self, n: u128, pages: u128, outputs: u128, h: u128) -> u128 {
        self.cost(88 * n + 512 * pages, 88 * (WEEK - h) + 512 * outputs)
    }

    fn stress(&self, l: Load, h: u128) -> u128 {
        self.membership(l.n, l.stock, l.outputs(h), h)
    }

    fn first_fit(&self, max: u128, price: impl Fn(u128) -> u128) -> Value {
        let (mut lo, mut hi) = (0, max);
        if price(lo) <= self.cap {
            return json!({"first":lo,"bps":rate(price(lo))});
        }
        if price(hi) > self.cap {
            return Value::Null;
        }
        while hi - lo > 1 {
            let mid = (lo + hi) / 2;
            if price(mid) > self.cap {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let (a, b) = (price(lo), price(hi));
        assert!(a > self.cap && b <= self.cap && hi == lo + 1);
        json!({"first":hi,"bps":rate(b),"previous_bps":rate(a)})
    }

    pub fn pressure(&self, n: u128, b: u128, v: &Pressure) -> Value {
        let steady = |h: u128| self.membership(n, n.div_ceil(b), (WEEK - h).div_ceil(b), h);
        let sidecar = steady(DAY) + self.output * 512 * v.sectors;
        let tape = steady(DAY) + self.output * 512 * v.answers;
        let wide = steady(DAY) + 8 * (self.kept * n + self.output * (WEEK - DAY));
        let early = steady(DAY) + 8 * self.kept * v.prefix;
        let drain = steady(0) + self.output * 512 * v.drained;
        assert!(sidecar <= tape && early <= wide && sidecar <= drain);
        json!({"pressure":v.report,"free_probe_bps":rate(steady(DAY)),
            "sidecar_write_bps":rate(self.output*512*v.sectors),
            "with_sidecar_bps":rate(sidecar),"with_tape_rewrite_bps":rate(tape),
            "with_sidecar_drain_bps":rate(drain),"wide_all_bps":rate(wide),
            "wide_prefix_only_bps":rate(early),"one_direct_with_sidecar_bps":rate(sidecar+scaled(512*WEEK,604800)),
            "two_direct_with_sidecar_bps":rate(sidecar+scaled(1024*WEEK,604800)),
            "post_week_sidecar_bytes":512*v.sectors})
    }

    fn leaf(&self, l: Load) -> Value {
        let fixed = self.stress(l, DAY);
        let waive = |e| {
            let (s, o) = l.waived(e);
            self.membership(l.n, s, o, DAY)
        };
        assert_eq!(fixed, waive(0));
        let first = self.first_fit(WEEK - DAY, waive);
        let hot = self.first_fit(WEEK, |h| self.stress(l, h));
        let output_room = self
            .cap
            .checked_sub(self.membership(l.n, l.stock, 0, DAY))
            .map(|r| {
                let count = r / (512 * self.output);
                let at = |x| self.membership(l.n, l.stock, x, DAY);
                assert!(at(count) <= self.cap && at(count + 1) > self.cap);
                let step = l.outputs(DAY) * self.output;
                let unit = r / step;
                let before_output = self.cap - r;
                assert!(
                    before_output + unit * step <= self.cap
                        && before_output + (unit + 1) * step > self.cap
                );
                json!({"last":count,"last_bps":rate(at(count)),"next_bps":rate(at(count+1)),
                    "max_uniform_bytes":unit,"max_bytes_bps":rate(before_output+unit*step),
                    "next_byte_bps":rate(before_output+(unit+1)*step)})
            });
        json!({"load":l.report(),"bps":rate(fixed),"no_clock_bps":rate(fixed-self.nav),
            "perfect_stock_bps":rate(self.membership(l.n,l.n.div_ceil(l.slots),l.outputs(DAY),DAY)),
            "drain_bps":rate(self.stress(l,0)),"first_free_exceptions":first,
            "first_pending":hot,"affordable_outputs":output_room,
            "margin_bps":rate(self.cap) as i64-rate(fixed) as i64})
    }

    pub fn challenge(&self, n: u128, b: u128) -> Value {
        let full = |split| {
            let l = Load::new(n, b, b - 1, split);
            let base = self.stress(l, DAY);
            let t = l.transfer(DAY);
            let read = scaled(t.bytes, 604800);
            let input = scaled(512 * (l.target - DAY), 604800);
            assert!(read < input);
            let avoid = (base + read).saturating_sub(self.cap);
            let reused = (base <= self.cap).then(|| avoid.div_ceil(scaled(1, 604800)));
            if let Some(x) = reused {
                let left = |m| base + scaled(t.bytes - m, 604800);
                assert!(left(x) <= self.cap && (x == 0 || left(x - 1) > self.cap));
            }
            json!({"service":self.leaf(l),"transfer":t.report,"additional_input_bps":rate(read),
                "total_if_no_reuse_bps":rate(base+read),
                "total_if_one_input_per_changed_leaf_bps":rate(base+input),
                "min_reused_bytes_if_possible":reused,
                "no_clock_no_reuse_bps":rate(base+read-self.nav)})
        };
        let majority = Load::new(n, b, b / 2 + 1, true);
        assert!(2 * (majority.old - 1) <= b && majority.target == WEEK);
        json!({"slots":b,"full_two_scopes":full(true),"full_one_scope":full(false),
            "first_majority":self.leaf(majority)})
    }

    pub fn widths(&self, n: u128) -> Value {
        let rows = (20..=80)
            .map(|b| {
                let l = Load::new(n, b, b - 1, true);
                let main = self.stress(l, DAY);
                let mixed = self.stress(Load::new(n, b, b / 2 + 1, true), DAY);
                let paid = main + scaled(l.transfer(DAY).bytes, 604800);
                (b, [main, paid, mixed])
            })
            .collect::<Vec<_>>();
        let threshold = |i: usize| {
            let Some(k) = rows.iter().position(|(_, r)| r[i] <= self.cap) else {
                return Value::Null;
            };
            let (b, first) = rows[k];
            let previous = k.checked_sub(1).map(|j| {
                assert!(rows[j].1[i] > self.cap);
                rate(rows[j].1[i])
            });
            json!({"first_not_excluded":b,"bps":rate(first[i]),"previous_bps":previous,
                "later_excluded":rows.iter().skip(k+1).filter(|(_,r)|r[i]>self.cap).count()})
        };
        let examples =
            [(8, 14), (9, 14), (8, 16), (8, 18), (8, 13), (0, 12), (0, 8)].map(|(head, width)| {
                let b = (512 - head) / width;
                let (_, r) = rows.iter().find(|(x, _)| *x == b).unwrap();
                json!({"header_bytes":head,"slot_bytes":width,"slots":b,
                "full_bps":rate(r[0]),"full_disjoint_bps":rate(r[1]),"majority_bps":rate(r[2])})
            });
        json!({"min_slots":20,"max_slots":80,"full":threshold(0),
            "full_disjoint":threshold(1),"majority":threshold(2),"examples":examples})
    }

    pub fn fixed_codes(&self, p: &Params, f: &Fixed, l: Load) -> Value {
        let mut best = u128::MAX;
        let mut layout = Value::Null;
        let codes = planes::codes(true);
        for &k in &codes {
            let held = k.retained(p, 512 * l.stock);
            let growth = k.output(512 * l.outputs(DAY));
            for &t in &codes {
                let tape = t.retained(p, 88 * f.n);
                let extra = growth + t.output(88 * (WEEK - DAY)) + f.nav;
                for &(point, other) in &f.without_receipts {
                    let charge =
                        (0..5).map(|c| other[c] + held[c] + tape[c]).max().unwrap() + extra;
                    if charge < best {
                        best = charge;
                        layout = json!([point, k.name(), t.name()]);
                    }
                }
            }
        }
        assert!(best >= self.stress(l, DAY));
        json!({"layout":layout,"bps":rate(best)})
    }
}
