//! Only resets after a drain must also rewrite all the previous week's names.
use super::{
    WEEK,
    calendar::{self, Plan},
    loom::{Geometry, Tariff},
};
use serde_json::{Value, json};

pub struct Floor {
    pub bytes: u128,
    pub untimed: u128,
    pub old_input: u128,
    pub extras: u128,
    pub carried: u128,
}

pub fn floor(g: Geometry, p: &Plan) -> Floor {
    let weeks = (p.costs.len() / 7) as u128;
    let per = 7 * g.a;
    let extras = if g.extra > 0 {
        calendar::schedule(g.extra, &p.ends).total()
    } else {
        0
    };
    assert!(extras <= p.total());
    let mut units = g.n * p.total() + extras;
    let mut partial = (g.n / g.b) * p.total();
    let mut full = g.n.div_ceil(g.b) * p.total();
    let mut carried = 0;
    // Give every suffix a fresh start. It must still meet the original
    // day-specific budgets. Each previous drain increases the price of
    // *every* fold in that suffix, regardless of its actual date.
    for k in 1..weeks {
        let suffix = calendar::schedule(g.arenas, &p.ends[(7 * k) as usize..]).total();
        let now = g.n + per * k;
        let prev = now - per;
        carried += per * suffix;
        partial += (now / g.b - prev / g.b) * suffix;
        full += (now.div_ceil(g.b) - prev.div_ceil(g.b)) * suffix;
    }
    units += carried;
    let packed = (units + weeks * WEEK).div_ceil(g.b);
    let local = weeks * g.arenas * per.div_ceil(g.b) + partial;
    let untimed = 512 * packed.max(local).max(full);
    // A fold may itself be one of the required publications. Pay
    // only its pages beyond the first on top of the waiting floor.
    let installed = weeks * g.publications().total();
    let bytes = untimed.max(512 * (installed + full - p.total()));
    Floor {
        bytes,
        untimed,
        old_input: 512 * full,
        extras,
        carried,
    }
}

// Replay the cyclic solution, numbering the larger arenas first.
// Folded arenas absorb today's arrivals directly. The others flush
// one day's arrivals in packets and retain their old cuts and packets.
pub fn replay(g: Geometry, p: &Plan, t: Tariff, lb: &Floor) -> Value {
    let mut ranges = vec![0, g.extra, g.arenas];
    let mut cursor = 0;
    for &n in &p.costs {
        cursor = (cursor + n) % g.arenas;
        ranges.push(cursor);
    }
    ranges.sort_unstable();
    ranges.dedup();
    let days = p.costs.len();
    let mut aged = vec![0; days];
    let mut memory = vec![0; days];
    let (mut output, mut read, mut count, mut extras) = (0, 0, 0, 0);
    for span in ranges.windows(2) {
        let size = span[1] - span[0];
        let id = span[0];
        let initial = g.n + u128::from(id < g.extra);
        let mut base = initial.div_ceil(g.b);
        let (mut start, mut packs, mut age) = (0, 0, 0);
        for (i, &n) in p.costs.iter().enumerate() {
            assert!(n <= g.arenas);
            let fold = (id + g.arenas - start) % g.arenas < n;
            start = (start + n) % g.arenas;
            if fold {
                count += size;
                extras += size * (initial - g.n);
                read += size * (base + packs);
                base = (initial + (i as u128 + 1) * g.a).div_ceil(g.b);
                output += size * base;
                packs = 0;
                age = 0;
            } else {
                age += 1;
                packs += g.a.div_ceil(g.b);
                output += size * g.a.div_ceil(g.b);
            }
            aged[i] += age * size;
            let cuts = if t.literal {
                g.suffix() * (base - 1)
            } else {
                0
            };
            memory[i] += size * (8 * (t.pin + cuts) + age * g.a * t.bits);
        }
    }
    assert_eq!(aged, p.ages);
    assert_eq!(count, p.total());
    assert!(extras >= lb.extras && output * 512 >= lb.bytes && read * 512 >= lb.old_input);
    let ram = memory.into_iter().max().unwrap().div_ceil(8);
    json!({"output":output*512,"input":read*512,"larger_arena_folds":extras,
        "peak_day_end_ram":ram,"within_ram_at_day_end":ram<=super::loom::RAM})
}
