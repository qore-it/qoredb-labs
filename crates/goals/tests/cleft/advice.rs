//! Pure one-copy Cleft advice lower bound at scale.
//!
//! Family: g=floor(n/w) disjoint clusters of w=r*b+1 consecutive
//! names. Each cluster chooses one of c_i disjoint w-key blocks in a
//! dedicated subrange; block capacities are equalized over the
//! 2^128 address space (with n-g*w fixed leftover keys reserved).
//! A fixed monotone route has at most n-1 strict page increases, so
//! it can mark at most n-1 blocks. If k_i selected blocks are marked
//! in cluster i, it covers at most product(k_i) inputs, where
//! sum(k_i)<=n-1. Both products use equalized integer capacities.
//! Directed log intervals bound log2(product(c_i)/product(k_i)).

use super::logs;

const KEY_SPACE: u128 = u128::MAX; // 2^128 - 1, handled with +1 below

fn space_blocks(w: u128, leftover: u128) -> u128 {
    // floor((2^128 - leftover) / w), with 0 <= leftover < w.
    let q = KEY_SPACE / w;
    let rem = KEY_SPACE % w;
    let rem2 = rem + 1;
    let (base, residue) = if rem2 == w { (q + 1, 0) } else { (q, rem2) };
    if residue >= leftover {
        base
    } else {
        base.saturating_sub(1)
    }
}

// logs::ln multiplies its argument by SCALE before division. Split
// larger integers around a multiple of 2^k so both factors stay below
// 2^70; ln(q*2^k) <= ln(x) < ln((q+1)*2^k) encloses the remainder.
fn ln_interval(x: u128) -> (i128, i128) {
    assert!(x > 0);
    if x <= (1_u128 << 70) {
        return logs::ln(x);
    }
    let shift = x.ilog2() - 60;
    let q = x >> shift;
    let k = shift as i128;
    let (two_lo, two_hi) = logs::ln(2);
    let low = logs::ln(q).0 + k * two_lo;
    let high = logs::ln(q + 1).1 + k * two_hi;
    (low, high)
}

fn lower_log2_scaled(x: u128, ln2_hi: i128) -> i128 {
    let scale = logs::SCALE as i128;
    ln_interval(x).0 * scale / ln2_hi
}

fn upper_log2_scaled(x: u128, ln2_lo: i128) -> i128 {
    let scale = logs::SCALE as i128;
    let numerator = ln_interval(x).1 * scale;
    (numerator + ln2_lo - 1) / ln2_lo
}

pub fn bytes(n: u128, b: u128, r: u128) -> u128 {
    assert!(n > 0 && b > 0 && r > 0, "positive Cleft parameters");
    let w = b
        .checked_mul(r)
        .and_then(|v| v.checked_add(1))
        .expect("w=r*b+1 fits u128");
    let g = n / w;
    if g == 0 {
        return 0;
    }
    let leftover = n - g * w;
    let blocks = space_blocks(w, leftover);
    if blocks < g {
        return 0;
    }
    let c_low = blocks / g;
    let c_rem = blocks % g;
    let breakpoints = n - 1;
    let k_low = breakpoints / g;
    let k_rem = breakpoints % g;
    if k_low == 0 {
        return 0;
    }
    let (ln2_lo, ln2_hi) = logs::ln(2);
    let scale = logs::SCALE as i128;
    let mut family_low = 0_i128;
    for (capacity, count) in [(c_low, g - c_rem), (c_low + 1, c_rem)] {
        if count > 0 {
            family_low += lower_log2_scaled(capacity, ln2_hi) * count as i128;
        }
    }
    let mut route_high = 0_i128;
    for (covered, count) in [(k_low, g - k_rem), (k_low + 1, k_rem)] {
        if count > 0 {
            route_high += upper_log2_scaled(covered, ln2_lo) * count as i128;
        }
    }
    // family_low <= log2(F)*SCALE and route_high >= log2(K)*SCALE.
    let difference = family_low - route_high;
    if difference <= 0 {
        return 0;
    }
    let byte_scale = 8 * scale;
    ((difference + byte_scale - 1) / byte_scale) as u128
}
