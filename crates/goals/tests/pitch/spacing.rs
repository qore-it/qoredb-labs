use super::{DAY, WEEK};
use serde_json::{Value, json};

// Once a second leaf exists, the first can never become partial again.
fn least(l: u128, b: u128, d: u128) -> u128 {
    if l < 2 {
        return l;
    }
    b * l - (b - 1) * (l - 1).div_ceil(d + 1)
}

pub fn most(n: u128, b: u128, d: u128) -> u128 {
    let (mut lo, mut hi) = (0, n + 1);
    while hi > lo + 1 {
        let m = (lo + hi) / 2;
        if least(m, b, d) <= n {
            lo = m;
        } else {
            hi = m;
        }
    }
    assert!(least(lo, b, d) <= n && least(lo + 1, b, d) > n);
    lo
}

#[derive(Clone, Copy)]
struct Region {
    full: u128,
    partial: u128,
    working: u128,
    extra: u128,
    last: u128,
    gap: u128,
}

impl Region {
    fn new(n: u128, t: u128, b: u128, d: u128, gap: u128) -> Self {
        let working = t.div_ceil(b - 1);
        // Keep the tested unique-nearest case and the closer right tie.
        assert!(gap == 2 * d || gap == 2 * d + 1);
        let more = gap - 1 - d;
        let partial = (n + b * d - b - b * more * working) / (b * d + 1);
        let full = (n - partial) / b;
        let extra = n - b * full - partial;
        let minimum = 1 + d * (partial - 1) + more * working;
        assert!(full >= minimum && partial > working && n < b * (minimum + d) + partial + 1);
        assert!(full + partial <= most(n, b, d));
        assert!(extra < b);
        let last = t - (working - 1) * (b - 1);
        assert!((1..b).contains(&last));
        // Seed keys are 4b apart. One opening, its optional filler and
        // b-1 new interior ranks fit in distinct gaps in each full leaf.
        assert!((full * b + 2) * 4 * b < 1u128 << 127);
        let group = Self {
            full,
            partial,
            working,
            extra,
            last,
            gap,
        };
        assert_eq!(group.anchor(0, d), 1);
        assert_eq!(group.anchor(partial - 1, d), minimum);
        let first = partial - working;
        assert_eq!(group.anchor(first, d) - group.anchor(first - 1, d) + 1, gap);
        group
    }

    // One-based original full-leaf index. Create in descending order.
    fn anchor(self, j: u128, d: u128) -> u128 {
        1 + d * j + (self.gap - 1 - d) * (j + 1).saturating_sub(self.partial - self.working)
    }
}

#[derive(Clone, Copy)]
pub struct Burst {
    pub b: u128,
    pub d: u128,
    pub stock: u128,
    pub strict_stock: u128,
    pub maximum: u128,
    pub groups: u128,
    pub last: [u128; 2],
    regions: [Region; 2],
}

impl Burst {
    pub fn new(n: u128, b: u128, d: u128) -> Self {
        assert!(n.is_multiple_of(1801) && WEEK.is_multiple_of(1801));
        assert!((4..=128).contains(&b) && (1..=10).contains(&d));
        let mix = [1351, 450];
        let construct = |gap| mix.map(|q| Region::new(n / 1801 * q, WEEK / 1801 * q, b, d, gap));
        let regions = construct(2 * d);
        let strict_stock = construct(2 * d + 1)
            .iter()
            .map(|r| r.full + r.partial)
            .sum();
        let maximum = mix.into_iter().map(|q| most(n / 1801 * q, b, d)).sum();
        let stock = regions.iter().map(|r| r.full + r.partial).sum();
        let groups = regions.iter().map(|r| r.working).sum();
        let last = regions.map(|r| r.last);
        assert_eq!((groups - 2) * (b - 1) + last[0] + last[1], WEEK);
        assert!(n + WEEK < 1u128 << 48);
        assert!(stock <= maximum && stock >= strict_stock && strict_stock * b >= n);
        Self {
            b,
            d,
            stock,
            strict_stock,
            maximum,
            groups,
            last,
            regions,
        }
    }

    pub fn seed_counts(self) -> [(u128, u128); 2] {
        self.regions.map(|r| (r.full, r.full + r.partial))
    }

    pub fn report(self) -> Value {
        let Self {
            b,
            d,
            stock,
            strict_stock,
            maximum,
            groups,
            last,
            regions,
        } = self;
        let live = WEEK - DAY;
        let rows = regions.map(|r| {
            json!({"full_seed":r.full,"openings":r.partial,
            "working":r.working,"filler":r.extra,"last_visits":r.last})
        });
        json!({"capacity":b,"radius":d,"scopes":rows,"max_leaves":maximum,"seed_and_final":self.seed_counts(),
            "burst_leaves":stock,"unique_nearest_leaves":strict_stock,"working":groups,"last_visits":last,
            "distinct_cells":(d+1)*WEEK,"old_keys_moved":d*WEEK,
            "distinct_cuts":d*groups,"after_hot_cells":(d+1)*live,
            "min_cuts_after_hot":d*live.div_ceil(b-1)})
    }
}

// The price panel replays the same 174 populations per scale.
pub fn grid(n: u128) -> Vec<u8> {
    let mut out = Vec::new();
    for b in 4..=32 {
        for d in 1..=6 {
            serde_json::to_writer(&mut out, &Burst::new(n, b, d).report()).unwrap();
            out.push(b'\n');
        }
    }
    out
}

// Construct the largest possible leaf count from an increasing full
// seed. This test uses only occupancy; finite.rs checks real ranks.
pub fn check_small() -> Value {
    let mut cases = 0;
    let mut births = 0;
    for b in 2..=12 {
        for d in 1..=6 {
            for n in 1..=256 {
                let l = most(n, b, d);
                if l == 1 {
                    assert!(n <= b);
                    continue;
                }
                let partial = (l - 1).div_ceil(d + 1);
                let mut leaves = vec![b; (l - partial) as usize];
                for j in (0..partial).rev() {
                    let at = (j * d) as usize;
                    assert_eq!(leaves[at], b);
                    assert!(
                        leaves
                            .iter()
                            .enumerate()
                            .all(|(i, &x)| x == b || i.abs_diff(at) > d as usize)
                    );
                    leaves.insert(at + 1, 1);
                    births += 1;
                }
                assert_eq!(leaves.iter().sum::<u128>(), least(l, b, d));
                leaves[1] += n - least(l, b, d);
                assert!(leaves[1] <= b && leaves.iter().sum::<u128>() == n);
                cases += 1;
            }
        }
    }
    json!({"maxima":cases,"births":births})
}
