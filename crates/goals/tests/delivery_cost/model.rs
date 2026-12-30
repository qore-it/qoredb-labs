use std::collections::HashSet;

pub const K: usize = 5;
pub const OWNER_COUNTS: [usize; 3] = [256, 4_096, 65_536];
pub const GRANT_COMMON: u128 = 64;
pub const GRANT_ENTRY: u128 = 10;
pub const ACK_ENTRY: u128 = 10;
pub const PREV_LINK: u128 = 8;
pub const HOT_LIMIT: u128 = 2_560;
pub const WIRE_LIMIT: u128 = 2_745;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pattern {
    Cyclic,
    Hot,
    Stalled,
}

pub const PATTERNS: [Pattern; 3] = [Pattern::Cyclic, Pattern::Hot, Pattern::Stalled];

impl Pattern {
    pub fn name(self) -> &'static str {
        match self {
            Self::Cyclic => "cyclic",
            Self::Hot => "hot",
            Self::Stalled => "stalled",
        }
    }

    fn sends_ack(self, owner: usize) -> bool {
        !(self == Self::Stalled && owner == 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Delay {
    Finite(u64),
    Never,
}

pub const DELAYS: [Delay; 5] = [
    Delay::Finite(0),
    Delay::Finite(1),
    Delay::Finite(8),
    Delay::Finite(50),
    Delay::Never,
];

pub fn positions(n: usize) -> usize {
    (2 * n).div_ceil(K)
}

pub fn log2_n(n: usize) -> u32 {
    let level = n.ilog2();
    assert_eq!(1usize << level, n, "COW span requires power-of-two owners");
    level
}

pub fn targets(n: usize, pattern: Pattern, position: usize) -> [usize; K] {
    match pattern {
        Pattern::Cyclic => std::array::from_fn(|j| (K * position + j) % n),
        Pattern::Hot => std::array::from_fn(|j| j),
        Pattern::Stalled => {
            let mut owners = [0; K];
            for j in 0..K - 1 {
                owners[j + 1] = 1 + ((4 * position + j) % (n - 1));
            }
            owners
        }
    }
}

pub fn check_targets(n: usize, pattern: Pattern) {
    assert!(n <= usize::from(u16::MAX) + 1);
    for position in 0..positions(n) {
        let owners = targets(n, pattern, position);
        for (j, &owner) in owners.iter().enumerate() {
            assert!(owner < n && owner <= usize::from(u16::MAX));
            assert!(!owners[..j].contains(&owner), "targets must be distinct");
        }
    }
}

pub fn grant_bytes(dirty: usize) -> u128 {
    GRANT_COMMON + GRANT_ENTRY * (dirty as u128)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metrics {
    pub positions: u64,
    pub grants: u64,
    pub effect_deliveries: u64,
    pub prev_link_bytes: u128,
    pub full_ordered_deliveries: u128,
    pub full_ordered_byte_proxy: u128,
    pub ack_batches: u64,
    pub ack_arrivals: u64,
    pub ack_clears: u64,
    pub ack_stale: u64,
    pub peak_dirty_before_ack: u64,
    pub peak_dirty_at_grant: u64,
    pub sum_dirty_at_grant: u128,
    pub sum_grant_bytes: u128,
    pub sum_ack_bytes: u128,
    pub peak_grant_bytes: u64,
    pub grants_failing_hot: u64,
    pub grants_failing_wire: u64,
}

fn totals(n: usize, p: usize) -> (u64, u128, u128, u128) {
    let effect = u64::try_from(p * K).expect("owner targets fit");
    let full = (n as u128) * (p as u128);
    (
        effect,
        PREV_LINK * u128::from(effect),
        full,
        PREV_LINK * full,
    )
}

pub fn simulate(n: usize, pattern: Pattern, delay: Delay) -> Metrics {
    let p = positions(n);
    let mut last = vec![u64::MAX; n];
    let mut dirty = HashSet::new();
    let mut ack_batches = 0u64;
    let mut ack_arrivals = 0u64;
    let mut ack_clears = 0u64;
    let mut ack_stale = 0u64;
    let mut peak_before = 0u64;
    let mut peak_at = 0u64;
    let mut sum_dirty = 0u128;
    let mut sum_grant = 0u128;
    let mut peak_grant_bytes = 0u64;
    let mut fail_hot = 0u64;
    let mut fail_wire = 0u64;

    for position in 0..p {
        for owner in targets(n, pattern, position) {
            let owner16 = u16::try_from(owner).expect("u16 owner");
            last[owner] = position as u64;
            dirty.insert(owner16);
        }
        peak_before = peak_before.max(u64::try_from(dirty.len()).expect("dirty count"));
        if let Delay::Finite(d) = delay {
            let d = usize::try_from(d).expect("finite delay");
            if position >= d {
                let past = position - d;
                ack_batches += 1;
                for owner in targets(n, pattern, past) {
                    if !pattern.sends_ack(owner) {
                        continue;
                    }
                    let owner16 = u16::try_from(owner).expect("u16 owner");
                    ack_arrivals += 1;
                    if last[owner] == past as u64 {
                        assert!(dirty.remove(&owner16), "exact tail clears dirty owner");
                        ack_clears += 1;
                    } else {
                        ack_stale += 1;
                    }
                }
            }
        }
        let dirty_now = dirty.len();
        peak_at = peak_at.max(u64::try_from(dirty_now).expect("dirty count"));
        sum_dirty += dirty_now as u128;
        let bytes = grant_bytes(dirty_now);
        sum_grant += bytes;
        peak_grant_bytes = peak_grant_bytes.max(u64::try_from(bytes).expect("grant bytes"));
        if bytes > HOT_LIMIT {
            fail_hot += 1;
        }
        if bytes > WIRE_LIMIT {
            fail_wire += 1;
        }
    }

    let (effect, prev_link, full_ordered, full_proxy) = totals(n, p);
    Metrics {
        positions: p as u64,
        grants: p as u64,
        effect_deliveries: effect,
        prev_link_bytes: prev_link,
        full_ordered_deliveries: full_ordered,
        full_ordered_byte_proxy: full_proxy,
        ack_batches,
        ack_arrivals,
        ack_clears,
        ack_stale,
        peak_dirty_before_ack: peak_before,
        peak_dirty_at_grant: peak_at,
        sum_dirty_at_grant: sum_dirty,
        sum_grant_bytes: sum_grant,
        sum_ack_bytes: u128::from(ack_arrivals) * ACK_ENTRY,
        peak_grant_bytes,
        grants_failing_hot: fail_hot,
        grants_failing_wire: fail_wire,
    }
}

fn sum_min_step(p: u128, d: u128) -> u128 {
    if d == 0 { 0 } else { d * p - d * (d - 1) / 2 }
}

fn fail_count(pattern: Pattern, delay: Delay, p: usize, n: usize, min_dirty: u64) -> u64 {
    if pattern == Pattern::Hot {
        return 0;
    }
    let p = p as u64;
    let (required, step) = match pattern {
        Pattern::Cyclic => (min_dirty, 5u64),
        Pattern::Stalled => (min_dirty - 1, 4u64),
        Pattern::Hot => unreachable!(),
    };
    let count_from = match delay {
        Delay::Finite(d) => {
            let need = required.div_ceil(step);
            if d < need {
                return 0;
            }
            need
        }
        Delay::Never => {
            let cap = match pattern {
                Pattern::Stalled => n as u64 - 1,
                Pattern::Cyclic => n as u64,
                Pattern::Hot => unreachable!(),
            };
            if cap < required {
                return 0;
            }
            required.div_ceil(step)
        }
    };
    if count_from > p {
        0
    } else {
        p - count_from + 1
    }
}

pub fn formula(n: usize, pattern: Pattern, delay: Delay) -> Metrics {
    let p = positions(n);
    let p128 = p as u128;
    let n128 = n as u128;
    let finite = match delay {
        Delay::Finite(d) => Some(d),
        Delay::Never => None,
    };
    let (sum_dirty, peak_before, peak_at) = match (pattern, finite) {
        (Pattern::Hot, None) => (5 * p128, 5u128, 5u128),
        (Pattern::Hot, Some(0)) => (0, 5, 0),
        (Pattern::Hot, Some(_)) => (5 * p128, 5, 5),
        (Pattern::Cyclic, None) => {
            let m = n128.div_ceil(5);
            let sum = 5 * (m - 1) * m / 2 + (p128 - (m - 1)) * n128;
            (sum, n128, n128)
        }
        (Pattern::Cyclic, Some(d)) => {
            let d = u128::from(d);
            assert!(d < p128);
            let sum = 5 * sum_min_step(p128, d);
            (sum, (5 * (d + 1)).min(n128), (5 * d).min(n128))
        }
        (Pattern::Stalled, None) => {
            let m = (n128 - 1).div_ceil(4);
            let sum = p128 + 4 * (m - 1) * m / 2 + (p128 - (m - 1)) * (n128 - 1);
            (sum, n128, n128)
        }
        (Pattern::Stalled, Some(d)) => {
            let d = u128::from(d);
            assert!(d < p128);
            let sum = p128 + 4 * sum_min_step(p128, d);
            (sum, (1 + 4 * (d + 1)).min(n128), (1 + 4 * d).min(n128))
        }
    };

    let (ack_batches, ack_arrivals, ack_clears) = match finite {
        None => (0u64, 0u64, 0u64),
        Some(d) => {
            assert!(d < p as u64);
            let batches = p as u64 - d;
            let per = if pattern == Pattern::Stalled {
                4u64
            } else {
                K as u64
            };
            let arrivals = batches * per;
            let clears = match (pattern, d) {
                (Pattern::Hot, 0) => arrivals,
                (Pattern::Hot, _) => 0,
                (Pattern::Cyclic | Pattern::Stalled, _) => arrivals,
            };
            (batches, arrivals, clears)
        }
    };
    let ack_stale = ack_arrivals - ack_clears;
    let (effect, prev_link, full_ordered, full_proxy) = totals(n, p);
    let sum_grant = GRANT_COMMON * p128 + GRANT_ENTRY * sum_dirty;
    let peak_grant_bytes =
        u64::try_from(GRANT_COMMON + GRANT_ENTRY * peak_at).expect("peak grant bytes fit u64");
    Metrics {
        positions: p as u64,
        grants: p as u64,
        effect_deliveries: effect,
        prev_link_bytes: prev_link,
        full_ordered_deliveries: full_ordered,
        full_ordered_byte_proxy: full_proxy,
        ack_batches,
        ack_arrivals,
        ack_clears,
        ack_stale,
        peak_dirty_before_ack: u64::try_from(peak_before).expect("peak dirty fits"),
        peak_dirty_at_grant: u64::try_from(peak_at).expect("peak dirty fits"),
        sum_dirty_at_grant: sum_dirty,
        sum_grant_bytes: sum_grant,
        sum_ack_bytes: u128::from(ack_arrivals) * ACK_ENTRY,
        peak_grant_bytes,
        grants_failing_hot: fail_count(pattern, delay, p, n, 250),
        grants_failing_wire: fail_count(pattern, delay, p, n, 269),
    }
}
