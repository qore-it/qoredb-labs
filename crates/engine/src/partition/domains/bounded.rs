use super::*;
use crate::tier::domains::directory::book;
use crate::tier::domains::directory::{self, Directory, TABLE};
use crate::{DomainDirectoryIo, DomainPrefix};
use crate::{DomainFlowMode, DomainWire};
use std::os::unix::net::UnixStream;
pub(super) const PACK_LIMIT: usize = book::LIMIT;

#[derive(Debug, Serialize)]
pub struct DomainEnrollment {
    pub generation: String,
    pub nonce: [u8; 16],
    pub layout: DomainLayout,
    pub root_bytes: u64,
    pub route_bytes: u64,
    pub witness_bytes: u64,
    pub table_keys_bytes: u64,
    pub checked_bytes: u64,
    pub proof_bytes: u64,
    pub elapsed_us: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub packed: Option<crate::PackStamp>,
}

#[derive(Debug, Serialize)]
pub struct DomainResume {
    pub target: usize,
    pub withheld: usize,
    pub after: u64,
    pub suffix: Option<DomainRepair>,
    pub prefix: DomainPrefix,
    pub verified_through: u64,
    pub verified_ranges: u64,
    pub elapsed_us: u64,
}

#[derive(Debug, Serialize)]
pub struct DomainFlow {
    pub resume: DomainResume,
    pub wire: DomainWire,
}

fn current(read: &ReadTransaction) -> Result<Option<String>> {
    let table = match read.open_table(TABLE) {
        Err(redb::TableError::TableDoesNotExist(_)) => return Ok(None),
        result => result.storage()?,
    };
    let root = table
        .get(0)
        .storage()?
        .ok_or(Error::Corrupt("missing directory root"))?;
    directory::header(root.value()).map(Some)
}

impl DomainStore {
    /// Enroll the current immutable prefix once, after independently checking all roles.
    pub fn enroll(&mut self) -> Result<DomainEnrollment> {
        self.enroll_binding(false)
    }

    pub fn enroll_packed(&mut self) -> Result<DomainEnrollment> {
        if self.layout().groups != 4 {
            return Err(Error::Invalid("container enrollment requires four groups"));
        }
        self.enroll_binding(true)
    }

    fn enroll_binding(&mut self, packing: bool) -> Result<DomainEnrollment> {
        let begin = Instant::now();
        let media = &self.media;
        if media.directory.is_some() || media.missing() != 0 {
            return Err(Error::Invalid(
                "enrollment requires the full unindexed binding",
            ));
        }
        let _guard = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        self.store.observe(|| {
            let read = self.store.db.begin_read().storage()?;
            if current(&read)?.is_some() {
                return Err(Error::Invalid("domain index already enrolled"));
            }
            let r = routes(&read)?;
            let marker_bytes = r.encode();
            let layout = &media.index.layout;
            let mut data = directory::Rows::new(layout, &marker_bytes)?;
            let nonce = data.nonce();
            let tier = self.store.tier.as_ref().expect("bound");
            tier.check_binding()?;
            let mut proof_bytes = 0;
            for unit in &media.index.units {
                let rows = records(&read, &r, unit)?;
                let mut at = cursor(unit);
                let hashes =
                    media.certify(unit, |i, body| rows.validate(i, body, &read, &r, &mut at))?;
                data.add(unit, &hashes)?;
                proof_bytes += rows.records.iter().map(|r| r.1.len() as u64).sum::<u64>();
            }
            if proof_bytes != layout.record_bytes {
                return Err(Error::Corrupt("incomplete enrollment proofs"));
            }
            drop(read);
            let write = self.store.begin_write()?;
            if marker(&write.open_table(METADATA).storage()?)?.map(|r| r.encode())
                != Some(marker_bytes)
            {
                return Err(Error::Corrupt("prefix changed during enrollment"));
            }
            let (generation, cost) = data.write(&write)?;
            let packed = packing
                .then(|| book::install(&write, &media.index.units, generation))
                .transpose()?;
            media.check()?;
            tier.check_binding()?;
            crate::require_health(&self.store.poisoned)?;
            #[cfg(test)]
            crash(1);
            write
                .commit()
                .map_err(|err| Error::OutcomeUnknown(err.to_string()))?;
            #[cfg(test)]
            crash(2);
            Ok(DomainEnrollment {
                generation: directory::hex(&generation),
                packed,
                nonce,
                layout: layout.clone(),
                root_bytes: cost.root_bytes,
                route_bytes: cost.route_bytes,
                witness_bytes: cost.witness_bytes,
                table_keys_bytes: (1 + 2 * layout.extents) * 8,
                checked_bytes: layout.coded_bytes,
                proof_bytes,
                elapsed_us: begin.elapsed().as_micros() as u64,
            })
        })
    }

    /// Read the published generation after an interrupted enrollment, not an access grant.
    pub fn generation(root: &Path) -> Result<Option<String>> {
        let db = crate::builder(StoreOptions::default())?
            .open(crate::authority_path(root)?)
            .storage()?;
        current(&db.begin_read().storage()?)
    }

    pub fn pack_generation(root: &Path) -> Result<Option<String>> {
        let db = crate::builder(StoreOptions::default())?
            .open(crate::authority_path(root)?)
            .storage()?;
        let read = db.begin_read().storage()?;
        let Some(generation) = current(&read)? else {
            return Ok(None);
        };
        book::token(&read, &generation)
    }

    /// Exclusive catalog operation. Never discard another generation.
    pub fn revoke(root: &Path, generation: &str) -> Result<()> {
        let db = crate::builder(StoreOptions::default())?
            .open(crate::authority_path(root)?)
            .storage()?;
        let read = db.begin_read().storage()?;
        let info = schema::read_info(&read)?;
        if current(&read)?.as_deref() != Some(generation) {
            return Err(Error::Invalid("stale domain generation"));
        }
        drop(read);
        let write = crate::begin_write(&db, info.recovery_mode)?;
        write.delete_table(book::ADDRESSES).storage()?;
        if !write.delete_table(TABLE).storage()? {
            return Err(Error::Corrupt("missing enrolled directory"));
        }
        #[cfg(test)]
        crash(3);
        write
            .commit()
            .map_err(|err| Error::OutcomeUnknown(err.to_string()))?;
        #[cfg(test)]
        crash(4);
        Ok(())
    }

    /// No map replay: bind a trusted root, then fetch authenticated rows on demand.
    pub fn open_indexed(root: &Path, dir: &Path, groups: usize, generation: &str) -> Result<Self> {
        Self::bind_index(root, dir, groups, generation, None, None)
    }

    pub(super) fn bind_index(
        root: &Path,
        dir: &Path,
        groups: usize,
        generation: &str,
        lanes: Option<usize>,
        packed: Option<(&str, crate::PackMode)>,
    ) -> Result<Self> {
        let db = crate::builder(StoreOptions::default())?
            .open(crate::authority_path(root)?)
            .storage()?;
        let read = db.begin_read().storage()?;
        let info = schema::read_info(&read)?;
        let r = routes(&read)?;
        drop(read);
        let mut index = Index::new(info.store_id, groups)?;
        let p = r.sealed;
        if p.id != info.store_id || p.through > info.head {
            return Err(Error::Corrupt("bad indexed prefix"));
        }
        index.layout.through = p.through;
        index.layout.source_bytes = p
            .bytes
            .checked_add(p.directory_bytes()?)
            .ok_or(Error::Corrupt("index size overflow"))?;
        index.layout.ranges = p.partitions;
        index.layout.extents = r.extent.expect("grouped").extents;
        let mut store = Store::from_db(db, info.recovery_mode, None);
        let mut directory =
            Directory::open(store.db.clone(), &mut index.layout, &r.encode(), generation)?;
        if let Some((key, mode)) = packed {
            directory.book = Some(Box::new(book::Book::open(&directory, key, mode)?));
        }
        let tier = Tier::bind_domains(root, dir, index, Some(directory), lanes)?;
        schema::inspect_bound(&*store.db, Some(&tier))?;
        let media = tier.domains().expect("indexed binding").clone();
        store.tier = Some(tier);
        let store = store
            .with_tier_reads(TierReadMode::Frame)?
            .with_shared_proofs()?;
        Ok(Self { store, media })
    }

    pub fn directory_io(&self) -> Option<DomainDirectoryIo> {
        self.media.directory.as_ref().map(Directory::io)
    }

    pub fn check_resume_boundary(&self, after: u64) -> Result<()> {
        let directory = self
            .media
            .directory
            .as_ref()
            .ok_or(Error::Invalid("bounded directory required"))?;
        if after == 0 || after > self.layout().through {
            return Err(Error::Invalid("invalid indexed continuation"));
        }
        if after < self.layout().through {
            self.store.observe(|| directory.route(after))?;
        }
        Ok(())
    }
}

impl DomainRepairer {
    pub(super) fn indexed_page(
        &self,
        target: usize,
        held: Option<usize>,
        after: u64,
        limit: usize,
    ) -> Result<DomainRepair> {
        let media = self.tier.domains().expect("domain binding");
        let _guard = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        crate::observe_health(&self.health, || {
            self.renew_units(target, held, after, limit)
        })
    }

    fn renew_units(
        &self,
        target: usize,
        held: Option<usize>,
        after: u64,
        limit: usize,
    ) -> Result<DomainRepair> {
        let begin = Instant::now();
        let media = self.tier.domains().expect("domain binding");
        let directory = media
            .directory
            .as_ref()
            .ok_or(Error::Invalid("bounded directory required"))?;
        let layout = &media.index.layout;
        if after >= layout.through {
            return Err(Error::Invalid("expected a domain extent boundary"));
        }
        self.tier.check_binding()?;
        media.check()?;
        let read = self.db.begin_read().storage()?;
        let r = routes(&read)?;
        let packs = read.open_table(PACKS).storage()?;
        let mut bill = DomainRepair {
            target,
            withheld: held,
            after,
            through: after,
            ..Default::default()
        };
        while bill.through < layout.through && bill.extents < limit as u64 {
            let start = bill.through;
            if let Some(book) = directory.book.as_deref() {
                if bill.extents != 0
                    && limit as u64 - bill.extents
                        < (PACK_LIMIT as u64).min(layout.extents - bill.extents)
                {
                    break;
                }
                let (bundle, rows) = super::cells::batch(&self.db, directory, Some(book), start)?;
                if bundle.count + bill.extents as usize > limit {
                    if bill.extents == 0 {
                        return Err(Error::Invalid("extent budget splits first container"));
                    }
                    break;
                }
                let mut at = cursor(&bundle.unit);
                bill.record_bytes += rows.records.iter().map(|r| r.1.len() as u64).sum::<u64>();
                media.renew(&bundle.unit, &mut bill, |i, body| {
                    rows.validate(i, body, &read, &r, &mut at)
                })?;
                bill.extents += bundle.count as u64 - 1;
                continue;
            }
            let route = directory.route(start)?;
            let rows = extent::Unit::read(&packs, &r, start, MAX_ROWS)?
                .ok_or(Error::Corrupt("oversized indexed repair unit"))?;
            let unit = route.bind(&rows.locs)?;
            if rows.records.last().map(|v| v.0) != Some(unit.through)
                || unit.through > layout.through
            {
                return Err(Error::Corrupt(
                    "domain checkpoint does not end on this extent",
                ));
            }
            let mut at = cursor(&unit);
            bill.record_bytes += rows.records.iter().map(|r| r.1.len() as u64).sum::<u64>();
            media.renew(&unit, &mut bill, |i, body| {
                rows.validate(i, body, &read, &r, &mut at)
            })?;
        }
        media.check()?;
        self.tier.check_binding()?;
        bill.next = (bill.through < layout.through).then_some(bill.through);
        bill.elapsed_us = begin.elapsed().as_micros() as u64;
        Ok(bill)
    }

    /// Prioritize the suffix. Only a fresh target check can close the prefix.
    pub fn resume(&self, target: usize, held: usize, after: u64) -> Result<DomainResume> {
        self.continue_with(target, held, after, |media| {
            Ok((media.check_prefix(target, after, None)?, ()))
        })
        .map(|v| v.0)
    }

    /// The private peer must be a trusted, freshly started reader of this target.
    pub fn resume_flow(
        &self,
        target: usize,
        held: usize,
        after: u64,
        mode: DomainFlowMode,
        peer: UnixStream,
    ) -> Result<DomainFlow> {
        let media = self.tier.domains().expect("domain binding");
        if media.index.layout.groups != 4 {
            return Err(Error::Invalid(
                "target reader requires the four-group layout",
            ));
        }
        let (resume, wire) = self.continue_with(target, held, after, |media| {
            let mut session =
                directory::flow::Session::start(media, target, held, after, mode, peer)?;
            let prefix = media.check_prefix(target, after, Some(&mut session))?;
            let wire = session.finish(&prefix)?;
            Ok((prefix, wire))
        })?;
        Ok(DomainFlow { resume, wire })
    }

    fn continue_with<T>(
        &self,
        target: usize,
        held: usize,
        after: u64,
        check: impl FnOnce(&Media) -> Result<(DomainPrefix, T)>,
    ) -> Result<(DomainResume, T)> {
        let media = self.tier.domains().expect("domain binding");
        let layout = &media.index.layout;
        if media.directory.is_none()
            || media.cells.is_some()
            || after == 0
            || after > layout.through
            || target >= layout.groups
            || held >= layout.groups
            || target == held
            || media.missing() & !(1 << held) != 0
        {
            return Err(Error::Invalid("invalid indexed continuation"));
        }
        let begin = Instant::now();
        let _guard = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        crate::observe_health(&self.health, || {
            media.check()?;
            self.tier.check_binding()?;
            let suffix = (after < layout.through)
                .then(|| self.renew_units(target, Some(held), after, 4096))
                .transpose()?;
            let (prefix, receipt) = check(media)?;
            let ranges = prefix.ranges + suffix.as_ref().map_or(0, |s| s.ranges);
            let units = prefix.extents + suffix.as_ref().map_or(0, |s| s.extents);
            if ranges != layout.ranges
                || units != layout.extents
                || suffix.as_ref().is_some_and(|s| s.next.is_some())
            {
                return Err(Error::Corrupt("incomplete domain continuation"));
            }
            media.check()?;
            self.tier.check_binding()?;
            Ok((
                DomainResume {
                    target,
                    withheld: held,
                    after,
                    suffix,
                    prefix,
                    verified_ranges: ranges,
                    verified_through: layout.through,
                    elapsed_us: begin.elapsed().as_micros() as u64,
                },
                receipt,
            ))
        })
    }
}

#[cfg(test)]
thread_local! {static ABORT:std::cell::Cell<u8>=const{std::cell::Cell::new(0)};}
#[cfg(test)]
pub(in crate::partition) fn arm(step: u8) {
    ABORT.set(step);
}
#[cfg(test)]
fn crash(step: u8) {
    if ABORT.get() == step {
        std::process::abort();
    }
}
