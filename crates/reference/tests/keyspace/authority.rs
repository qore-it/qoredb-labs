//! Single trusted publisher; the upstream decision log and a live,
//! rollback-free selection fence are inputs, not a quorum implementation.
use super::{
    geometry::FULL,
    media::{Device, Guard, Meter, Result, digest},
    packing::Receipt,
    tree::{Batch, Key, Link, Tree, key, position},
};
use qoredb::StoreId;
use std::{
    collections::BTreeMap,
    fs::{self, File},
    io::Write,
    path::Path,
};

pub const HEAD: usize = 97;
const HOT: usize = 4;

#[derive(Clone)]
pub struct Snapshot {
    pub ids: [StoreId; 2],
    pub tree: Tree,
    pub tail: Vec<Receipt>,
}
impl Snapshot {
    pub fn bytes(&self) -> Vec<u8> {
        let mut out = vec![0; HEAD];
        out[..8].copy_from_slice(b"QKEY0001");
        out[8..24].copy_from_slice(&self.ids[0].0);
        out[24..40].copy_from_slice(&self.ids[1].0);
        out[40..48].copy_from_slice(&self.tree.through.to_le_bytes());
        out[48] = self.tree.height;
        if let Some(link) = self.tree.top {
            link.encode(&mut out[49..]);
        }
        out.extend_from_slice(self.tail.as_flattened());
        out
    }
    pub fn open(dir: &Path, site: &str, gate: &Gate) -> Result<Self> {
        let raw = fs::read(dir.join(site)).map_err(|_| "home unavailable")?;
        if !gate.allowed || digest(&raw) != gate.selected {
            return Err("not selected");
        }
        if raw.len() < HEAD || &raw[..8] != b"QKEY0001" {
            return Err("header");
        }
        let ids = [
            StoreId(raw[8..24].try_into().unwrap()),
            StoreId(raw[24..40].try_into().unwrap()),
        ];
        let through = u64::from_le_bytes(raw[40..48].try_into().unwrap());
        let height = raw[48];
        let top = (height != 0).then(|| Link::decode(&raw[49..]));
        let (tail, rest) = raw[HEAD..].as_chunks::<128>();
        if (through == 0) != top.is_none()
            || !rest.is_empty()
            || tail.len() > HOT
            || tail
                .iter()
                .enumerate()
                .any(|(i, r)| through.checked_add(i as u64 + 1) != Some(position(r)))
        {
            return Err("incomplete root");
        }
        Ok(Self {
            ids,
            tree: Tree {
                through,
                height,
                top,
            },
            tail: tail.to_vec(),
        })
    }
    pub fn resolve(
        &self,
        gate: &Gate,
        media: &mut Device<'_>,
        scope: [StoreId; 2],
        k: Key,
    ) -> Result<Pending> {
        if scope != self.ids || !matches!(k[0], 1 | 2) {
            return Err("wrong scope");
        }
        gate.check(self)?;
        media.touched.clear();
        let hit = if let Some(row) = self.tail.iter().find(|r| key(r) == k) {
            Some(*row)
        } else {
            self.tree.find(k, media)?
        };
        Ok(Pending {
            selected: gate.selected,
            policy: gate.policy,
            hit,
            guards: std::mem::take(&mut media.touched),
        })
    }
}

pub struct Pending {
    selected: [u8; 32],
    policy: u64,
    hit: Option<Receipt>,
    guards: Vec<Guard>,
}
impl Pending {
    pub fn release(self, gate: &Gate, intent: Option<&str>) -> Result<Option<Receipt>> {
        if !gate.allowed || self.policy != gate.policy || self.selected != gate.selected {
            return Err("stale answer");
        }
        if self.guards.iter().any(|g| !g.live()) {
            return Err("lost selected bytes");
        }
        if let (Some(row), Some(expected)) = (self.hit, intent)
            && expected.as_bytes() != &row[8..72]
        {
            return Err("changed intent");
        }
        Ok(self.hit)
    }
}

#[derive(Default)]
pub struct Gate {
    selected: [u8; 32],
    policy: u64,
    allowed: bool,
    pub home_bytes: u64,
}
impl Gate {
    pub fn permit(&mut self, enabled: bool) {
        self.policy = self.policy.checked_add(1).unwrap();
        self.allowed = enabled;
    }
    pub fn check(&self, state: &Snapshot) -> Result<()> {
        if !self.allowed || self.selected != digest(&state.bytes()) {
            Err("stale root")
        } else {
            Ok(())
        }
    }
    fn publish(&mut self, dir: &Path, state: &Snapshot) {
        let bytes = state.bytes();
        let sites = if state.tree.through + state.tail.len() as u64 >= 52 {
            ["B", "C"]
        } else {
            ["A", "B"]
        };
        for site in sites {
            let path = dir.join(site);
            let tmp = dir.join("incoming");
            let mut f = File::create_new(&tmp).unwrap();
            f.write_all(&bytes).unwrap();
            f.sync_all().unwrap();
            fs::rename(&tmp, &path).unwrap();
            File::open(dir).unwrap().sync_all().unwrap();
            self.home_bytes += bytes.len() as u64;
            assert_eq!(fs::read(path).unwrap(), bytes);
        }
        self.selected = digest(&bytes);
    }
}

pub struct Trial<'a> {
    pub dir: &'a Path,
    pub state: Snapshot,
    pub gate: Gate,
    pub meter: Meter,
    pub leaves: usize,
    pub nodes: usize,
    pub splits: usize,
    pub heights: Vec<u64>,
    pub retired: usize,
    pub peak_roles: usize,
    live: BTreeMap<u64, u8>,
}
pub struct Plan {
    start: u64,
    before: Tree,
    policy: u64,
    pub batch: Batch,
}
impl<'a> Trial<'a> {
    pub fn new(dir: &'a Path, ids: [StoreId; 2]) -> Self {
        let state = Snapshot {
            ids,
            tree: Tree::default(),
            tail: vec![],
        };
        let mut gate = Gate::default();
        gate.permit(true);
        gate.publish(dir, &state);
        Self {
            dir,
            state,
            gate,
            meter: Meter::default(),
            leaves: 0,
            nodes: 0,
            splits: 0,
            heights: vec![],
            retired: 0,
            peak_roles: 0,
            live: BTreeMap::new(),
        }
    }

    pub fn device(&self, mask: u16) -> Device<'a> {
        Device {
            dir: self.dir,
            mask,
            reads: 0,
            touched: vec![],
        }
    }

    // Append an already protected, independently ordered input only
    // after an exact miss at this cut.
    pub fn append(&mut self, row: Receipt) -> Result<()> {
        let mut media = self.device(FULL);
        let state = &self.state;
        let answer = state
            .resolve(&self.gate, &mut media, state.ids, key(&row))?
            .release(&self.gate, None)?;
        self.meter.fetched += media.reads;
        if answer.is_some() {
            return Err("already decided");
        }
        if state.tail.len() >= HOT
            || state.tree.through.checked_add(state.tail.len() as u64 + 1) != Some(position(&row))
        {
            return Err("tail admission");
        }
        self.state.tail.push(row);
        self.gate.publish(self.dir, &self.state);
        Ok(())
    }

    pub fn stage(&mut self) -> Plan {
        self.gate.check(&self.state).unwrap();
        let mut media = self.device(FULL);
        let before = self.state.tree;
        let batch = before
            .extend(self.state.tail[0], self.meter.next, &mut media)
            .unwrap();
        let start = self.meter.reserve(batch.pages.len(), u64::MAX).unwrap();
        self.meter.fetched += media.reads;
        Plan {
            start,
            before,
            policy: self.gate.policy,
            batch,
        }
    }

    pub fn store(&mut self, plan: &Plan) {
        self.meter.write(self.dir, plan.start, &plan.batch.pages);
    }
    pub fn abandon(&mut self, plan: Plan) {
        for i in 0..plan.batch.pages.len().div_ceil(3) {
            let stripe = plan.start / 3 + i as u64;
            assert!(!self.live.contains_key(&stripe));
            self.meter.remove(self.dir, stripe);
        }
    }
    pub fn select(&mut self, plan: &Plan) -> Result<()> {
        self.gate.check(&self.state)?;
        if self.gate.policy != plan.policy || self.state.tree != plan.before {
            return Err("old owner or cut");
        }
        // The proposal is not the oracle. Read the current selected
        // path and replay the first pending decision independently.
        let mut media = self.device(FULL);
        let added = *self.state.tail.first().ok_or("missing tail")?;
        let want = self.state.tree.extend(added, plan.start, &mut media)?;
        self.meter.fetched += media.reads;
        self.meter.check(self.dir, plan.start, &want.pages)?;
        if plan.batch.selected != want.selected || plan.batch.pages.len() != want.pages.len() {
            return Err("invalid successor");
        }
        if want.selected.height > self.state.tree.height {
            self.heights.push(want.selected.through);
        }
        self.state.tree = want.selected;
        self.state.tail.remove(0);
        self.gate.publish(self.dir, &self.state);
        self.leaves += want.leaves;
        self.nodes += want.pages.len() - want.leaves;
        self.splits += want.leaves - 1;
        for i in 0..want.pages.len() {
            let page = plan.start + i as u64;
            *self.live.entry(page / 3).or_default() |= 1 << (page % 3);
        }
        self.peak_roles = self.peak_roles.max(self.live.len());
        // No outstanding physical borrows in this fixture. Keep the
        // entire encoded stripe while any one sibling is selected.
        self.retired += want.retired.len();
        for old in want.retired {
            let stripe = old / 3;
            let mask = self.live.get_mut(&stripe).unwrap();
            assert_ne!(*mask & (1 << (old % 3)), 0);
            *mask &= !(1 << (old % 3));
            if *mask == 0 {
                self.meter.remove(self.dir, stripe);
                self.live.remove(&stripe);
            }
        }
        Ok(())
    }
    pub fn collect_entries(&self) -> usize {
        self.live.len()
    }
    pub fn live_pages(&self) -> usize {
        self.live.values().map(|v| v.count_ones() as usize).sum()
    }
}
