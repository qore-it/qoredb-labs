use super::*;
use container::Segment;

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
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reflink: Option<crate::ReflinkWork>,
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
        expected: &[Segment],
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
                if cells.mode == Some(PackMode::Range) {
                    span::scatter(unit, slot, cells.lanes, lane, bytes, &mut state.joined);
                } else {
                    for (dst, b) in state
                        .joined
                        .iter_mut()
                        .skip(lane)
                        .step_by(cells.lanes)
                        .zip(bytes)
                    {
                        *dst = *b;
                    }
                }
            } else {
                missing |= 1u16 << lane;
            }
            state.old.push((id, data));
            bill.checked_parts += 1;
        }
        bill.checked_files += expected.len() as u64;
        if missing != 0 {
            state.restore(cells, unit, missing, 0..unit.lengths[slot], bill)?;
        }
        for item in expected {
            if Sha256::digest(&state.joined[item.span.clone()]).as_slice() != item.digest {
                // A same-length error has no trustworthy lane number.
                let other = ((1u16 << state.old.len()) - 1) ^ missing;
                if other != 0 {
                    state.restore(cells, unit, other, item.span.clone(), bill)?;
                }
                if Sha256::digest(&state.joined[item.span.clone()]).as_slice() != item.digest {
                    return Err(Error::Corrupt(
                        "reconstructed cell differs from enrolled file",
                    ));
                }
            }
        }
        Ok(state)
    }

    fn restore(
        &mut self,
        cells: &Cells,
        unit: &Unit,
        mask: u16,
        section: Range<usize>,
        bill: &mut CellSweep,
    ) -> Result<()> {
        for route in &unit.routes {
            let Some(t) = route.slots[..4].iter().position(|&slot| slot == self.slot) else {
                continue;
            };
            let length = route.loc.len().div_ceil(2);
            let base = route.offsets[t];
            if !section.contains(&base) {
                continue;
            }
            for s in span::slices(base, length, cells.lanes) {
                if mask & (1 << s.lane) == 0 {
                    continue;
                }
                let contiguous = cells.mode == Some(PackMode::Range);
                let (first, step) = if contiguous {
                    (s.start - base, 1)
                } else {
                    (
                        (s.lane + cells.lanes - base % cells.lanes) % cells.lanes,
                        cells.lanes,
                    )
                };
                let n = s.len;
                let mut basis = Vec::with_capacity(2);
                for role in 0..4 {
                    let src = route.slots[role];
                    if role == t || src / 2 == bill.held {
                        continue;
                    }
                    let at = route.offsets[role] + first;
                    let (data, reads) = if contiguous {
                        cells.range_slice(unit, src, at..at + n, false)?
                    } else {
                        let start = at / cells.lanes;
                        let (_, data) =
                            cells.read(unit, src, at % cells.lanes, start..start + n)?;
                        (data, 1)
                    };
                    let data = data.ok_or(Error::Corrupt("required donor cell unavailable"))?;
                    bill.donor_reads += reads;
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
                    self.joined[base + first + i * step] = byte;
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

    fn publish(self, cells: &Cells, unit: &Unit, bill: &mut CellSweep) -> Result<()> {
        let name = &unit.name;
        let parts = span::encode(unit, self.slot, &self.joined, cells.lanes, cells.mode)?;
        for (lane, ((id, old), bytes)) in self.old.into_iter().zip(parts).enumerate() {
            let member = cells.path(self.slot, lane)?;
            if old.as_ref() == Some(&bytes) {
                member.unchanged(name, id)?;
                continue;
            }
            let mut delta = crate::ReflinkWork::default();
            let wrote =
                member.restore_via(name.clone(), Locator::new(&bytes), id, &bytes, |staging| {
                    let Some(original) = old.as_ref().filter(|_| bill.reflink.is_some()) else {
                        return member.publish_new(staging, &bytes);
                    };
                    let source = member.named_file(name, original.len())?;
                    if Some(identity(&source)?) != id || bytes.len() != original.len() {
                        return Err(Error::Corrupt("changed packed clone source"));
                    }
                    let output = member.private_file()?;
                    if !Tier::clone_for_repair(&output, &source)? {
                        delta.fallback_files = 1;
                        delta.fallback_bytes = bytes.len() as u64;
                        return member.publish_new(staging, &bytes);
                    }
                    let diff = || bytes.iter().zip(original);
                    let changed = |(a, b): (&u8, &u8)| a != b;
                    let first = diff()
                        .position(changed)
                        .ok_or(Error::Corrupt("no packed patch"))?;
                    let last = diff().rposition(changed).expect("changed bytes");
                    output
                        .write_all_at(&bytes[first..=last], first as u64)
                        .storage()?;
                    if Some(identity(&source)?) != id {
                        return Err(Error::Corrupt("packed source changed during clone"));
                    }
                    member.unchanged(name, id)?;
                    delta.cloned_files = 1;
                    delta.cloned_bytes = bytes.len() as u64;
                    delta.patched_pieces = 1;
                    delta.patched_bytes = (last - first + 1) as u64;
                    member.link_new(staging, &output)
                })?;
            if id.is_some() {
                bill.damaged_parts += 1;
                bill.repaired += 1;
            } else {
                bill.missing_parts += 1;
                bill.created += 1;
            }
            if wrote {
                bill.written_bytes += if delta.cloned_files == 1 {
                    delta.patched_bytes
                } else {
                    bytes.len() as u64
                };
                if let Some(stats) = &mut bill.reflink {
                    stats.add(delta);
                }
            }
            bill.readback_bytes += bytes.len() as u64;
        }
        Ok(())
    }
}

impl Cells {
    pub fn reconcile(&self, batch: &Bundle, bill: &mut CellSweep) -> Result<u64> {
        let unit = &batch.unit;
        let mut states = Vec::new();
        let mut total = 0;
        for slot in [2 * bill.target, 2 * bill.target + 1] {
            let commitments = &batch.segments[slot];
            if !commitments.is_empty() {
                total += unit.lengths[slot] as u64;
                states.push(FileState::inspect(self, unit, slot, commitments, bill)?);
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
            state.publish(self, unit, bill)?;
        }
        bill.max_unit_bytes = bill.max_unit_bytes.max(total);
        bill.through = unit.through;
        bill.ranges += unit.routes.len() as u64;
        bill.extents += batch.count as u64;
        Ok(total)
    }
}
