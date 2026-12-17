//! Original slot inventory and its packing into per-slot container files.
use super::*;

pub(super) struct Layout {
    pub(super) roles: Vec<[usize; GROUPS]>,
    pub(super) row: Vec<u64>,
    pub(super) prior: Vec<[u64; SLOTS]>,
    pub(super) piece: Vec<[u64; SLOTS]>,
    pub(super) counts: Vec<usize>,
    pub(super) first: Vec<usize>,
    pub(super) unit: Vec<usize>,
}

impl Layout {
    pub(super) fn new(roles: &[Vec<usize>], lengths: &[u64], counts: &[usize]) -> Result<Self> {
        ensure(
            !counts.is_empty() && !lengths.is_empty() && roles.len() == lengths.len(),
            "invalid lane inventory",
        )?;
        let mut total = 0usize;
        for &count in counts {
            ensure(count > 0, "empty extent")?;
            total = total
                .checked_add(count)
                .ok_or_else(|| invalid("range count overflow"))?;
        }
        ensure(total == lengths.len(), "extent counts do not cover ranges")?;
        let mut row = Vec::with_capacity(lengths.len());
        for &length in lengths {
            ensure(length > 0, "empty target range")?;
            row.push(length.div_ceil(2));
        }
        let mut roles_out = Vec::with_capacity(roles.len());
        for (index, listed) in roles.iter().enumerate() {
            ensure(listed.len() == GROUPS, "a range needs one slot per group")?;
            let mut seen = [false; GROUPS];
            let mut fixed = [0usize; GROUPS];
            for (role, &slot) in listed.iter().enumerate() {
                ensure(slot < SLOTS, "slot outside the coded groups")?;
                let group = slot / 2;
                ensure(
                    group < GROUPS && !seen[group],
                    "a range assigns two slots to one group",
                )?;
                seen[group] = true;
                fixed[role] = slot;
            }
            ensure(seen.iter().all(|seen| *seen), "missing coded group")?;
            roles_out.push(fixed);
            ensure(row[index] > 0, "empty stored row")?;
        }
        let mut prior = vec![[0u64; SLOTS]; lengths.len()];
        let mut piece = Vec::with_capacity(counts.len());
        let mut first = Vec::with_capacity(counts.len());
        let mut unit = Vec::with_capacity(lengths.len());
        let mut at = 0usize;
        for (extent, &count) in counts.iter().enumerate() {
            first.push(at);
            let mut used = [0u64; SLOTS];
            for range in at..at + count {
                prior[range] = used;
                unit.push(extent);
                for &slot in &roles_out[range] {
                    used[slot] = add(used[slot], row[range], "slot extent")?;
                }
            }
            piece.push(used);
            at += count;
        }
        ensure(at == lengths.len(), "unclaimed ranges")?;
        Ok(Self {
            roles: roles_out,
            row,
            prior,
            piece,
            counts: counts.to_vec(),
            first,
            unit,
        })
    }

    pub(super) fn from_arm(arm: &Arm<'_>) -> Result<Self> {
        ensure(arm.groups == GROUPS, "packed containers are four groups")?;
        let lengths: Vec<u64> = arm
            .plan
            .objects
            .iter()
            .map(|object| object.length)
            .collect();
        let layout = Self::new(&arm.plan.roles, &lengths, &arm.plan.counts)?;
        ensure(
            arm.plan.file_units.keys().eq(arm.plan.files.keys()),
            "coded file inventory is incomplete",
        )?;
        let mut seen = vec![[false; SLOTS]; layout.counts.len()];
        for (path, bytes) in &arm.plan.files {
            let slot = path
                .parent()
                .and_then(Path::to_str)
                .and_then(|parent| parent.strip_prefix("slot-"))
                .and_then(|slot| slot.parse::<usize>().ok())
                .filter(|slot| *slot < SLOTS)
                .ok_or_else(|| invalid("invalid coded slot path"))?;
            let extent = *arm
                .plan
                .file_units
                .get(path)
                .ok_or_else(|| invalid("unmapped coded file"))?;
            ensure(
                extent < layout.counts.len()
                    && !seen[extent][slot]
                    && layout.piece[extent][slot] == bytes.len() as u64,
                "coded files differ from the lane inventory",
            )?;
            seen[extent][slot] = true;
        }
        for (extent, piece) in layout.piece.iter().enumerate() {
            for (slot, &length) in piece.iter().enumerate() {
                ensure(
                    seen[extent][slot] == (length > 0),
                    "coded file occupancy differs from the lane inventory",
                )?;
            }
        }
        Ok(layout)
    }

    /// Original ranges held by one extent, in order.
    pub(super) fn ranges(&self, extent: usize) -> std::ops::Range<usize> {
        let start = self.first[extent];
        let end = if extent + 1 < self.first.len() {
            self.first[extent + 1]
        } else {
            self.roles.len()
        };
        start..end
    }

    pub(super) fn target(&self, range: usize, group: usize) -> Result<usize> {
        let slots = &self.roles[range];
        let mut found = None;
        for &slot in slots {
            if slot / 2 == group {
                ensure(found.is_none(), "two target slots in one range")?;
                found = Some(slot);
            }
        }
        found.ok_or_else(|| invalid("missing target slot"))
    }
}

/// One concatenated file per slot for each pack of original extents.
pub(super) struct Packed {
    pub(super) packs: Vec<std::ops::Range<usize>>,
    pub(super) lengths: Vec<[u64; SLOTS]>,
    pub(super) start: Vec<[u64; SLOTS]>,
}

impl Packed {
    pub(super) fn new(
        layout: &Layout,
        packs: &[std::ops::Range<usize>],
        lengths: &[[usize; 8]],
    ) -> Result<Self> {
        ensure(
            !packs.is_empty() && packs.len() == lengths.len(),
            "packed container inventory is incomplete",
        )?;
        let mut start = vec![[0u64; SLOTS]; layout.piece.len()];
        let mut at = 0usize;
        let mut out = Vec::with_capacity(packs.len());
        for (index, span) in packs.iter().enumerate() {
            ensure(
                span.start == at && span.end > span.start && span.end <= layout.piece.len(),
                "packs do not cover consecutive extents",
            )?;
            let mut used = [0u64; SLOTS];
            for extent in span.start..span.end {
                start[extent] = used;
                for (slot, bytes) in used.iter_mut().enumerate() {
                    *bytes = add(*bytes, layout.piece[extent][slot], "packed slot")?;
                }
            }
            let mut total = [0u64; SLOTS];
            for (slot, value) in total.iter_mut().enumerate() {
                *value = count(lengths[index][slot], "packed slot length")?;
                ensure(
                    *value == used[slot],
                    "packed slot length differs from the original files",
                )?;
            }
            out.push(total);
            at = span.end;
        }
        ensure(at == layout.piece.len(), "unclaimed extents")?;
        Ok(Self {
            packs: packs.to_vec(),
            lengths: out,
            start,
        })
    }

    pub(super) fn from(layout: &Layout, shape: &shape::Shape) -> Result<Self> {
        Self::new(layout, &shape.packs, &shape.lengths)
    }
}
