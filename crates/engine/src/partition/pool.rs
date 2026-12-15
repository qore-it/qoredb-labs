//! A page bounds metadata visited, not just the number of matching ranges.
use super::*;
use crate::{PoolMemberWork, PoolRepairOptions, StoreOptions, tier::Source};
use std::path::Path;

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct PoolRepairReport {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub after: u64,
    pub through: u64,
    pub next: Option<u64>,
    pub member: Option<u8>,
    pub scanned_ranges: u64,
    pub selected_ranges: u64,
    pub selected_bytes: u64,
    pub source_read_bytes: u64,
    pub members: [PoolMemberWork; 8],
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct BalancedRepairReport {
    #[serde(flatten)]
    pub page: PoolRepairReport,
    pub donor_load: [u64; 8],
}

impl Store {
    /// Seed from a verified legacy tier, scrub all copies, or rebuild one selected slot.
    pub fn repair_pool(
        root: impl AsRef<Path>,
        options: StoreOptions,
        pool: &Path,
        request: PoolRepairOptions<'_>,
    ) -> Result<PoolRepairReport> {
        Self::repair_page(root.as_ref(), options, pool, request, None)
    }

    /// Hints rank only the two assigned helpers; no hint proves a copy valid.
    pub fn repair_pool_balanced(
        root: impl AsRef<Path>,
        options: StoreOptions,
        pool: &Path,
        request: PoolRepairOptions<'_>,
        mut donor_load: [u64; 8],
    ) -> Result<BalancedRepairReport> {
        let target = request
            .member
            .ok_or(Error::Invalid("balanced repair requires a target member"))?;
        let page = Self::repair_page(root.as_ref(), options, pool, request, Some(&donor_load))?;
        for (i, charge) in page.members.iter().enumerate() {
            if i != usize::from(target) {
                donor_load[i] = donor_load[i].saturating_add(charge.read_bytes);
            }
        }
        Ok(BalancedRepairReport { page, donor_load })
    }

    fn repair_page(
        root: &Path,
        options: StoreOptions,
        pool: &Path,
        request: PoolRepairOptions<'_>,
        loads: Option<&[u64; 8]>,
    ) -> Result<PoolRepairReport> {
        request.validate()?;
        let tier = Source::Pool(pool).attach(root)?;
        let source = request
            .source_dir
            .map(|path| Source::Directory(path).attach(root))
            .transpose()?;
        let db = crate::builder(options)?
            .open(crate::authority_path(root)?)
            .storage()?;
        let pool = tier.pool().expect("pool binding");
        pool.prepare_repair(&tier, source.as_ref())?;
        let info = schema::inspect_for_repair(&db, &tier)?;
        let external = tier_info(&db)?;
        let read = db.begin_read().storage()?;
        let after = request.after;
        renewal::check_after(&read, after, external.through)?;
        let mut report = PoolRepairReport {
            store_id: info.store_id,
            head: info.head,
            external_through: external.through,
            external_ranges: external.partitions,
            external_bytes: external.file_bytes,
            after,
            through: after,
            next: None,
            member: request.member,
            scanned_ranges: 0,
            selected_ranges: 0,
            selected_bytes: 0,
            source_read_bytes: 0,
            members: Default::default(),
        };
        if after == external.through {
            return Ok(report);
        }
        let routes = marker(&read.open_table(METADATA).storage()?)?
            .ok_or(Error::Corrupt("missing pool routes"))?;
        let packs = read.open_table(PACKS).storage()?;
        let mut prefix = MirrorCursor {
            through: after,
            ..Default::default()
        };
        let rows = packs.range(after + 1..=external.through).storage()?;
        for row in rows.take(request.ranges) {
            let (end, raw) = row.storage()?;
            let key = end.value();
            let entry = proof::Entry::parse(&routes, key, raw.value())?;
            report.scanned_ranges += 1;
            let previous = report.through;
            report.through = key;
            if request
                .member
                .is_some_and(|i| !entry.loc.slots().contains(&(i as usize)))
            {
                continue;
            }
            tier.check_binding()?;
            let n = entry.loc.len() as u64;
            prefix = pool.rebuild(
                entry.loc,
                request.member,
                source.as_ref(),
                loads,
                &mut report.members,
                |bytes| {
                    let dir = routes.directory(key, bytes)?;
                    if previous + 1 != dir.first {
                        return Err(Error::Corrupt("pool range has a gap"));
                    }
                    let next = if request.member.is_none() {
                        prefix.advance(&dir, n)?
                    } else {
                        prefix
                    };
                    entry.verify_full(bytes, &dir)?;
                    external::verify_frames(&read, bytes, &dir, routes.compact)?;
                    Ok(next)
                },
            )?;
            report.selected_ranges += 1;
            report.selected_bytes += n;
            if source.is_some() {
                report.source_read_bytes += n;
            }
        }
        if report.through < external.through && report.scanned_ranges < request.ranges as u64 {
            return Err(Error::Corrupt("missing pool range"));
        }
        report.next = (report.through < external.through).then_some(report.through);
        Ok(report)
    }
}
