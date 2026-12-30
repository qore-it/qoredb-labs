use super::{
    Rows, Values,
    files::{Binding, Image, Work},
    fixture,
    history::{self, History},
};
use qoredb_goals::{canonical::sha256_hex, synthesis::freeze::Route};
use serde::{Deserialize, Serialize};
use std::{
    cell::Cell,
    fs::{self, File},
    io::Write,
    path::Path,
};

pub(super) const SLOTS: u16 = 256;
const BASE: u64 = 12;
const FROZEN_DECISIONS: u64 = 22;

pub(super) fn boundary(slot: u16) -> u64 {
    if slot % 128 < 64 {
        BASE
    } else {
        FROZEN_DECISIONS
    }
}

fn tip(slot: u16) -> u64 {
    match slot / 64 {
        0 => 32,
        2 => 20,
        _ => 52,
    }
}

fn turn((slot, at): (u16, u64)) -> u8 {
    u8::try_from(at.saturating_sub(boundary(slot))).unwrap()
}

pub(super) struct Timeline {
    pub prefix: Rows,
    pub suffix: Rows,
    pub first: Vec<u8>,
    pub inherited_materialized: usize,
}

impl Timeline {
    pub fn build(h: &History) -> Self {
        let mut state = Self {
            prefix: Rows::new(),
            suffix: Rows::new(),
            first: vec![0; usize::from(SLOTS)],
            inherited_materialized: 0,
        };
        let mut heads = [0; 2];
        for (i, batch) in fixture::submissions(h).into_iter().enumerate() {
            let ordinal = i as u64 + 1;
            for (slot, (at, changes)) in batch {
                let address = (slot, at);
                let offset = turn(address);
                assert_eq!(offset == 0, ordinal <= FROZEN_DECISIONS);
                if slot % 128 < 64 {
                    heads[usize::from(slot / 128)] = at;
                }
                if slot < 64 && at <= history::FORK {
                    // Pay for inherited rows in the side namespace so a
                    // branch point really needs just one proof.
                    state.inherited_materialized += changes.len();
                    assert!(
                        state
                            .prefix
                            .insert((slot + 128, at), changes.clone())
                            .is_none()
                    );
                }
                if offset == 0 {
                    assert!(state.prefix.insert(address, changes).is_none());
                } else {
                    let t = &mut state.first[usize::from(slot)];
                    if *t == 0 {
                        *t = offset;
                    }
                    assert!(state.suffix.insert(address, changes).is_none());
                }
            }
            if ordinal == FROZEN_DECISIONS {
                assert_eq!(heads, [BASE, BASE]);
            }
        }
        assert_eq!(heads, [32, 20]);
        state
    }

    pub fn complete(&self) -> Rows {
        let mut rows = self.prefix.clone();
        rows.extend(self.suffix.clone());
        rows
    }
}

#[derive(Default, Serialize)]
pub(super) struct CopyWork {
    pub source: Work,
    pub suffix_changes: usize,
    pub suffix_delta_bytes: usize,
    pub values: usize,
    pub encoded_seed_bytes: usize,
    pub early_buckets: usize,
    pub same_turn_keys_saved: usize,
}

pub(super) fn assemble(source: &Image, route: &Route) -> Result<(Rows, CopyWork), String> {
    let mut work = CopyWork::default();
    let mut rows = Rows::new();
    let mut first = vec![0; usize::from(SLOTS)];
    for id in 0..SLOTS {
        let base = boundary(id);
        let mut winners = source.read((id, base), &mut work.source)?;
        let mut prior = winners.clone();
        // Deliberately expensive independent extraction from B. Version
        // identities change even when payloads repeat. A deletion is a row.
        for pin in base + 1..=tip(id) {
            let next = source.read((id, pin), &mut work.source)?;
            if prior.keys().any(|key| !next.contains_key(key)) {
                return Err("missing prior row".into());
            }
            let edits: Values = next
                .iter()
                .filter(|(k, v)| prior.get(*k) != Some(*v))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            if !edits.is_empty() {
                if first[usize::from(id)] == 0 {
                    first[usize::from(id)] = turn((id, pin));
                }
                work.suffix_changes += edits.len();
                work.suffix_delta_bytes += serde_json::to_vec(&edits).unwrap().len();
                rows.insert((id, pin), edits);
            }
            prior = next;
        }
        let g = route.switch(id)?;
        if g == 0 {
            continue;
        }
        // A winner overwritten AT the switch is never read on C. A
        // winner changed later is still needed by intermediate pins.
        if let Some(overwrite) = rows.get(&(id, base + u64::from(g))) {
            for key in overwrite.keys() {
                work.same_turn_keys_saved += usize::from(winners.remove(key).is_some());
            }
        }
        if !winners.is_empty() {
            work.values += winners.len();
            work.encoded_seed_bytes += serde_json::to_vec(&winners).unwrap().len();
            rows.insert((id, base), winners);
        }
    }
    work.early_buckets = route.seeds(&first)?.len();
    Ok((rows, work))
}

// A root proves the supplied rows, not completeness of the builder.
// Independently check the placement against B before losing B.
pub(super) fn audit(
    closed: &Image,
    source: &Image,
    candidate: &Image,
    route: &Route,
    work: &mut Work,
) -> Result<(), String> {
    for id in 0..SLOTS {
        for pin in 0..=tip(id) {
            let target = (id, pin);
            let expected = source.read(target, work)?;
            let actual = if route.incoming(id, turn(target))? {
                candidate.read(target, work)?
            } else {
                closed.read(target, work)?
            };
            if expected != actual {
                return Err("uncovered version".into());
            }
        }
    }
    Ok(())
}

#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Placement {
    pub domain: String,
    pub side: String,
    pub epoch: u64,
    pub width: usize,
    pub clocks: Vec<u8>,
    pub prefix: Binding,
    pub suffix: Binding,
}

pub(super) struct Fence {
    current: Cell<u64>,
    digest: String,
    pairs: Vec<(Identity, Identity)>,
}

type Identity = (u64, u64);

pub(super) struct Home<'a> {
    pub base: &'a Path,
    pub changes: &'a Path,
    pub selection: &'a Path,
}

impl Placement {
    fn digest(&self) -> String {
        sha256_hex(&serde_json::to_vec(self).unwrap())
    }

    fn issue(&self, pairs: Vec<(Identity, Identity)>) -> Fence {
        Fence {
            current: Cell::new(self.epoch),
            digest: self.digest(),
            pairs,
        }
    }

    pub fn save(&self, path: &Path) -> usize {
        let bytes = serde_json::to_vec(self).unwrap();
        let mut file = File::create_new(path).unwrap();
        file.write_all(&bytes).unwrap();
        file.sync_all().unwrap();
        bytes.len()
    }

    pub fn load(path: &Path) -> Self {
        serde_json::from_slice(&fs::read(path).unwrap()).unwrap()
    }

    // The prefix was independently sealed before the outage. Admission
    // checks B's equivalent boundary and all routed suffix results.
    pub fn admit(
        &self,
        h: &History,
        original: (&Binding, &Image, Identity),
        source: &Image,
        path: &Path,
        work: &mut Work,
    ) -> Result<Fence, String> {
        if &self.prefix != original.0
            || self.domain != h.main.store_id.to_string()
            || self.side != h.side.branch_id.to_string()
            || self.epoch != 1
        {
            return Err("wrong selection".into());
        }
        let proposal = Route::decode(usize::from(SLOTS), self.width, &self.clocks)?;
        let candidate = self.suffix.open(path)?;
        audit(original.1, source, &candidate, &proposal, work)?;
        Ok(self.issue(vec![(original.2, candidate.identity()?)]))
    }

    pub fn handback(&self, old: &Fence, homes: [&Home<'_>; 2]) -> Result<Fence, String> {
        if old.current.get() != self.epoch || old.digest != self.digest() {
            return Err("invalid transfer authority".into());
        }
        let mut placed = self.clone();
        placed.epoch += 1;
        let expected = serde_json::to_vec(&placed).unwrap();
        let mut pairs = Vec::new();
        for home in homes {
            let prefix = self.prefix.open(home.base)?;
            let suffix = self.suffix.open(home.changes)?;
            pairs.push((prefix.identity()?, suffix.identity()?));
        }
        if pairs[0].0 == pairs[1].0
            || pairs[0].1 == pairs[1].1
            || old.pairs.as_slice() != [(pairs[0].0, pairs[1].1)]
        {
            return Err("wrong or repeated replacement".into());
        }
        for home in homes {
            self.prefix.verify(home.base)?;
            self.suffix.verify(home.changes)?;
            if fs::read(home.selection).map_err(|e| e.to_string())? != expected {
                return Err("unverified selection".into());
            }
        }
        old.withdraw();
        Ok(placed.issue(pairs))
    }

    pub fn mount<'a>(
        &self,
        fence: &'a Fence,
        prefix: &Path,
        suffix: &Path,
    ) -> Result<View<'a>, String> {
        if self.epoch == 0 || fence.current.get() != self.epoch || self.digest() != fence.digest {
            return Err("stale placement".into());
        }
        let route = Route::decode(usize::from(SLOTS), self.width, &self.clocks)?;
        let base = self.prefix.open(prefix)?;
        let incoming = self.suffix.open(suffix)?;
        if !fence
            .pairs
            .contains(&(base.identity()?, incoming.identity()?))
        {
            return Err("wrong installation".into());
        }
        Ok(View {
            epoch: self.epoch,
            fence,
            route,
            prefix: base,
            suffix: incoming,
            work: Work::default(),
            to_c: 0,
        })
    }
}

impl Fence {
    pub fn withdraw(&self) {
        self.current.set(0);
    }
}

pub(super) struct View<'a> {
    epoch: u64,
    fence: &'a Fence,
    route: Route,
    prefix: Image,
    suffix: Image,
    pub work: Work,
    pub to_c: usize,
}

impl View<'_> {
    pub fn get(&mut self, target: (u16, u64)) -> Result<Values, String> {
        if self.fence.current.get() != self.epoch || target.0 >= SLOTS || target.1 > tip(target.0) {
            return Err("expired or invalid view".into());
        }
        let file = if self.route.incoming(target.0, turn(target))? {
            self.to_c += 1;
            &self.suffix
        } else {
            &self.prefix
        };
        file.read(target, &mut self.work)
    }
}
