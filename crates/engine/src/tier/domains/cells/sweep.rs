use super::*;
type Hash = [u8; 32];

#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
pub struct CellSweep {
    pub target: usize,
    pub held: usize,
    pub lanes: usize,
    pub through: u64,
    pub ranges: u64,
    pub extents: u64,
    pub complete: bool,
    pub record_bytes: u64,
    pub checked_files: u64,
    pub checked_parts: u64,
    pub missing_parts: u64,
    pub damaged_parts: u64,
    pub created: u64,
    pub repaired: u64,
    pub target_read_bytes: u64,
    pub donor_reads: u64,
    pub donor_bytes: u64,
    pub written_bytes: u64,
    pub readback_bytes: u64,
    pub links: [[u64; 8]; 8],
    pub max_unit_bytes: u64,
    pub peak_turn_bytes: u64,
}

impl CellSweep {
    pub(crate) fn bytes(&self) -> u64 {
        self.record_bytes
            + self.target_read_bytes
            + self.donor_bytes
            + self.written_bytes
            + self.readback_bytes
    }
}

struct FileState {
    slot: usize,
    old: Vec<(Option<Identity>, Option<Vec<u8>>)>,
    joined: Vec<u8>,
}

impl FileState {
    fn inspect(
        cells: &Cells,
        unit: &Unit,
        slot: usize,
        expected: Hash,
        bill: &mut CellSweep,
    ) -> Result<Self> {
        let mut state = Self {
            slot,
            old: Vec::new(),
            joined: vec![0; unit.lengths[slot]],
        };
        let mut missing = 0;
        for lane in 0..cells.lanes {
            let len = before(state.joined.len(), lane, cells.lanes);
            if len == 0 {
                break;
            }
            let (id, data) = cells.read(unit, slot, lane, 0..len)?;
            if let Some(bytes) = &data {
                bill.target_read_bytes += len as u64;
                for (dst, b) in state
                    .joined
                    .iter_mut()
                    .skip(lane)
                    .step_by(cells.lanes)
                    .zip(bytes)
                {
                    *dst = *b;
                }
            } else {
                missing |= 1u16 << lane;
            }
            state.old.push((id, data));
            bill.checked_parts += 1;
        }
        bill.checked_files += 1;
        if missing != 0 {
            state.restore(cells, unit, missing, bill)?;
        }
        if Sha256::digest(&state.joined).as_slice() != expected {
            // A same-length error has no trustworthy lane number.
            let other = ((1u16 << state.old.len()) - 1) ^ missing;
            if other != 0 {
                state.restore(cells, unit, other, bill)?;
            }
            if Sha256::digest(&state.joined).as_slice() != expected {
                return Err(Error::Corrupt(
                    "reconstructed cell differs from enrolled file",
                ));
            }
        }
        Ok(state)
    }

    fn restore(
        &mut self,
        cells: &Cells,
        unit: &Unit,
        mask: u16,
        bill: &mut CellSweep,
    ) -> Result<()> {
        for route in &unit.routes {
            let Some(t) = route.slots[..4].iter().position(|&slot| slot == self.slot) else {
                continue;
            };
            let length = route.loc.len().div_ceil(2);
            let base = route.offsets[t];
            for lane in 0..cells.lanes {
                if mask & (1 << lane) == 0 {
                    continue;
                }
                let first = (lane + cells.lanes - base % cells.lanes) % cells.lanes;
                if first >= length {
                    continue;
                }
                let n = (length - first).div_ceil(cells.lanes);
                let mut basis = Vec::with_capacity(2);
                for role in 0..4 {
                    let src = route.slots[role];
                    if role == t || src / 2 == bill.held {
                        continue;
                    }
                    let at = route.offsets[role] + first;
                    let start = at / cells.lanes;
                    let (_, data) = cells.read(unit, src, at % cells.lanes, start..start + n)?;
                    let data = data.ok_or(Error::Corrupt("required donor cell unavailable"))?;
                    bill.donor_reads += 1;
                    bill.donor_bytes += n as u64;
                    bill.links[src][self.slot] += n as u64;
                    basis.push((role, data));
                }
                let [a, b] = basis.as_slice() else {
                    return Err(Error::Corrupt("invalid cell basis"));
                };
                let recovered = codec::project(t, (a.0, &a.1), (b.0, &b.1))
                    .ok_or(Error::Corrupt("singular cell basis"))?;
                for (i, byte) in recovered.into_iter().enumerate() {
                    self.joined[base + first + i * cells.lanes] = byte;
                }
            }
        }
        Ok(())
    }

    fn stable(&self, cells: &Cells, name: &str) -> Result<()> {
        for (lane, (id, _)) in self.old.iter().enumerate() {
            cells.path(self.slot, lane)?.unchanged(name, *id)?;
        }
        Ok(())
    }

    fn publish(self, cells: &Cells, name: &str, bill: &mut CellSweep) -> Result<()> {
        for (lane, (id, old)) in self.old.into_iter().enumerate() {
            let bytes = part(&self.joined, lane, cells.lanes);
            let member = cells.path(self.slot, lane)?;
            if old.as_ref() == Some(&bytes) {
                member.unchanged(name, id)?;
                continue;
            }
            let wrote = member.restore_named(name.to_owned(), Locator::new(&bytes), id, &bytes)?;
            if id.is_some() {
                bill.damaged_parts += 1;
                bill.repaired += 1;
            } else {
                bill.missing_parts += 1;
                bill.created += 1;
            }
            if wrote {
                bill.written_bytes += bytes.len() as u64;
            }
            bill.readback_bytes += bytes.len() as u64;
        }
        Ok(())
    }
}

impl Cells {
    pub fn reconcile(
        &self,
        unit: &Unit,
        expected: &[Option<Hash>; SLOTS],
        bill: &mut CellSweep,
    ) -> Result<u64> {
        let mut states = Vec::new();
        let mut total = 0;
        for slot in [2 * bill.target, 2 * bill.target + 1] {
            if let Some(hash) = expected[slot] {
                total += unit.lengths[slot] as u64;
                states.push(FileState::inspect(self, unit, slot, hash, bill)?);
            } else if unit.lengths[slot] != 0 {
                return Err(Error::Corrupt("missing target commitment"));
            }
        }
        if states.is_empty() {
            return Err(Error::Corrupt("empty target extent"));
        }
        for state in &states {
            state.stable(self, &unit.name)?;
        }
        for state in states {
            state.publish(self, &unit.name, bill)?;
        }
        bill.max_unit_bytes = bill.max_unit_bytes.max(total);
        bill.through = unit.through;
        bill.ranges += unit.routes.len() as u64;
        bill.extents += 1;
        Ok(total)
    }
}
