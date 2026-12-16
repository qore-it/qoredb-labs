use super::*;
use crate::CodeRepairReport;

#[derive(Debug, Clone, Copy)]
pub struct CodeRepairOptions<'a> {
    pub after: u64,
    pub ranges: usize,
    pub group: Option<u8>,
    pub withhold: Option<u8>,
    pub source_dir: Option<&'a Path>,
}

impl Default for CodeRepairOptions<'_> {
    fn default() -> Self {
        Self {
            after: 0,
            ranges: 32,
            group: None,
            withhold: None,
            source_dir: None,
        }
    }
}

impl CodeRepairOptions<'_> {
    pub fn validate(&self) -> Result<()> {
        if !(1..=256).contains(&self.ranges)
            || self.group.is_some_and(|g| g >= 4)
            || self
                .withhold
                .is_some_and(|w| w >= 4 || self.group.is_none_or(|g| g == w))
            || (self.group.is_some() && self.source_dir.is_some())
        {
            return Err(Error::Invalid(
                "invalid coded repair width, group, withheld group or source",
            ));
        }
        Ok(())
    }
}

impl Pool {
    pub(crate) fn repair_shards<T>(
        &self,
        loc: Locator,
        source: Option<&Tier>,
        bill: &mut CodeRepairReport,
        validate: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.renew(loc, source, bill, false, validate)
    }

    pub(crate) fn scrub_shards<T>(
        &self,
        loc: Locator,
        bill: &mut CodeRepairReport,
        validate: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        self.renew(loc, None, bill, true, validate)
    }

    fn renew<T>(
        &self,
        loc: Locator,
        source: Option<&Tier>,
        bill: &mut CodeRepairReport,
        heal_helpers: bool,
        validate: impl FnOnce(&[u8]) -> Result<T>,
    ) -> Result<T> {
        let mut scan = Scan::new(loc, 0..loc.len, &loc.digest);
        let slots = loc.code_slots();
        let target = |role: usize| bill.group.is_none_or(|g| usize::from(g) == slots[role] / 2);
        let mut order = [0, 1, 2, 3];
        order.sort_by_key(|&role| !target(role));
        for role in order {
            if bill
                .withhold
                .is_some_and(|w| usize::from(w) == slots[role] / 2)
            {
                continue;
            }
            scan.read(self, role, true, source.is_none())?;
            if bill.group.is_some() && scan.found.is_some() {
                break;
            }
        }
        let (data, seed) = if let Some(src) = source {
            let seed = src.probe(loc.content(), &mut bill.source_read_bytes)?;
            let data = seed
                .verified
                .ok_or(Error::Corrupt("invalid or absent coded seed object"))?;
            (data, Some((src, seed.identity)))
        } else {
            let found = scan.found.ok_or(Error::Corrupt("no verified coded pair"))?;
            (found.bytes, None)
        };
        let result = validate(&data)?;
        if let Some((src, id)) = seed {
            src.unchanged(&loc.name(), id)?;
        }
        bill.shard_bytes += loc.len.div_ceil(2) as u64;
        bill.pair_checks += scan.checks;
        bill.pair_rejections += scan.rejected;
        let mut replacements = Vec::new();
        let mut untouched = Vec::new();
        for piece in &scan.pieces {
            let member = self.member(piece.slot)?;
            member.unchanged(&scan.name, piece.id)?;
            let expected = math::encode(piece.role, &data);
            let c = &mut bill.members[piece.slot];
            c.checked += 1;
            c.read_bytes += piece.bytes.as_ref().map_or(0, |s| s.len() as u64);
            if piece.bytes.as_ref() != Some(&expected) {
                if piece.id.is_none() {
                    c.missing += 1;
                } else {
                    c.damaged += 1;
                }
                if target(piece.role) || heal_helpers {
                    replacements.push((piece, expected));
                    continue;
                }
            }
            untouched.push((member, piece.id));
        }
        for (piece, shard) in replacements {
            let member = self.member(piece.slot)?;
            let wrote =
                member.restore_named(scan.name.clone(), Locator::new(&shard), piece.id, &shard)?;
            let c = &mut bill.members[piece.slot];
            c.created += u64::from(piece.id.is_none());
            c.repaired += u64::from(piece.id.is_some());
            c.readback_bytes += shard.len() as u64;
            if wrote {
                c.written_bytes += shard.len() as u64;
            }
        }
        if let Some((src, id)) = seed {
            src.unchanged(&loc.name(), id)?;
        }
        for (member, id) in untouched {
            member.unchanged(&scan.name, id)?;
        }
        Ok(result)
    }
}
