use super::*;

#[derive(Debug, Default, Serialize)]
pub struct DomainRepair {
    pub target: usize,
    pub withheld: Option<usize>,
    pub after: u64,
    pub through: u64,
    pub next: Option<u64>,
    pub extents: u64,
    pub ranges: u64,
    pub record_bytes: u64,
    pub donor_bytes: u64,
    pub target_read_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
    pub created: u64,
    pub repaired: u64,
    pub checked_files: u64,
    pub links: [[u64; SLOTS]; SLOTS],
    pub max_unit_bytes: u64,
    pub elapsed_us: u64,
}

impl Media {
    pub fn renew(
        &self,
        unit: &Unit,
        bill: &mut DomainRepair,
        mut validate: impl FnMut(usize, &[u8]) -> Result<()>,
    ) -> Result<()> {
        if self.cells.is_some() && bill.withheld.is_some() {
            return Err(Error::Invalid(
                "use a cell sweep to recover interleaved media",
            ));
        }
        let n = self.index.layout.groups;
        let k = n - 2;
        let target = bill.target;
        let mut pending: [Vec<u8>; SLOTS] = std::array::from_fn(|_| Vec::new());
        let mut sources: [Option<Identity>; SLOTS] = [None; SLOTS];
        let mut old = Vec::new();
        let mut staged_bytes = 0;
        for slot in [2 * target, 2 * target + 1] {
            let size = unit.lengths[slot];
            if size == 0 {
                continue;
            }
            let member = self.member(slot)?;
            let (id, data) = if let Some(cells) = &self.cells {
                (None, cells.slice(unit, slot, 0..size, false)?)
            } else {
                member.domain_slice(unit, slot, 0..size)?
            };
            bill.checked_files += 1;
            if let Some(data) = &data {
                bill.target_read_bytes += data.len() as u64;
            }
            if bill.withheld.is_none() && data.is_none() {
                return Err(Error::Corrupt("return requires intact target files"));
            }
            old.push((slot, id, data));
        }
        for (i, route) in unit.routes.iter().enumerate() {
            let target_role = route.slots[..n]
                .iter()
                .position(|s| s / 2 == target)
                .ok_or(Error::Corrupt("unassigned domain target"))?;
            let dst = route.slots[target_role];
            let len = route.loc.len().div_ceil(k);
            let mut data = Vec::with_capacity(k);
            if bill.withheld.is_none() {
                let start = route.offsets[target_role];
                let returned = old
                    .iter()
                    .find(|p| p.0 == dst)
                    .and_then(|p| p.2.as_ref())
                    .and_then(|v| v.get(start..start + len))
                    .ok_or(Error::Corrupt("return span missing"))?;
                data.push((target_role, returned.to_vec()));
            }
            for role in 0..n {
                if data.len() == k {
                    break;
                }
                let slot = route.slots[role];
                if role == target_role || Some(slot / 2) == bill.withheld {
                    continue;
                }
                let start = route.offsets[role];
                let (id, part) = if let Some(cells) = &self.cells {
                    (None, cells.slice(unit, slot, start..start + len, false)?)
                } else {
                    self.member(slot)?
                        .domain_slice(unit, slot, start..start + len)?
                };
                let part = part.ok_or(Error::Corrupt("missing domain helper piece"))?;
                if sources[slot].is_some() && id != sources[slot] {
                    return Err(Error::Corrupt("domain helper changed during repair"));
                }
                sources[slot] = id;
                bill.donor_bytes += part.len() as u64;
                bill.links[slot][dst] += part.len() as u64;
                data.push((role, part));
            }
            let basis: Vec<_> = data.iter().map(|(r, p)| (*r, p.as_slice())).collect();
            let body = codec::decode(
                k,
                &basis,
                0..route.loc.len(),
                route.loc.len(),
                &route.loc.digest,
            )
            .ok_or(Error::Corrupt("no verified domain repair basis"))?;
            validate(i, &body)?;
            if route.offsets[target_role] != pending[dst].len() {
                return Err(Error::Corrupt("invalid domain output span"));
            }
            pending[dst].extend(codec::encode(k, target_role, &body));
            staged_bytes += len as u64;
        }
        bill.max_unit_bytes = bill.max_unit_bytes.max(staged_bytes);
        // Do not expose a repair before the last dependent range has been checked.
        for (slot, id) in sources.iter().enumerate() {
            if id.is_some() {
                self.member(slot)?.unchanged(&unit.name, *id)?;
            }
        }
        for (slot, id, prior) in old {
            let tier = self.member(slot)?;
            let bytes = &pending[slot];
            if self.cells.is_none() {
                tier.unchanged(&unit.name, id)?;
            }
            if bytes.len() != unit.lengths[slot] {
                return Err(Error::Corrupt("incomplete domain reconstruction"));
            }
            if prior.as_ref() == Some(bytes) {
                continue;
            }
            if bill.withheld.is_none() {
                return Err(Error::Corrupt(
                    "returning file differs from verified pieces",
                ));
            }
            let wrote = tier.restore_named(unit.name.clone(), Locator::new(bytes), id, bytes)?;
            if id.is_some() {
                bill.repaired += 1;
            } else {
                bill.created += 1;
            }
            if wrote {
                bill.written_bytes += bytes.len() as u64;
            }
            bill.readback_bytes += bytes.len() as u64;
        }
        bill.extents += 1;
        bill.ranges += unit.routes.len() as u64;
        bill.through = unit.through;
        Ok(())
    }
}
