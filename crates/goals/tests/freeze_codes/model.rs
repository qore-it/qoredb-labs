//! Small exact model of the freeze boundary: A-only base until first update f,
//! C-only replacement at/after f, A cannot learn new answers, B seeds copies.

pub const N: usize = 3;
pub const H: usize = 3;
pub const K: usize = H + 1; // 1..=H epochs, K = never

pub fn worlds() -> Vec<[usize; N]> {
    let mut out = Vec::with_capacity(K.pow(N as u32));
    for code in 0..K.pow(N as u32) {
        out.push(decode(code));
    }
    out
}

pub fn decode(mut code: usize) -> [usize; N] {
    let mut x = [0usize; N];
    for slot in (0..N).rev() {
        x[slot] = code % K + 1;
        code /= K;
    }
    x
}

pub fn ceil_log2(x: usize) -> u32 {
    x.next_power_of_two().ilog2()
}

fn route_c(schedule: u32, i: usize, t: usize) -> bool {
    (schedule >> (i * H + (t - 1))) & 1 != 0
}

/// Direct cut-by-cut transcript check. A serves only the base for t < f_i;
/// C serves the replacement for t >= f_i or the base if copied.
pub fn direct_serves(schedule: u32, f: &[usize; N], copied: u8) -> bool {
    for (i, &first) in f.iter().enumerate() {
        for t in 1..=H {
            let fresh = t >= first;
            if route_c(schedule, i, t) {
                if !fresh && copied & (1 << i) == 0 {
                    return false;
                }
            } else if fresh {
                return false;
            }
        }
    }
    true
}

/// None iff A is asked for a post-update answer. Otherwise the mask of targets
/// where C is asked for the base before f_i.
pub fn direct_required_mask(schedule: u32, f: &[usize; N]) -> Option<u8> {
    let mut need = 0u8;
    for (i, &first) in f.iter().enumerate() {
        for t in 1..=H {
            if route_c(schedule, i, t) {
                if t < first {
                    need |= 1 << i;
                }
            } else if t >= first {
                return None;
            }
        }
    }
    Some(need)
}

/// First post-freeze cut sent to C, or K for never.
pub fn first_cut(schedule: u32) -> [usize; N] {
    let mut g = [K; N];
    for (i, entry) in g.iter_mut().enumerate() {
        for t in 1..=H {
            if route_c(schedule, i, t) {
                *entry = t;
                break;
            }
        }
    }
    g
}

/// Threshold schedule: route A for t < g_i, C for t >= g_i.
pub fn threshold_schedule(g: &[usize; N]) -> u32 {
    let mut s = 0u32;
    for (i, &switch) in g.iter().enumerate() {
        for t in 1..=H {
            if t >= switch {
                s |= 1 << (i * H + (t - 1));
            }
        }
    }
    s
}

pub fn threshold_mask(g: &[usize; N], f: &[usize; N]) -> Option<u8> {
    let mut need = 0u8;
    for i in 0..N {
        if g[i] > f[i] {
            return None;
        }
        if g[i] < f[i] {
            need |= 1 << i;
        }
    }
    Some(need)
}

/// Worlds covered by one threshold vector g with at most r boundary copies.
pub fn cover_mask(g: &[usize; N], r: usize, worlds: &[[usize; N]]) -> u64 {
    let mut mask = 0u64;
    for (idx, f) in worlds.iter().enumerate() {
        if let Some(need) = threshold_mask(g, f)
            && need.count_ones() as usize <= r
        {
            mask |= 1u64 << idx;
        }
    }
    mask
}

/// A schedule is monotone iff, per target, no C at t is followed by A later.
pub fn monotone(schedule: u32) -> bool {
    for i in 0..N {
        let mut saw_c = false;
        for t in 1..=H {
            if route_c(schedule, i, t) {
                saw_c = true;
            } else if saw_c {
                return false;
            }
        }
    }
    true
}
