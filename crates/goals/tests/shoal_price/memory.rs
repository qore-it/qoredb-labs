//! Capacity at one cut. No assumption of equal shard sizes or that
//! consecutive arrival times determine a key's home.
use super::{DAY, RAM, SLOTS};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
pub struct Route {
    pub copies: u128,
    pub cells: bool,
    pub front: bool,
}

// w_i is the number of bits in a local page number in home i.
// For every j, 1/n_i >= 2^-w_i/b >= (j+2-w_i)/(b 2^(j+1)).
// Sum with weights n_i. Exact integer chords avoid logs and interpolation.
pub fn widths(n: u128, m: u128) -> u128 {
    assert!(m > 0);
    let mut floor = 0;
    for j in 0..=n.ilog2() {
        let slope = (SLOTS * m) << (j + 1);
        let intercept = (u128::from(j) + 2) * n;
        if slope >= intercept {
            break;
        }
        floor = floor.max(intercept - slope);
    }
    floor
}

impl Route {
    pub fn bytes(self, n: u128, m: u128) -> u128 {
        self.choice_bytes(n, m, 0)
    }
    pub fn choice_bytes(self, n: u128, m: u128, choice_bits: u128) -> u128 {
        let bits = widths(n, m) + choice_bits * n;
        let route = if self.cells {
            (7 * bits).div_ceil(5)
        } else {
            bits
        };
        let front = if self.front { DAY * 24 } else { 0 };
        self.copies * (route.div_ceil(8) + front)
    }
    pub fn min_homes(self, n: u128) -> u128 {
        self.choice_homes(n, 0).expect("single destination")
    }
    pub fn choice_homes(self, n: u128, choice_bits: u128) -> Option<u128> {
        let fits = |m| self.choice_bytes(n, m, choice_bits) <= RAM;
        let (mut lo, mut hi) = (1, n.div_ceil(SLOTS));
        if !fits(hi) {
            return None;
        }
        while lo < hi {
            let mid = (lo + hi) / 2;
            if fits(mid) {
                hi = mid;
            } else {
                lo = mid + 1;
            }
        }
        assert!(fits(lo) && (lo == 1 || !fits(lo - 1)));
        Some(lo)
    }
}

pub fn variants() -> impl Iterator<Item = Route> {
    [1, 4].into_iter().flat_map(|copies| {
        [false, true].into_iter().flat_map(move |cells| {
            [false, true].into_iter().map(move |front| Route {
                copies,
                cells,
                front,
            })
        })
    })
}

pub fn actual(n: u128) -> Value {
    // At least one header per distinct live shard for the Run Labels
    // representation, even if it names just one local page. Grant free
    // seeds/headers separately in the more generous service test.
    let mut cheapest = (u128::MAX, 0);
    let mut samples = vec![];
    for w in 0..=8u32 {
        let pages = (1u128 << w).min(255);
        let members = SLOTS * pages;
        let cells = 3 * (7 * members).div_ceil(15).max(8);
        let full = 20 + (cells * u128::from(w)).div_ceil(8);
        // 20-byte header spread over the largest bin at this label
        // width + 1.4*w bits/key without rounding shared across shards.
        let floor = (n * (800 + 7 * u128::from(w) * members)).div_ceil(40 * members);
        cheapest = cheapest.min((floor, w));
        samples.push(json!({"width":w,"full_pages":pages,"full_members":members,
            "full_map_bytes":full,"minimum_bytes_per_copy_if_uniform_width":floor}));
    }
    assert!(cheapest.0 > RAM);
    json!({"best_mixed_lower_bytes":cheapest.0,"cheapest_width":cheapest.1,"widths":samples})
}

#[test]
fn width_chords_cover_unequal_homes() {
    for n in 1..=500u128 {
        let pages = n.div_ceil(SLOTS);
        let width = if pages == 1 {
            0
        } else {
            u128::from((pages - 1).ilog2() + 1)
        };
        for j in 0..=10 {
            let denom = SLOTS << (j + 1);
            assert!(n * (j as u128 + 2) <= denom + n * width);
        }
        if pages == 1u128 << width && n == SLOTS * pages {
            assert_eq!(widths(n, 1), n * width);
        }
    }
    for total in 2..=250 {
        let feasible = |n: u128| {
            let mut cap = SLOTS;
            let mut width = 0;
            while cap < n {
                cap *= 2;
                width += 1;
            }
            n * width
        };
        let best = (1..total)
            .map(|a| feasible(a) + feasible(total - a))
            .min()
            .unwrap();
        assert!(widths(total, 2) <= best);
    }
}
