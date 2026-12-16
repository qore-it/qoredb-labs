//! Every group owns one shard of every range; page at catalog endpoints.
use super::*;
use crate::{CodeRepairOptions, PoolMemberWork, StoreOptions, tier::Source};
use std::path::Path;

/// Successful eligible file replacements. Clone bytes are not device I/O.
#[derive(Debug, Clone, Copy, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReflinkWork {
    pub cloned_files: u64,
    pub cloned_bytes: u64,
    pub patched_pieces: u64,
    pub patched_bytes: u64,
    pub fallback_files: u64,
    pub fallback_bytes: u64,
}

impl ReflinkWork {
    pub(crate) fn add(&mut self, part: Self) {
        self.cloned_files = self.cloned_files.saturating_add(part.cloned_files);
        self.cloned_bytes = self.cloned_bytes.saturating_add(part.cloned_bytes);
        self.patched_pieces = self.patched_pieces.saturating_add(part.patched_pieces);
        self.patched_bytes = self.patched_bytes.saturating_add(part.patched_bytes);
        self.fallback_files = self.fallback_files.saturating_add(part.fallback_files);
        self.fallback_bytes = self.fallback_bytes.saturating_add(part.fallback_bytes);
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Serialize, Deserialize)]
pub struct CodeRepairReport {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub after: u64,
    pub through: u64,
    pub next: Option<u64>,
    pub group: Option<u8>,
    pub withhold: Option<u8>,
    pub scanned_ranges: u64,
    pub shard_bytes: u64,
    pub source_read_bytes: u64,
    pub pair_checks: u64,
    pub pair_rejections: u64,
    pub members: [PoolMemberWork; 8],
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflink: Option<ReflinkWork>,
}

impl CodeRepairReport {
    pub(super) fn empty(
        external: TierInfo,
        after: u64,
        group: Option<u8>,
        withhold: Option<u8>,
    ) -> Self {
        Self {
            store_id: external.store_id,
            head: external.head,
            external_through: external.through,
            external_ranges: external.partitions,
            external_bytes: external.file_bytes,
            after,
            through: after,
            next: None,
            group,
            withhold,
            scanned_ranges: 0,
            shard_bytes: 0,
            source_read_bytes: 0,
            pair_checks: 0,
            pair_rejections: 0,
            members: Default::default(),
            reflink: None,
        }
    }
}

impl Store {
    /// Rebuild a group, check all four shards, or seed them from exact legacy objects.
    pub fn repair_code(
        root: impl AsRef<Path>,
        options: StoreOptions,
        code: &Path,
        request: CodeRepairOptions<'_>,
    ) -> Result<CodeRepairReport> {
        Self::repair_code_page(root.as_ref(), options, code, request, false)
    }

    /// Repair grouped extents using private clones where the filesystem supports it.
    pub fn repair_code_reflink(
        root: impl AsRef<Path>,
        options: StoreOptions,
        code: &Path,
        request: CodeRepairOptions<'_>,
    ) -> Result<CodeRepairReport> {
        Self::repair_code_page(root.as_ref(), options, code, request, true)
    }

    fn repair_code_page(
        root: &Path,
        options: StoreOptions,
        code: &Path,
        request: CodeRepairOptions<'_>,
        reflink: bool,
    ) -> Result<CodeRepairReport> {
        request.validate()?;
        if reflink && request.source_dir.is_some() {
            return Err(Error::Invalid(
                "reflink repair cannot seed from individual objects",
            ));
        }
        let tier = Source::Code(code).attach(root)?;
        let source = request
            .source_dir
            .map(|p| Source::Directory(p).attach(root))
            .transpose()?;
        let db = crate::builder(options)?
            .open(crate::authority_path(root)?)
            .storage()?;
        let pool = tier.pool().expect("coded binding");
        pool.prepare_slots(&tier, source.as_ref(), request.withhold)?;
        schema::inspect_for_repair(&db, &tier)?;
        let external = tier_info(&db)?;
        let read = db.begin_read().storage()?;
        let after = request.after;
        renewal::check_after(&read, after, external.through)?;
        let mut report = CodeRepairReport::empty(external, after, request.group, request.withhold);
        let routes = marker(&read.open_table(METADATA).storage()?)?;
        if reflink {
            if routes.and_then(|r| r.extent).is_none() {
                return Err(Error::Invalid(
                    "reflink repair requires grouped coded extents",
                ));
            }
            report.reflink = Some(ReflinkWork::default());
        }
        if after == external.through {
            return Ok(report);
        }
        let routes = routes.ok_or(Error::Corrupt("missing code routes"))?;
        let packs = read.open_table(PACKS).storage()?;
        let mut prefix = MirrorCursor {
            through: after,
            ..Default::default()
        };
        if routes.extent.is_some() {
            if source.is_some() {
                return Err(Error::Invalid(
                    "coded extents cannot be seeded from individual objects",
                ));
            }
            if after != 0 {
                let record = packs
                    .get(after)
                    .storage()?
                    .ok_or(Error::Invalid("unknown extent boundary"))?;
                let span = proof::Entry::parse(&routes, after, record.value())?
                    .loc
                    .extent
                    .expect("extent");
                if span.index + 1 != span.count {
                    return Err(Error::Invalid("after splits a coded extent"));
                }
            }
            while report.through < external.through && report.scanned_ranges < request.ranges as u64
            {
                let remaining = request.ranges - report.scanned_ranges as usize;
                let Some(unit) = extent::Unit::read(&packs, &routes, report.through, remaining)?
                else {
                    if report.scanned_ranges == 0 {
                        return Err(Error::Invalid(
                            "--ranges must cover a complete coded extent",
                        ));
                    }
                    break;
                };
                tier.check_binding()?;
                prefix = unit.repair(&read, &routes, pool, &mut report, prefix, false)?;
                report.scanned_ranges += unit.locs.len() as u64;
                report.through = prefix.through;
            }
            report.next = (report.through < external.through).then_some(report.through);
            return Ok(report);
        }
        for row in packs
            .range(after + 1..=external.through)
            .storage()?
            .take(request.ranges)
        {
            let (end, raw) = row.storage()?;
            let key = end.value();
            let entry = proof::Entry::parse(&routes, key, raw.value())?;
            tier.check_binding()?;
            prefix = pool.repair_shards(entry.loc, source.as_ref(), &mut report, |bytes| {
                let dir = routes.directory(key, bytes)?;
                let next = prefix.advance(&dir, bytes.len() as u64)?;
                entry.verify_full(bytes, &dir)?;
                external::verify_frames(&read, bytes, &dir, &routes)?;
                Ok(next)
            })?;
            report.scanned_ranges += 1;
            report.through = key;
        }
        if report.through < external.through && report.scanned_ranges < request.ranges as u64 {
            return Err(Error::Corrupt("missing coded range"));
        }
        report.next = (report.through < external.through).then_some(report.through);
        Ok(report)
    }
}
