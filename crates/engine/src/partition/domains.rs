//! Bounded cold trial over an existing grouped prefix, with no production route changes.
use super::*;
use crate::tier::domains::{Index, Media, Unit};
use crate::{
    CommitRequest, DomainBuild, DomainIo, DomainLayout, DomainRepair, Receipt, StoreOptions,
    TierReadMode,
};
use redb::Database;
use std::{path::Path, sync::atomic::AtomicBool, time::Instant};
pub(super) mod bounded;
mod cells;

pub mod api {
    pub use super::bounded::{DomainEnrollment, DomainFlow, DomainResume};
    pub use super::cells::{CellMaintenance, CellPass, CellPolicy, CellRun};
    pub use super::{DomainRepairer, DomainStore};
    pub use crate::tier::domains::cells::{CellBuild, CellIo, CellSurvey, CellSweep};
    pub use crate::tier::domains::directory::book::{PackIo, PackMode, PackStamp};
}

/// An experimental binding. Only the ordinary hot tail can grow.
pub struct DomainStore {
    store: Store,
    media: Arc<Media>,
}

pub struct DomainRepairer {
    db: Arc<Database>,
    tier: Tier,
    health: Arc<AtomicBool>,
}

fn routes(read: &ReadTransaction) -> Result<Routes> {
    let r = marker(&read.open_table(METADATA).storage()?)?
        .ok_or(Error::Invalid("missing sealed domain history"))?;
    if r.extent.is_none() || r.external != Some(r.sealed) || r.indexed != r.external {
        return Err(Error::Invalid(
            "domain trial needs a fully external grouped prefix",
        ));
    }
    if r.sealed.partitions > 4096 {
        return Err(Error::Invalid("domain trial limit is 4096 ranges"));
    }
    Ok(r)
}

fn replay(read: &ReadTransaction, groups: usize) -> Result<Index> {
    let r = routes(read)?;
    let census = r.extent.expect("grouped");
    let mut index = Index::new(r.sealed.id, groups)?;
    let mut walk = extent::Walk::start(census);
    let mut placement = r
        .placement
        .map(|p| placement::Replay::new(p.replay_start(), 0));
    let packs = read.open_table(PACKS).storage()?;
    while index.layout.through < r.sealed.through {
        let rows = extent::Unit::read(&packs, &r, index.layout.through, census.width)?
            .ok_or(Error::Corrupt("domain extent exceeds width"))?;
        for ((key, _), &loc) in rows.records.iter().zip(&rows.locs) {
            walk.visit(*key, loc)?;
            if let Some(p) = &mut placement {
                p.visit(loc)?;
            }
        }
        index.push(&rows.records, &rows.locs)?;
    }
    walk.finish(census)?;
    if let Some(p) = placement {
        let (found, _, _) = p.finish(r.sealed.through, &packs, &r)?;
        if Some(found) != r.placement {
            return Err(Error::Corrupt("domain placement replay mismatch"));
        }
    }
    if index.layout.through != r.sealed.through
        || index.layout.ranges != r.sealed.partitions
        || index.layout.source_bytes != r.sealed.bytes + r.sealed.directory_bytes()?
    {
        return Err(Error::Corrupt("domain inventory mismatch"));
    }
    Ok(index)
}

fn records(read: &ReadTransaction, r: &Routes, unit: &Unit) -> Result<extent::Unit> {
    let packs = read.open_table(PACKS).storage()?;
    let rows = extent::Unit::read(&packs, r, unit.after, MAX_ROWS)?
        .ok_or(Error::Corrupt("domain unit overflow"))?;
    if !rows.locs.iter().copied().eq(unit.locations())
        || rows.records.last().map(|v| v.0) != Some(unit.through)
    {
        return Err(Error::Corrupt("domain catalog changed"));
    }
    Ok(rows)
}

fn cursor(unit: &Unit) -> MirrorCursor {
    MirrorCursor {
        through: unit.after,
        ranges: unit.prior_ranges,
        bytes: unit.prior_bytes,
    }
}

impl DomainStore {
    /// Export from a private catalog copy and its existing coded media.
    pub fn build(root: &Path, source: &Path, dest: &Path, groups: usize) -> Result<DomainBuild> {
        let store = Store::open_code(root, StoreOptions::default(), source)?;
        let tier = store.tier.as_ref().expect("coded store");
        let read = store.db.begin_read().storage()?;
        let r = routes(&read)?;
        let index = replay(&read, groups)?;
        index.install(root, source, dest, |unit| {
            let rows = records(&read, &r, unit)?;
            let mut at = cursor(unit);
            let mut bodies = Vec::with_capacity(rows.locs.len());
            for (i, &loc) in rows.locs.iter().enumerate() {
                let bytes = tier.read(loc)?;
                rows.validate(i, &bytes, &read, &r, &mut at)?;
                bodies.push(bytes);
            }
            Ok(bodies)
        })
    }

    pub fn open(root: &Path, dir: &Path, groups: usize) -> Result<Self> {
        let db = crate::builder(StoreOptions::default())?
            .open(crate::authority_path(root)?)
            .storage()?;
        let index = replay(&db.begin_read().storage()?, groups)?;
        let tier = Tier::bind_domains(root, dir, index, None, None)?;
        let info = schema::inspect_bound(&db, Some(&tier))?;
        let media = tier.domains().expect("domain binding").clone();
        let mut store = Store::from_db(db, info.recovery_mode, None);
        store.tier = Some(tier);
        let store = store
            .with_tier_reads(TierReadMode::Frame)?
            .with_shared_proofs()?;
        Ok(Self { store, media })
    }

    pub fn reader(&self) -> &Store {
        &self.store
    }
    pub fn layout(&self) -> &DomainLayout {
        &self.media.index.layout
    }
    pub fn io(&self) -> DomainIo {
        self.media.io()
    }
    pub fn missing(&self) -> u8 {
        self.media.missing()
    }
    pub fn map_bytes(&self) -> u64 {
        self.media.index.map_bytes()
            + if self.media.directory.is_some() {
                size_of::<crate::tier::domains::directory::Directory>() as u64
            } else {
                0
            }
            + self
                .media
                .directory
                .as_ref()
                .and_then(|d| d.book.as_ref())
                .map_or(0, |b| size_of_val(b.as_ref()) as u64)
    }
    pub fn commit(&mut self, request: &CommitRequest) -> Result<Receipt> {
        let receipt = self.store.commit(request)?;
        if let Some(cells) = &self.media.cells {
            cells.foreground();
        }
        Ok(receipt)
    }

    pub fn repairer(&self) -> DomainRepairer {
        DomainRepairer {
            db: self.store.db.clone(),
            tier: self.store.tier.clone().expect("domain binding"),
            health: self.store.poisoned.clone(),
        }
    }
}

impl DomainRepairer {
    /// Replace a target from all k donors, withholding exactly one other group.
    pub fn repair(
        &self,
        target: usize,
        held: usize,
        after: u64,
        extents: usize,
    ) -> Result<DomainRepair> {
        self.page(target, Some(held), after, extents)
    }

    /// Re-authenticate an intact returning group, with no writes or coverage carry-over.
    pub fn check_group(&self, target: usize, after: u64, extents: usize) -> Result<DomainRepair> {
        self.page(target, None, after, extents)
    }

    fn page(
        &self,
        target: usize,
        held: Option<usize>,
        after: u64,
        extents: usize,
    ) -> Result<DomainRepair> {
        let media = self.tier.domains().expect("domain binding");
        let layout = &media.index.layout;
        if !(1..=4096).contains(&extents)
            || target >= layout.groups
            || held.is_some_and(|h| h >= layout.groups || h == target)
            || (media.cells.is_some() && held.is_some())
            || media.missing() & !held.map_or(0, |h| 1 << h) != 0
        {
            return Err(Error::Invalid("invalid group, availability or domain page"));
        }
        if media.directory.is_some() {
            return self.indexed_page(target, held, after, extents);
        }
        let start = media
            .index
            .units
            .binary_search_by_key(&after, |u| u.after)
            .map_err(|_| Error::Invalid("expected a domain extent boundary"))?;
        let begin = Instant::now();
        let _guard = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        crate::observe_health(&self.health, || {
            self.tier.check_binding()?;
            media.check()?;
            let read = self.db.begin_read().storage()?;
            let r = routes(&read)?;
            if r.sealed.id != layout.store_id || r.sealed.through != layout.through {
                return Err(Error::Corrupt("domain repair prefix changed"));
            }
            let mut bill = DomainRepair {
                target,
                withheld: held,
                after,
                through: after,
                ..Default::default()
            };
            for unit in media.index.units.iter().skip(start).take(extents) {
                let rows = records(&read, &r, unit)?;
                bill.record_bytes += rows.records.iter().map(|r| r.1.len() as u64).sum::<u64>();
                let mut at = cursor(unit);
                media.renew(unit, &mut bill, |i, body| {
                    rows.validate(i, body, &read, &r, &mut at)
                })?;
            }
            media.check()?;
            self.tier.check_binding()?;
            bill.next = (bill.through < layout.through).then_some(bill.through);
            bill.elapsed_us = begin.elapsed().as_micros() as u64;
            Ok(bill)
        })
    }
}
