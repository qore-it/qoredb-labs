//! Frozen feed, run-local descriptors and the independent selection scan.
use qoredb_goals::{edge::digest, temporal::Fact, weave};
use std::collections::BTreeSet;

pub const RUNS: usize = 2;
pub const KEYS: usize = weave::KEYS;
pub const BRANCHES: usize = 4;
pub const BAND: usize = weave::BAND;
pub const FEED_PAGES: usize = 5;

fn flat(band: usize, slot: usize, key: usize) -> usize {
    (band * BAND + slot) * KEYS + key
}

#[derive(Clone)]
pub struct Feed {
    pub runs: Vec<Vec<Fact>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Event {
    pub pos: usize,
    pub time: u32,
    pub run: usize,
    pub band: usize,
    pub slot: usize,
    pub deleted: bool,
}

impl Feed {
    pub fn fact(&self, run: usize, band: usize, slot: usize, key: usize) -> &Fact {
        &self.runs[run][flat(band, slot, key)]
    }

    pub fn path(&self, key: usize, branch: usize) -> Vec<Event> {
        let n = BAND * (self.runs.len() + usize::from(branch != 0));
        (1..=n)
            .map(|pos| {
                let (run, band, slot) = weave::location(branch, pos);
                let f = self.fact(run, band, slot, key);
                Event {
                    pos,
                    time: u32::try_from(f.effective).expect("bounded clock"),
                    run,
                    band,
                    slot,
                    deleted: f.deleted,
                }
            })
            .collect()
    }

    pub fn paths(&self, shape: &str) -> Result<Vec<Vec<Event>>, String> {
        let mut ids = BTreeSet::new();
        if self.runs.is_empty()
            || self.runs.iter().any(|run| {
                run.len() != KEYS * BRANCHES * BAND || run.iter().any(|r| !ids.insert(r.version))
            })
        {
            return Err("missing transaction or aliased identities".into());
        }
        let mut out = Vec::with_capacity(weave::PATHS);
        for key in 0..KEYS {
            for branch in 0..BRANCHES {
                let events = self.path(key, branch);
                let mut prior = 0;
                for e in &events {
                    let v = winner_fact(self, key, *e);
                    if v.predecessor != prior {
                        return Err("broken cross-run path".into());
                    }
                    prior = v.version;
                }
                let want = weave::clocks(shape, key, branch, self.runs.len());
                if events.iter().map(|e| e.time).ne(want) {
                    return Err("feed disagrees with the frozen path clocks".into());
                }
                out.push(events);
            }
        }
        Ok(out)
    }
}

pub fn version(
    plan: &[u8; 32],
    shape: &str,
    run: usize,
    key: usize,
    band: usize,
    slot: usize,
) -> u64 {
    let h = digest(
        b"weave-version",
        &[
            plan,
            shape.as_bytes(),
            &(run as u64).to_le_bytes(),
            &(key as u64).to_le_bytes(),
            &(band as u64).to_le_bytes(),
            &(slot as u64).to_le_bytes(),
        ],
    );
    (u64::from_le_bytes(h[..8].try_into().unwrap()) & i64::MAX as u64).max(1)
}

pub fn facts(shape: &str, plan: &[u8; 32]) -> Result<Vec<Vec<Fact>>, String> {
    let clock: Vec<Vec<u32>> = (0..weave::PATHS)
        .map(|i| weave::clocks(shape, i / BRANCHES, i % BRANCHES, RUNS))
        .collect();
    let mut runs = Vec::with_capacity(RUNS);
    for run in 0..RUNS {
        let mut seen = BTreeSet::new();
        let mut out = Vec::with_capacity(weave::PATHS * BAND);
        for band in 0..BRANCHES {
            for slot in 0..BAND {
                for key in 0..KEYS {
                    let branch = if band == 0 { 0 } else { band };
                    let pos = if band == 0 {
                        run * BAND + slot + 1
                    } else {
                        BAND * (run + 1) + slot + 1
                    };
                    let effective = *clock[key * BRANCHES + branch]
                        .get(pos - 1)
                        .ok_or("clock outside the path")?
                        as i64;
                    let predecessor = if slot > 0 {
                        version(plan, shape, run, key, band, slot - 1)
                    } else if run > 0 {
                        version(plan, shape, run - 1, key, band, BAND - 1)
                    } else if band == 0 {
                        0
                    } else {
                        version(plan, shape, run, key, 0, BAND - 1)
                    };
                    let id = version(plan, shape, run, key, band, slot);
                    if !seen.insert(id) {
                        return Err("repeated run-local version identifier".into());
                    }
                    out.push(Fact {
                        key: (key + 1) as u32,
                        version: id,
                        effective,
                        position: (slot + 1 + BAND * usize::from(band != 0)) as u16,
                        band: band as u8,
                        deleted: shape == "Corrections" && branch == 1 && run == 1 && slot == 1,
                        predecessor,
                    });
                }
            }
        }
        runs.push(out);
    }
    Ok(runs)
}

pub fn encode(facts: &[Fact]) -> Vec<u8> {
    qoredb_goals::temporal::index::feed(facts)
}

pub fn decode(bytes: &[u8]) -> Result<Vec<Fact>, String> {
    if bytes.len() != FEED_PAGES * weave::PAGE
        || bytes[KEYS * BRANCHES * BAND * 32..].iter().any(|&b| b != 0)
    {
        return Err("incomplete replay feed".into());
    }
    let mut facts = Vec::with_capacity(weave::PATHS * BAND);
    let mut seen = BTreeSet::new();
    for band in 0..BRANCHES {
        for slot in 0..BAND {
            for key in 0..KEYS {
                let start = 32 * flat(band, slot, key);
                let f = Fact::parse(&bytes[start..start + 32])?;
                if f.band as usize != band
                    || f.slot() != slot
                    || f.position as usize != slot + 1 + BAND * usize::from(band != 0)
                    || f.key as usize != key + 1
                    || !(0..=i64::from(u32::MAX)).contains(&f.effective)
                    || !seen.insert(f.version)
                {
                    return Err("reordered, repeated or foreign replay descriptor".into());
                }
                facts.push(f);
            }
        }
    }
    Ok(facts)
}

pub fn bounds(events: &[Event]) -> BTreeSet<i64> {
    let mut out = BTreeSet::new();
    out.insert(i64::MIN);
    out.insert(i64::MAX);
    for e in events {
        let t = i64::from(e.time);
        out.insert(t);
        out.insert(t.saturating_sub(1));
        out.insert(t.saturating_add(1));
    }
    out
}

pub fn winner(events: &[Event], cut: usize, bound: i64) -> Option<Event> {
    events
        .iter()
        .filter(|e| e.pos <= cut && i64::from(e.time) <= bound)
        .max_by_key(|e| (e.time, e.pos))
        .copied()
}

pub fn winner_fact(feed: &Feed, key: usize, event: Event) -> &Fact {
    feed.fact(event.run, event.band, event.slot, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan() -> [u8; 32] {
        let mut p = [7u8; 32];
        p[0] = 1;
        p
    }

    #[test]
    fn run_local_links_cannot_substitute_for_the_shared_cut() {
        let mut runs = facts("Forward", &plan()).unwrap();
        runs[1][0].predecessor = 0;
        assert!(Feed { runs }.paths("Forward").is_err());
    }

    #[test]
    fn feed_round_trip_preserves_paths() {
        for shape in weave::SHAPES {
            let runs = facts(shape, &plan()).unwrap();
            let mut back_runs = vec![];
            for facts in &runs {
                let raw = encode(facts);
                back_runs.push(decode(&raw).unwrap());
            }
            let feed = Feed { runs };
            let back = Feed { runs: back_runs };
            for key in 0..KEYS {
                for branch in 0..BRANCHES {
                    assert_eq!(back.path(key, branch), feed.path(key, branch));
                    assert!(
                        back.path(key, branch)
                            .iter()
                            .map(|e| e.time)
                            .eq(weave::clocks(shape, key, branch, RUNS))
                    );
                }
            }
            assert!(back.paths(shape).is_ok());
        }
    }

    #[test]
    fn corrections_delete_then_restore() {
        let feed = Feed {
            runs: facts("Corrections", &plan()).unwrap(),
        };
        let path = feed.path(0, 1);
        assert!(path.iter().find(|e| e.pos == 20).unwrap().deleted);
        assert!(!path.iter().find(|e| e.pos == 21).unwrap().deleted);
        assert_eq!(path.iter().filter(|e| e.deleted).count(), 1);
    }

    #[test]
    fn selection_respects_cut_and_bound() {
        let feed = Feed {
            runs: facts("Ties", &plan()).unwrap(),
        };
        let path = feed.path(3, 2);
        let all = winner(&path, path.len(), i64::MAX).unwrap();
        assert!(winner(&path, all.pos - 1, i64::MAX).is_none_or(|e| e.pos != all.pos));
        assert_eq!(winner(&path, path.len(), i64::MIN), None);
    }
}
