//! A necessary condition on the number of sector outputs. Only the
//! first flush of each new member is counted, never a later rewrite.
fn pairs(n: u128) -> u128 {
    n * n.saturating_sub(1) / 2
}

fn required(t: u128, shards: u128, p: u128, r: u128) -> u128 {
    let n = t - r;
    let k = n / p;
    shards * (p * pairs(k) + (n % p) * k) + pairs(r + 1)
}

pub fn possible(t: u128, h: u128, shards: u128, slots: u128, drain: bool, p: u128) -> bool {
    assert!(slots > 0 && shards > 0);
    if p == 0 {
        return t == 0 || (!drain && t <= h);
    }
    let ticks = t.saturating_sub(u128::from(drain));
    let cap = h.min(ticks);
    let available = ticks * cap - pairs(cap);
    // No sector can collect more arrivals than its shard received.
    // An entirely untouched active shard also costs a pending entry.
    let width = slots.min(t.div_ceil(shards));
    let mut lo = t
        .saturating_sub(p * width)
        .max(t.min(shards).saturating_sub(p));
    let mut hi = if drain { 0 } else { h.min(t) };
    if lo > hi {
        return false;
    }
    // One additional pending name saves the marginal wait of removing
    // a name from the largest group, but increases pending wait by r+1.
    while lo < hi {
        let r = (lo + hi) / 2;
        if r + 1 >= shards * ((t - r - 1) / p) {
            hi = r;
        } else {
            lo = r + 1;
        }
    }
    required(t, shards, p, lo) <= available
}

pub fn outputs(t: u128, h: u128, shards: u128, slots: u128, drain: bool) -> u128 {
    let fits = |p| possible(t, h, shards, slots, drain, p);
    let (mut lo, mut hi) = (0, t);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if fits(mid) {
            hi = mid;
        } else {
            lo = mid + 1;
        }
    }
    assert!(fits(lo) && (lo == 0 || !fits(lo - 1)));
    lo
}

#[test]
fn convex_minimum_matches_all_pending_counts() {
    for t in 1..=24 {
        for h in 0..=t {
            for shards in 1..=7 {
                for slots in 1..=5 {
                    for drain in [false, true] {
                        let available = (1..=t - u128::from(drain)).map(|i| i.min(h)).sum::<u128>();
                        let max_left = if drain { 0 } else { h };
                        let slow = (0..=t)
                            .find(|&p| {
                                (0..=max_left).any(|r| {
                                    if p == 0 {
                                        return r == t;
                                    }
                                    if t - r > p * slots
                                        || t.min(shards) > p + r
                                        || (t - r).div_ceil(p) > t.div_ceil(shards)
                                    {
                                        return false;
                                    }
                                    let wait = (0..t - r).map(|i| shards * (i / p)).sum::<u128>();
                                    wait + (1..=r).sum::<u128>() <= available
                                })
                            })
                            .unwrap();
                        assert_eq!(outputs(t, h, shards, slots, drain), slow);
                    }
                }
            }
        }
    }
}
