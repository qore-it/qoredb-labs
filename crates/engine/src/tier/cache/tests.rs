use super::*;
use std::sync::Barrier;
use std::thread;

fn key(i: u64) -> CacheKey {
    CacheKey([1; 16], i, Locator::new(&[42; 600]))
}

fn insert(c: &ProofCache, i: u64, rows: usize) {
    let len = 116 + 36 * rows;
    c.learn(key(i), rows, len, || Ok(vec![0; len])).unwrap();
}

fn hit(c: &ProofCache, i: u64) {
    let proof = c.find(key(i)).expect("proof resident");
    c.hit(key(i), &proof, 120);
}

fn check(c: &ProofCache) -> TierCacheStatus {
    let stats = c.status(StoreId([1; 16]));
    let state = c.state();
    assert_eq!(
        state.entries.len(),
        state.probation.len() + state.protected.len()
    );
    assert_eq!(stats.resident_ranges, state.entries.len());
    assert_eq!(stats.protected_ranges, state.protected.len());
    assert!(state.victims.by_end.len() <= state.protected.len());
    assert_eq!(state.victims.by_end.len(), state.victims.by_age.len());
    for (end, stamp) in &state.victims.by_end {
        assert_eq!(state.victims.by_age.get(stamp), Some(end));
        assert!(!state.entries.contains_key(&key(*end)));
    }
    assert_eq!(
        stats.admissions - stats.evictions,
        stats.resident_ranges as u64
    );
    assert_eq!(
        stats.promotions - stats.demotions,
        stats.protected_ranges as u64
    );
    assert_eq!(
        stats.misses,
        stats.admissions + stats.races + stats.singletons + stats.oversized
    );
    let (mut total, mut hot) = (0, 0);
    for (k, e) in &state.entries {
        let list = if e.protected {
            hot += e.proof.len();
            &state.protected
        } else {
            &state.probation
        };
        assert!(list.get(&e.stamp) == Some(k));
        total += e.proof.len();
    }
    assert_eq!(stats.resident_bytes, total);
    assert_eq!(stats.protected_bytes, hot);
    assert!(total <= stats.budget_bytes && hot <= stats.protected_limit);
    assert!(stats.resident_ranges <= ENTRY_LIMIT);
    stats
}

#[test]
fn two_segments_absorb_a_sweep_then_follow_a_new_hot_set() {
    let c = ProofCache::new(448);
    insert(&c, 1, 3);
    hit(&c, 1);
    for i in 2..=15 {
        insert(&c, i, 3);
        assert!(c.find(key(1)).is_some());
        assert!(c.find(key(i)).is_some());
        check(&c);
    }
    hit(&c, 15);
    insert(&c, 16, 3);
    assert!(c.find(key(1)).is_none());
    hit(&c, 15);
    let stats = check(&c);
    assert_eq!(
        (
            stats.promotions,
            stats.demotions,
            stats.hits,
            stats.evictions
        ),
        (2, 1, 3, 14)
    );
    assert_eq!(stats.saved_bytes, 1440);
}

#[test]
fn returning_victims_displace_idle_proofs_across_many_cache_widths() {
    for width in [2, 3, 4, 8, 16, 32] {
        let c = ProofCache::new(224 * width);
        let slots = width as u64;
        let protected = slots * 3 / 4;
        for i in 1..=protected {
            insert(&c, i, 3);
            hit(&c, i);
        }
        for turn in 0..6 {
            for i in slots + 1..=2 * slots {
                if c.find(key(i)).is_some() {
                    hit(&c, i);
                } else {
                    assert!(
                        turn < 2,
                        "old protected entries blocked the replacement set"
                    );
                    insert(&c, i, 3);
                }
                check(&c);
            }
        }
        assert_eq!(check(&c).hits, 5 * slots);
    }
}

#[test]
fn a_recent_protected_hit_outweighs_an_older_eviction_hint() {
    let c = ProofCache::new(448);
    insert(&c, 1, 3);
    hit(&c, 1);
    insert(&c, 2, 3);
    insert(&c, 3, 3);
    hit(&c, 1);
    insert(&c, 2, 3);
    assert!(c.find(key(1)).is_some());
    assert!(c.find(key(3)).is_none());
    assert_eq!(check(&c).demotions, 0);
}

#[test]
fn variable_size_admission_evicts_multiple_records_but_never_on_bypass() {
    let c = ProofCache::new(564);
    for i in 1..=3 {
        insert(&c, i, 2);
        hit(&c, i);
    }
    assert_eq!(check(&c).resident_bytes, 564);
    for (n, len) in [(1, 152), (20, 836)] {
        c.learn(key(4), n, len, || panic!("bypassed proof was built"))
            .unwrap();
    }
    let state = check(&c);
    assert_eq!(
        (state.oversized, state.singletons, state.evictions),
        (1, 1, 0)
    );
    insert(&c, 5, 12);
    assert_eq!(check(&c).evictions, 3);
    hit(&c, 5);
    assert_eq!(check(&c).protected_bytes, 0);
}

#[test]
fn hit_in_flight_can_outlive_eviction_but_cannot_promote_a_replacement() {
    let c = ProofCache::new(224);
    insert(&c, 7, 3);
    let old = c.find(key(7)).unwrap();
    let mut wrong = key(7);
    wrong.0 = [2; 16];
    assert!(c.find(wrong).is_none());
    wrong = key(7);
    wrong.2 = Locator::new(&[41; 600]);
    assert!(c.find(wrong).is_none());
    insert(&c, 8, 3);
    insert(&c, 7, 3);
    c.hit(key(7), &old, 80);
    let s = check(&c);
    assert_eq!((s.hits, s.saved_bytes, s.promotions), (1, 520, 0));
}

#[test]
fn duplicate_builds_race_outside_the_mutex_and_have_one_owner() {
    let c = ProofCache::new(1024);
    let barrier = Barrier::new(8);
    thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| {
                c.learn(key(7), 3, 224, || {
                    barrier.wait();
                    Ok(vec![0; 224])
                })
                .unwrap()
            });
        }
    });
    let s = check(&c);
    assert_eq!(
        (s.misses, s.admissions, s.races, s.resident_bytes),
        (8, 1, 7, 224)
    );
}

#[test]
fn tiny_records_cannot_exceed_the_independent_metadata_limit() {
    let c = ProofCache::new(super::super::MAX_TIER_CACHE_BYTES);
    for i in 0..=(ENTRY_LIMIT + 4) as u64 {
        insert(&c, i, 2);
    }
    let stats = check(&c);
    assert_eq!((stats.resident_ranges, stats.evictions), (ENTRY_LIMIT, 5));
    assert!(stats.resident_bytes < stats.budget_bytes);
}
