//! Stripe the original byte symbols across paired failure units inside a group.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

mod install;
mod sweep;
pub use install::CellBuild;
pub use sweep::CellSweep;

#[derive(Clone, Copy, Debug, Default, Serialize, Eq, PartialEq)]
pub struct CellIo {
    pub reads: u64,
    pub read_bytes: u64,
    pub lane_bytes: [u64; 8],
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct CellSurvey {
    pub through: u64,
    pub checked_parts: u64,
    pub sampled: [u8; 4],
    pub missing: [u8; 4],
    pub wrong_length: [u8; 4],
    pub unavailable: u8,
    pub hint: u8,
    pub priority: u8,
    pub route_bytes: u64,
    pub witness_bytes: u64,
    pub verified_ranges: u64,
}

impl CellIo {
    pub fn since(self, before: Self) -> Self {
        Self {
            reads: self.reads.saturating_sub(before.reads),
            read_bytes: self.read_bytes.saturating_sub(before.read_bytes),
            lane_bytes: std::array::from_fn(|i| {
                self.lane_bytes[i].saturating_sub(before.lane_bytes[i])
            }),
        }
    }
}

pub(crate) struct Cells {
    pub lanes: usize,
    paths: Vec<Option<Tier>>,
    io: Mutex<CellIo>,
    demand: AtomicU64,
    pub(crate) watching: std::sync::atomic::AtomicBool,
}

fn before(end: usize, lane: usize, lanes: usize) -> usize {
    end.saturating_sub(lane).div_ceil(lanes)
}

fn part(bytes: &[u8], lane: usize, lanes: usize) -> Vec<u8> {
    bytes.iter().skip(lane).step_by(lanes).copied().collect()
}

pub(super) fn seal(index: &Index, dir: &directory::Directory, lanes: usize) -> Result<Vec<u8>> {
    if index.layout.groups != 4 || !matches!(lanes, 1 | 4 | 8) {
        return Err(Error::Invalid(
            "cells require four groups and 1, 4 or 8 lanes",
        ));
    }
    let mut bytes = b"QCL1".to_vec();
    bytes.push(lanes as u8);
    bytes.extend(dir.generation);
    bytes.extend(index.seal()?);
    Ok(bytes)
}

impl Cells {
    pub fn survey(
        &self,
        cert: directory::Certified,
        unavailable: u8,
        hint: u8,
    ) -> Result<CellSurvey> {
        let mut report = CellSurvey {
            through: cert.row.through,
            route_bytes: cert.route_bytes,
            witness_bytes: cert.witness_bytes,
            unavailable,
            hint,
            priority: hint,
            ..Default::default()
        };
        for slot in 0..8 {
            let group = slot / 2;
            if unavailable & (1 << group) != 0 || cert.digests[slot].is_none() {
                continue;
            }
            for lane in 0..self.lanes {
                let length = before(cert.row.lengths[slot], lane, self.lanes);
                if length == 0 {
                    continue;
                }
                report.checked_parts += 1;
                report.sampled[group] |= 1 << lane;
                let member = self.path(slot, lane)?;
                member.check_binding()?;
                let _lock = member
                    .0
                    .files
                    .replacement
                    .read()
                    .map_err(|_| Error::NeedsRecovery)?;
                match member.regular(&cert.row.name)? {
                    None => report.missing[group] |= 1 << lane,
                    Some((_, meta)) if meta.len() != length as u64 => {
                        report.wrong_length[group] |= 1 << lane
                    }
                    _ => continue,
                }
                report.priority |= 1 << group;
            }
        }
        Ok(report)
    }

    pub(super) fn bind(root: &Path, slots: &[Option<Tier>], lanes: usize) -> Result<Self> {
        let mut seen = std::collections::BTreeSet::new();
        let mut paths = Vec::with_capacity(8 * lanes);
        for p in slots.iter().flatten() {
            let meta = p.0.files.dir.metadata().storage()?;
            seen.insert((meta.dev(), meta.ino()));
        }
        for parent in slots {
            for lane in 0..lanes {
                let Some(parent) = parent else {
                    paths.push(None);
                    continue;
                };
                let tier = Tier::open(&parent.0.files.path.join(format!("lane-{lane}")))?;
                tier.check_root(root)?;
                let meta = tier.0.files.dir.metadata().storage()?;
                if !seen.insert((meta.dev(), meta.ino())) {
                    return Err(Error::Corrupt("aliased cell directory"));
                }
                paths.push(Some(tier));
            }
        }
        Ok(Self {
            lanes,
            paths,
            io: Mutex::default(),
            demand: AtomicU64::new(0),
            watching: Default::default(),
        })
    }

    pub fn foreground(&self) {
        self.demand.fetch_add(1, Ordering::Relaxed);
    }
    pub fn demand(&self) -> u64 {
        self.demand.load(Ordering::Relaxed)
    }
    pub fn io(&self) -> CellIo {
        *self.io.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn check(&self) -> Result<()> {
        for p in self.paths.iter().flatten() {
            p.check_binding()?;
        }
        Ok(())
    }

    fn path(&self, slot: usize, lane: usize) -> Result<&Tier> {
        self.paths
            .get(slot * self.lanes + lane)
            .and_then(Option::as_ref)
            .ok_or(Error::Invalid("cell member unavailable"))
    }

    fn read(
        &self,
        unit: &Unit,
        slot: usize,
        lane: usize,
        span: Range<usize>,
    ) -> Result<(Option<Identity>, Option<Vec<u8>>)> {
        let member = self.path(slot, lane)?;
        member.check_binding()?;
        let _lock = member
            .0
            .files
            .replacement
            .read()
            .map_err(|_| Error::NeedsRecovery)?;
        let Some((file, meta)) = member.regular(&unit.name)? else {
            return Ok((None, None));
        };
        let id = stamp(&meta);
        let len = before(unit.lengths[slot], lane, self.lanes);
        if meta.len() != len as u64 {
            return Ok((Some(id), None));
        }
        if span.is_empty() || span.end > len {
            return Err(Error::Corrupt("invalid cell offset"));
        }
        let mut bytes = vec![0; span.len()];
        file.read_exact_at(&mut bytes, span.start as u64)
            .storage()?;
        if identity(&file)? != id {
            return Err(Error::Corrupt("cell changed during read"));
        }
        member.unchanged(&unit.name, Some(id))?;
        Ok((Some(id), Some(bytes)))
    }

    pub(super) fn slice(
        &self,
        unit: &Unit,
        slot: usize,
        span: Range<usize>,
        foreground: bool,
    ) -> Result<Option<Vec<u8>>> {
        if span.is_empty() || span.end > unit.lengths[slot] {
            return Err(Error::Corrupt("invalid interleaved span"));
        }
        if foreground {
            self.foreground();
        }
        let mut out = vec![0; span.len()];
        for lane in 0..self.lanes {
            let first = before(span.start, lane, self.lanes);
            let end = before(span.end, lane, self.lanes);
            if first == end {
                continue;
            }
            let (_, Some(bytes)) = self.read(unit, slot, lane, first..end)? else {
                return Ok(None);
            };
            if foreground {
                let mut io = self.io.lock().unwrap_or_else(|p| p.into_inner());
                io.reads = io.reads.saturating_add(1);
                io.read_bytes = io.read_bytes.saturating_add(bytes.len() as u64);
                io.lane_bytes[lane] = io.lane_bytes[lane].saturating_add(bytes.len() as u64);
            }
            for (i, b) in bytes.into_iter().enumerate() {
                out[(first + i) * self.lanes + lane - span.start] = b;
            }
        }
        Ok(Some(out))
    }
}

#[test]
fn arbitrary_subspans_of_unequal_files_round_trip_without_extra_symbols() {
    for lanes in [1, 4, 8] {
        for len in 1..=45 {
            let data = (0..len as u8).collect::<Vec<_>>();
            for lane in 0..lanes {
                let file = part(&data, lane, lanes);
                for from in 0..len {
                    for through in from + 1..=len {
                        let expected = (from..through)
                            .filter(|i| i % lanes == lane)
                            .map(|i| i as u8);
                        let selected =
                            &file[before(from, lane, lanes)..before(through, lane, lanes)];
                        assert!(selected.iter().copied().eq(expected));
                    }
                }
            }
        }
    }
}
