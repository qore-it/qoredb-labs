//! One-hop singleton pilot advice lower bound by information counting.

pub const KEY_BITS: u32 = 128;
pub const BUDGET_GB: u64 = 2048;
pub const GB_BYTES: u64 = 1_000_000_000;
pub const OCCUPANCY_PERCENT: [u64; 5] = [100, 95, 92, 90, 75];
pub const COPIES: [u64; 2] = [1, 4];
pub const PB: [u64; 2] = [2, 10];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    P,
    R,
}

impl Kind {
    pub fn n_per_frame(self) -> u64 {
        match self {
            Self::P => 901,
            Self::R => 1801,
        }
    }

    pub fn capacity(self) -> u32 {
        match self {
            Self::P => 6,
            Self::R => 4,
        }
    }
}

pub fn frames(pb: u64) -> u64 {
    pb * 1_000_000_000 - 8_640_000
}

pub fn identifier_count(kind: Kind, pb: u64) -> u64 {
    kind.n_per_frame() * frames(pb)
}

pub fn page_count(n: u64, b: u32, occupancy_percent: u64) -> u64 {
    let numerator = u128::from(n) * 100;
    let denominator = u128::from(b) * u128::from(occupancy_percent);
    u64::try_from(numerator.div_ceil(denominator)).expect("page count fits u64")
}

pub fn check_minimal_pages(n: u64, b: u32, occupancy_percent: u64, m: u64) {
    let lhs = |pages: u64| u128::from(b) * u128::from(occupancy_percent) * u128::from(pages);
    let target = u128::from(n) * 100;
    assert!(lhs(m) >= target, "page count meets occupancy");
    assert!(
        lhs(m - 1) < target,
        "preceding page count violates occupancy"
    );
    assert!(u128::from(b) * u128::from(m) >= u128::from(n));
}

pub fn collision_union_below_half(p: u64, r: u64) -> bool {
    let p = u128::from(p);
    let r = u128::from(r);
    let collisions = p * (p - 1) / 2 + r * (r - 1) / 2;
    collisions < (1_u128 << (KEY_BITS - 1))
}

pub const SCALE: u128 = 1 << 56;

// Floor every term of 2 atanh(y), y=(a-b)/(a+b) <= 1/3.
// In scaled units the squared ratio loses <2, each power <3
// (next error <= 1 + 2/3 + previous/9), each quotient <4.
// The omitted tail costs <1 unit. Thus 2*24*4+1 < 200.
fn unit_ln(a: u128, b: u128) -> i128 {
    assert!(b <= a && a <= 2 * b);
    let y = (a - b) * SCALE / (a + b);
    let square = y * y / SCALE;
    let mut power = y;
    let mut sum = 0;
    for i in 0..24 {
        sum += power / (2 * i + 1);
        power = power * square / SCALE;
    }
    (2 * sum) as i128
}

fn ln(n: u128) -> (i128, i128) {
    let shift = n.ilog2();
    let lo = i128::from(shift) * unit_ln(2, 1) + unit_ln(n, 1 << shift);
    (lo, lo + 200 * (1 + i128::from(shift)))
}

// Reverse the polynomial to count empty slots. Evaluate
// G(u) = sum_j b!/(b-j)! u^j by upward-rounded Horner steps.
fn polynomial(u: u128, b: u32) -> (u128, u128) {
    assert!(u <= SCALE && b <= 6);
    let mut sum = SCALE;
    let mut derivative = 0;
    for i in 1..=u128::from(b) {
        derivative = i * (sum + (derivative * u).div_ceil(SCALE));
        sum = SCALE + i * (sum * u).div_ceil(SCALE);
    }
    (sum, derivative)
}

// Any positive u gives a bound. The approximate saddle affects only
// tightness; no rounding decision in this search proves an exclusion.
fn argument(slack: u64, m: u64, b: u32) -> u128 {
    let (mut lo, mut hi) = (0, SCALE);
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        let (sum, d) = polynomial(mid, b);
        if (d * mid / SCALE) * u128::from(m) < sum * u128::from(slack) {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    hi
}

#[derive(Clone, Copy, Debug)]
pub struct UpperLogProbability {
    pub scaled_upper: i128,
    pub argument: u128,
    pub exact_corner: bool,
    pub slack: u64,
}

/// `N! M^-N (b!)^-M [u^(Mb-N)] G(u)^M`. Concavity of ln bounds
/// ln(N!) above by (N+1/2)ln N - N + 1 using the trapezoid sum.
pub fn upper_log_probability(n: u64, m: u64, b: u32) -> UpperLogProbability {
    assert!(n > 0 && m > 0);
    let capacity = u64::from(b) * m;
    assert!(n <= capacity, "count must fit page capacity");
    let slack = capacity - n;
    let log_n = ln(n.into()).1;
    let fac = (1..=u128::from(b)).product();
    let mut upper = i128::from(n) * (log_n - ln(m.into()).0) + (log_n + 1) / 2
        - (i128::from(n) - 1) * SCALE as i128
        - i128::from(m) * ln(fac).0;
    let u = if slack == 0 { 0 } else { argument(slack, m, b) };
    if slack != 0 {
        upper += i128::from(m) * (ln(polynomial(u, b).0).1 - ln(SCALE).0)
            + i128::from(slack) * (ln(SCALE).1 - ln(u).0);
    }
    UpperLogProbability {
        scaled_upper: upper,
        argument: u,
        exact_corner: slack == 0,
        slack,
    }
}

fn conditioned_bits(upper: i128) -> u64 {
    let bits = (-upper).max(0) / ln(2).1;
    u64::try_from(bits).unwrap().saturating_sub(1)
}

pub fn single_lower_bits_floor(upper: &UpperLogProbability) -> u64 {
    conditioned_bits(upper.scaled_upper)
}

pub fn combined_lower_bits_floor(p: &UpperLogProbability, r: &UpperLogProbability) -> u64 {
    conditioned_bits(p.scaled_upper + r.scaled_upper)
}

pub fn bits_to_conservative_bytes(bits: u64) -> u64 {
    bits.div_ceil(8)
}

pub fn exceeds_budget(lower_bits: u64, copies: u64) -> bool {
    let budget_bits = u128::from(BUDGET_GB) * u128::from(GB_BYTES) * 8;
    u128::from(lower_bits) * u128::from(copies) > budget_bits
}
