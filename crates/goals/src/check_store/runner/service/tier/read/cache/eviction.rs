//! Protected eviction and a changed hot set on a budget that fits one range.
use super::shared::{cache, expect, frame_bytes, open, point, proof_free, range_bytes};
use super::{Fixture, Result, Run, ensure, status};

pub(super) struct Eviction {
    pub evictions: u64,
    pub promotions: u64,
    pub demotions: u64,
    pub resident_ranges: u64,
    pub resident_bytes: u64,
    pub protected_ranges: u64,
    pub protected_bytes: u64,
}

pub(super) fn exercise(run: &mut Run<'_>, f: &Fixture) -> Result<Eviction> {
    let (root, dir) = proof_free(run, f, "tiercache-evict")?;
    let server = open(run, &root, f.store, &dir, Some(300), "cache-evict.log")?;
    let mut peer = server.connect()?;
    let cut = f.history.view.cut(3);

    expect(&mut peer, f, point(&cut, "a"))?;
    expect(&mut peer, f, point(&cut, "b"))?;
    let hot = cache(&mut peer, f.store)?;
    ensure(
        hot.hits == 1
            && hot.promotions == 1
            && hot.protected_ranges == 1
            && hot.protected_bytes == 224
            && hot.resident_ranges == 1,
        "the warm range was not the single protected entry",
    )?;

    // A second range cannot fit; with no probation entry the protected one goes.
    let later = f.history.view.cut(6);
    expect(&mut peer, f, point(&later, "a"))?;
    let shifted = cache(&mut peer, f.store)?;
    ensure(
        shifted.misses == 2
            && shifted.admissions == 2
            && shifted.evictions == 1
            && shifted.resident_ranges == 1
            && shifted.resident_bytes == 224
            && shifted.protected_ranges == 0
            && shifted.protected_bytes == 0,
        "a protected entry was not evicted to admit the new hot range",
    )?;

    // The old hot set now costs a whole object again.
    expect(&mut peer, f, point(&cut, "b"))?;
    let changed = cache(&mut peer, f.store)?;
    ensure(
        changed.misses == 3
            && changed.admissions == 3
            && changed.hits == 1
            && changed.evictions == 2
            && changed.promotions == 1
            && changed.demotions == 1
            && changed.resident_ranges == 1
            && changed.resident_bytes == 224
            && changed.protected_ranges == 0,
        "the changed hot set was not a miss and a second eviction",
    )?;
    let reads = status::Status::read(&mut peer)?;
    ensure(
        reads.whole_reads == 3
            && reads.frame_reads == 1
            && reads.frame_bytes == frame_bytes(f, 2)
            && reads.whole_bytes == range_bytes(f, 1) * 2 + range_bytes(f, 4)
            && reads.durable().through == 0,
        "eviction and reloads were not charged as two ranges plus one selected frame",
    )?;
    server.finish(run)?;
    shift(run, f, &root, &dir)?;
    Ok(Eviction {
        evictions: changed.evictions,
        promotions: changed.promotions,
        demotions: changed.demotions,
        resident_ranges: changed.resident_ranges,
        resident_bytes: changed.resident_bytes,
        protected_ranges: changed.protected_ranges,
        protected_bytes: changed.protected_bytes,
    })
}

fn shift(run: &mut Run<'_>, f: &Fixture, root: &str, dir: &str) -> Result<()> {
    let server = open(run, root, f.store, dir, Some(448), "cache-shift.log")?;
    let mut peer = server.connect()?;
    let mut whole = 0;
    let mut frames = 0;
    let mut saved = 0;
    // Protect A through a sweep, then shift to C and finally alternate D and A.
    for (seq, hit) in [
        (1, false),
        (2, true),
        (4, false),
        (7, false),
        (3, true),
        (8, true),
        (10, false),
        (1, false),
        (11, true),
        (2, true),
        (12, true),
        (3, true),
    ] {
        let cut = f.history.view.cut(seq);
        let key = ["a", "b", "c"][(seq as usize - 1) % 3];
        expect(&mut peer, f, point(&cut, key))?;
        if hit {
            frames += frame_bytes(f, seq);
            saved += range_bytes(f, seq) - frame_bytes(f, seq);
        } else {
            whole += range_bytes(f, seq);
        }
        let s = status::Status::read(&mut peer)?;
        ensure(
            s.frame_bytes == frames && s.whole_bytes == whole && s.through == 0,
            "wrong read path during a hot set change",
        )?;
    }
    let s = cache(&mut peer, f.store)?;
    ensure(
        (s.hits, s.misses, s.admissions, s.evictions) == (7, 5, 5, 3)
            && (s.promotions, s.demotions) == (6, 5)
            && (s.resident_bytes, s.protected_bytes) == (448, 224)
            && s.saved_bytes == saved,
        "cache did not retain a reused range and then follow the new hot set",
    )?;
    status::accounting(&mut peer)?;
    server.finish(run)
}
