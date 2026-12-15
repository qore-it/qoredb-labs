//! Interleave new protection with bounded sweeps of already protected ranges.
use super::*;
use crate::{MirrorOptions, RepairStats, partition::MirrorCursor};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct TierMirrorStatus {
    pub store_id: StoreId,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub options: Option<MirrorOptions>,
    pub through: u64,
    pub ranges: u64,
    pub bytes: u64,
    pub passes: u64,
    pub pending: bool,
    pub limited: bool,
    #[serde(flatten)]
    pub work: RepairStats,
    pub work_us: u64,
    pub max_work_us: u64,
}

#[derive(Default)]
pub(super) struct Progress {
    options: Option<MirrorOptions>,
    external: u64,
    initial: u64,
    high: MirrorCursor,
    scan: MirrorCursor,
    target: u64,
    prefer_scan: bool,
    passes: u64,
    limited: bool,
    work: RepairStats,
    work_us: u64,
    max_work_us: u64,
}

impl Progress {
    pub(super) fn new(store: &Store) -> Result<Option<Box<Self>>> {
        let Some(mirror) = store.tier.as_ref().and_then(|t| t.mirror()) else {
            return Ok(None);
        };
        let initial = store.tier()?.through;
        Ok(Some(Box::new(Self {
            options: Some(mirror.options),
            external: initial,
            initial,
            ..Default::default()
        })))
    }

    pub(super) fn transferred(&mut self, rows: u64) {
        self.external += rows;
        if self.initial == 0 {
            self.initial = self.external;
        }
    }

    pub(super) fn ready(&self) -> Option<MirrorOptions> {
        self.options
            .filter(|_| self.high.through > 0 || (self.external > 0 && !self.limited))
    }

    fn next(&self) -> (MirrorCursor, bool) {
        let extend = !self.limited && self.high.through < self.external;
        let rescan = self.target > 0 && (!extend || self.prefer_scan);
        (if rescan { self.scan } else { self.high }, rescan)
    }

    fn complete(&mut self, next: Option<(MirrorCursor, RepairStats)>, scan: bool, elapsed: u64) {
        let Some((cursor, work)) = next else {
            self.limited = true;
            self.target = self.high.through;
            return;
        };
        self.work.add(work);
        self.work_us = self.work_us.saturating_add(elapsed);
        self.max_work_us = self.max_work_us.max(elapsed);
        self.prefer_scan = !scan;
        if scan {
            self.scan = cursor;
        } else {
            self.high = cursor;
        }
        if (scan && cursor.through == self.target)
            || (self.target == 0 && cursor.through == self.initial)
        {
            self.scan = MirrorCursor::default();
            self.target = self.high.through;
            if !self.limited {
                self.passes = self.passes.saturating_add(1);
            }
        }
    }
}

impl Maintenance {
    pub(super) fn protect(&self, store: &Store) -> Result<()> {
        let (cursor, scan) = self
            .counters()
            .mirror
            .as_ref()
            .expect("scheduled mirror")
            .next();
        let start = Instant::now();
        let next = store.mirror_step(cursor)?;
        let elapsed = micros(start);
        self.counters()
            .mirror
            .as_mut()
            .expect("scheduled mirror")
            .complete(next, scan, elapsed);
        Ok(())
    }

    pub(crate) fn mirror_status(&self, store: &Store) -> Result<TierMirrorStatus> {
        let info = store.tier()?;
        let counters = self.counters();
        let off = Progress::default();
        let p = counters.mirror.as_deref().unwrap_or(&off);
        Ok(TierMirrorStatus {
            store_id: info.store_id,
            head: info.head,
            external_through: info.through,
            external_ranges: info.partitions,
            external_bytes: info.file_bytes,
            options: p.options,
            through: p.high.through,
            ranges: p.high.ranges,
            bytes: p.high.bytes,
            passes: p.passes,
            pending: p.options.is_some() && p.high.through < info.through,
            limited: p.limited,
            work: p.work,
            work_us: p.work_us,
            max_work_us: p.max_work_us,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continued_growth_cannot_starve_verification_or_new_protection() {
        let mut p = Progress {
            options: Some(MirrorOptions::default()),
            ..Default::default()
        };
        let mut revisited = 0;
        for _ in 0..200 {
            p.transferred(1);
            let (mut from, rescan) = p.next();
            if rescan && from.through == 0 {
                revisited += 1;
            }
            from.through += 1;
            from.ranges += 1;
            from.bytes += 1024;
            p.complete(
                Some((
                    from,
                    RepairStats {
                        checked_ranges: 1,
                        ..Default::default()
                    },
                )),
                rescan,
                1,
            );
        }
        assert_eq!(p.high.ranges, 100);
        assert!(p.passes >= 5 && revisited >= 5);
        assert_eq!(p.work.checked_ranges, 200);
    }
}
