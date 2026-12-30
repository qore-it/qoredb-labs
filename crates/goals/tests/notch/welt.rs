//! One target slot can stay untouched. Allocate all its position bits
//! and all padding to the position-only lines before charging incidence.
use super::{
    DAY, WEEK,
    cost::{Prices, Work, rate},
    planes::scaled,
    population::Panel,
};
use serde_json::{Value, json};

const RAM: u128 = 2_048_000_000_000;
const G: u128 = 64;

#[derive(Clone, Copy)]
struct Point {
    a: Panel,
    s: u128,
    o: u128,
    min: u128,
    lines: u128,
    scan: u128,
    extra: u128,
}

impl Point {
    fn at(a: Panel, s: u128, o: u128, padding: u128) -> Self {
        let b = a.g.b;
        let min = (b * (s + o)).div_ceil(G);
        let lines = min + padding;
        let scan = (b * s).div_ceil(G);
        let mut point = Self {
            a,
            s,
            o,
            min,
            lines,
            scan,
            extra: 0,
        };
        point.extra = point.excess(scan);
        point
    }

    fn excess(self, u: u128) -> u128 {
        if self.o == G {
            return 0;
        }
        let b = self.a.g.b;
        let slack = G * self.lines - b * (self.s + self.o);
        let inactive = (slack + self.o) / (G - self.o);
        let spare = (b - 1) * ((self.s + self.o).div_ceil(G) - self.s.div_ceil(G));
        (2 * (self.lines - u)).saturating_sub(inactive + spare)
    }

    fn best_scan(self, c: u128) -> Self {
        let mut best = self;
        let visits = self.a.g.b - 1;
        let score = |q: Self| q.scan * visits + c * q.extra;
        for scan in self.scan + 1..=self.lines {
            if best.extra == 0 {
                break;
            }
            let q = Self {
                scan,
                extra: self.excess(scan),
                ..self
            };
            if score(q) < score(best) {
                best = q;
            }
        }
        best
    }

    fn base(self, p: &Prices, c: u128, selective: bool) -> u128 {
        let a = self.a;
        let v = a.g.b - 1;
        let complete = a.cohorts - 2 + a.last.iter().filter(|&&n| n == v).count() as u128;
        let full = complete * v;
        assert!(full <= WEEK && WEEK - full < 2 * v);
        let padded = if selective { complete } else { a.stock };
        let stock = 8 * (a.stock * self.min + padded * (self.lines - self.min));
        let visits = WEEK * (a.g.d + 1);
        let scan = full * self.scan + (WEEK - full) * (self.s * a.g.b).div_ceil(G);
        let writes = visits * (self.s + self.o).div_ceil(G) + complete * self.extra;
        let work = Work {
            stock,
            reads: 0,
            traffic: 0,
            width: 96,
            archived: WEEK,
        };
        p.bulk(work, 0) + scaled(8 * (scan + c * writes), 604800)
    }

    fn hot(self, p: &Prices) -> u128 {
        // Waive extra incidence: final deferrals can leave a group incomplete.
        let scan = (self.s * self.a.g.b).div_ceil(G);
        let w = Work {
            stock: 8 * self.a.stock * self.min,
            reads: 0,
            traffic: 0,
            width: 96,
            archived: WEEK - DAY,
        };
        let changes = G * (self.a.g.d + 1) * (self.s + self.o).div_ceil(G);
        p.bulk(w, 0)
            + scaled(
                G * scan * WEEK + 7 * (WEEK - DAY) * (changes + self.s * self.a.g.d),
                8 * 604800,
            )
    }

    fn describe(self) -> Value {
        let a = self.a;
        json!({"h":a.g.h,"b":a.g.b,"d":a.g.d,"s":self.s,"o":self.o,
            "min_lines":self.min,"lines":self.lines,"scan_lines":self.scan,
            "extra_touches":self.extra,"exact_advice_bytes":a.exact,"leaves":a.stock})
    }
}

#[derive(Default)]
struct Best {
    tried: u64,
    fits: u64,
    winner: Option<(u128, Point)>,
}
impl Best {
    fn offer(&mut self, p: &Prices, point: Point, price: u128) {
        self.tried += 1;
        self.fits += u64::from(price <= p.cap);
        if self.winner.is_none_or(|(prev, _)| prev > price) {
            self.winner = Some((price, point));
        }
    }
    fn show(&self) -> Value {
        self.winner.map_or(Value::Null, |(price, t)| {
            json!({"bps":rate(price),
            "trials":self.tried,"fits":self.fits,"point":t.describe()})
        })
    }
}

#[derive(Default)]
struct PanelBest {
    free: Best,
    separate: Best,
    rounded: Best,
    busy: Best,
    six: Best,
    wide: Best,
    hot: Best,
    cap: Option<(u128, Point, u128, u128)>,
}

impl PanelBest {
    fn trial(&mut self, p: &Prices, t: Point) {
        let chosen = t.best_scan(7);
        let base = chosen.base(p, 7, false);
        let busy = chosen.base(p, 7, true);
        let step = scaled(7 * t.a.g.d * WEEK, 8 * 604800);
        let literal = base + step * t.s;
        self.free.offer(p, chosen, base);
        self.separate.offer(p, chosen, literal);
        self.rounded
            .offer(p, chosen, base + step * G * t.s.div_ceil(G));
        self.busy.offer(p, chosen, busy + step * t.s);
        if t.o == G {
            self.wide.offer(p, chosen, literal);
        }
        let x = t.best_scan(6);
        self.six.offer(
            p,
            x,
            x.base(p, 6, false) + scaled(6 * t.s * t.a.g.d * WEEK, 8 * 604800),
        );
        if t.min == t.lines {
            self.hot.offer(p, t, t.hot(p));
        }
        if base <= p.cap {
            let affordable = (p.cap - base) / step;
            if self.cap.is_none_or(|(bits, ..)| affordable > bits) {
                let last = base + affordable * step;
                assert!(last <= p.cap && last + step > p.cap);
                self.cap = Some((affordable, chosen, last, last + step));
            }
        }
    }

    fn show(self) -> Value {
        let cap = self.cap.map(|(bits, point, last, next)| {
            json!({"bits":bits,
            "point":point.describe(),"last_bps":rate(last),"next_bps":rate(next)})
        });
        json!({"free":self.free.show(),"separate":self.separate.show(),
            "aligned_separate":self.rounded.show(),"busy_only":self.busy.show(),
            "six":self.six.show(),"wide":self.wide.show(),"hot":self.hot.show(),
            "max_uniform_cut":cap})
    }
}

pub fn report(p: &Prices, rows: &[Panel]) -> Value {
    let mut bits = PanelBest::default();
    let mut bytes = PanelBest::default();
    let mut tested = 0;
    for &a in rows {
        if a.exact > RAM {
            continue;
        }
        tested += 1;
        for o in [48, 64] {
            for (s, screen) in [
                (128 - u128::from(a.g.h), &mut bits),
                (a.g.suffix() * 8, &mut bytes),
            ] {
                for padding in 0.. {
                    let q = Point::at(a, s, o, padding);
                    assert!(q.lines <= 2 * q.min);
                    screen.trial(p, q);
                    // Additional space cannot help once both the minimum
                    // scan and minimum slot incidence are granted together.
                    if q.extra == 0 {
                        break;
                    }
                }
            }
        }
    }
    if p.n == 3_586_439_360_000 {
        for result in [&bits, &bytes] {
            assert!(result.separate.tried > 0 && result.separate.fits == 0);
            assert!(result.free.fits > 0 && result.six.fits > 0 && result.hot.fits > 0);
            assert_eq!(result.rounded.fits, 0);
        }
        assert!(bits.busy.fits > 0 && bytes.busy.fits == 0);
    } else {
        assert_eq!(tested, 0);
    }
    json!({"geometries":tested,"arbitrary_bits":bits.show(),"whole_bytes":bytes.show()})
}
