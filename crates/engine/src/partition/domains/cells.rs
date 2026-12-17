use super::*;
use crate::{CellBuild, CellIo, CellSweep};
use std::time::Duration;
mod packs;
pub(super) use packs::batch;
mod watch;
pub use watch::{CellMaintenance, CellPass};

#[derive(Clone, Copy, Debug, Serialize)]
pub struct CellPolicy {
    pub extents: usize,
    pub idle_bps: u64,
    pub busy_bps: u64,
}

impl Default for CellPolicy {
    fn default() -> Self {
        Self {
            extents: 4096,
            idle_bps: 0,
            busy_bps: 0,
        }
    }
}

impl CellPolicy {
    pub fn validate(self) -> Result<()> {
        if !(1..=4096).contains(&self.extents)
            || !((self.idle_bps == 0 && self.busy_bps == 0)
                || (self.busy_bps >= 1_000_000
                    && self.busy_bps <= self.idle_bps
                    && self.idle_bps <= 64_000_000_000))
        {
            return Err(Error::Invalid(
                "expected 1..4096 extents and bounded busy/idle cell rates",
            ));
        }
        Ok(())
    }

    fn period(self, bytes: u64, busy: bool) -> Duration {
        let rate = if busy { self.busy_bps } else { self.idle_bps };
        if rate == 0 {
            Duration::ZERO
        } else {
            Duration::from_micros((bytes * 1_000_000).div_ceil(rate))
        }
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct CellRun {
    pub work: CellSweep,
    pub policy: CellPolicy,
    pub busy_turns: u64,
    pub charged_bytes: u64,
    pub paced_us: u64,
    pub elapsed_us: u64,
}

impl DomainStore {
    pub fn split_cells(&self, destination: &Path, lanes: usize) -> Result<CellBuild> {
        let tier = self.store.tier.as_ref().expect("domain binding");
        self.store
            .observe(|| self.media.split_cells(tier, destination, lanes))
    }

    pub fn open_cells(root: &Path, dir: &Path, generation: &str, lanes: usize) -> Result<Self> {
        Self::bind_index(root, dir, 4, generation, Some(lanes), None)
    }

    pub fn cell_io(&self) -> Option<CellIo> {
        self.media.cells.as_ref().map(|c| c.io())
    }
}

impl DomainRepairer {
    /// Presence and size can prioritize work, never verify any content.
    pub fn survey_cells(&self, hint: u8) -> Result<crate::CellSurvey> {
        let media = self.tier.domains().expect("domain binding");
        let cells = media
            .cells
            .as_ref()
            .ok_or(Error::Invalid("interleaved binding required"))?;
        let unavailable = media.missing();
        if hint > 15 || hint & unavailable != 0 || unavailable.count_ones() > 1 {
            return Err(Error::Invalid("invalid priority mask or unavailable group"));
        }
        let _lock = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        crate::observe_health(&self.health, || {
            self.tier.check_binding()?;
            media.check()?;
            let row = media
                .directory
                .as_ref()
                .expect("indexed cells")
                .certified(0)?;
            let book = media.directory.as_ref().expect("indexed").book.as_deref();
            let survey = cells.survey(row, unavailable, hint, book)?;
            media.check()?;
            Ok(survey)
        })
    }

    /// Check each attached group without taking verification credit for an absent group.
    pub fn patrol_cells(&self, policy: CellPolicy) -> Result<Vec<CellRun>> {
        if policy.extents != 4096 {
            return Err(Error::Invalid("patrol requires a full pass"));
        }
        let missing = self.tier.domains().expect("bound").missing();
        (0..4)
            .filter(|t| missing & (1 << t) == 0)
            .map(|t| self.recover_cells(t, policy))
            .collect()
    }

    /// Discover damage by content. Only a fresh sweep from zero can finish.
    pub fn recover_cells(&self, target: usize, policy: CellPolicy) -> Result<CellRun> {
        self.sweep(target, policy, &AtomicBool::new(false))
    }

    /// Patch a private clone when a packed part has same-length damage.
    pub fn patch_packed(&self, target: usize, policy: CellPolicy) -> Result<CellRun> {
        self.sweep_with(target, policy, &AtomicBool::new(false), true)
    }

    fn sweep(&self, target: usize, policy: CellPolicy, cancel: &AtomicBool) -> Result<CellRun> {
        self.sweep_with(target, policy, cancel, false)
    }

    fn sweep_with(
        &self,
        target: usize,
        policy: CellPolicy,
        cancel: &AtomicBool,
        patch: bool,
    ) -> Result<CellRun> {
        policy.validate()?;
        let media = self.tier.domains().expect("bound");
        let cells = media
            .cells
            .as_ref()
            .ok_or(Error::Invalid("interleaved binding required"))?;
        let directory = media.directory.as_ref().expect("indexed cells");
        if patch && directory.book.is_none() {
            return Err(Error::Invalid("patch requires packed media"));
        }
        let missing = media.missing();
        if target >= 4 || missing & (1 << target) != 0 || missing.count_ones() > 1 {
            return Err(Error::Invalid(
                "cell sweep requires the target and at least two other groups",
            ));
        }
        let held = if missing == 0 {
            (target + 1) % 4
        } else {
            missing.trailing_zeros() as usize
        };
        let _lock = media.repair.lock().map_err(|_| Error::NeedsRecovery)?;
        crate::observe_health(&self.health, || {
            let begin = Instant::now();
            let mut bill = CellSweep {
                target,
                held,
                lanes: cells.lanes,
                reflink: patch.then(crate::ReflinkWork::default),
                ..Default::default()
            };
            let mut demand = cells.demand();
            let mut busy_turns = 0;
            let mut charged_bytes = 0;
            let mut verified = 0;
            let mut paced = Duration::ZERO;
            self.tier.check_binding()?;
            media.check()?;
            let layout = &media.index.layout;
            while bill.extents < policy.extents as u64 && bill.through < layout.through {
                if cancel.load(std::sync::atomic::Ordering::Acquire) {
                    break;
                }
                crate::require_health(&self.health)?;
                let turn = Instant::now();
                let before = bill.bytes();
                let start = bill.through;
                let room = policy.extents as u64 - bill.extents;
                if directory.book.is_some()
                    && bill.extents != 0
                    && room < (super::bounded::PACK_LIMIT as u64).min(layout.extents - bill.extents)
                {
                    break;
                }
                let (bundle, rows) = batch(&self.db, directory, directory.book.as_deref(), start)?;
                if bundle.unit.prior_ranges != bill.ranges {
                    return Err(Error::Corrupt("cell range coverage changed"));
                }
                if bundle.count + bill.extents as usize > policy.extents {
                    if bill.extents == 0 {
                        return Err(Error::Invalid("extent budget splits first container"));
                    }
                    break;
                }
                bill.record_bytes += rows.records.iter().map(|r| r.1.len() as u64).sum::<u64>();
                verified += cells.reconcile(&bundle, &mut bill)?;
                let charged = bill.bytes() - before + bundle.metadata;
                charged_bytes += charged;
                bill.peak_turn_bytes = bill.peak_turn_bytes.max(charged);
                let now = cells.demand();
                let busy = now != demand;
                demand = now;
                busy_turns += u64::from(busy);
                let wait = policy.period(charged, busy).saturating_sub(turn.elapsed());
                if !wait.is_zero() {
                    let stamp = Instant::now();
                    while stamp.elapsed() < wait
                        && !cancel.load(std::sync::atomic::Ordering::Acquire)
                    {
                        std::thread::park_timeout(wait.saturating_sub(stamp.elapsed()));
                    }
                    paced += stamp.elapsed();
                }
            }
            self.tier.check_binding()?;
            media.check()?;
            bill.complete = bill.through == layout.through;
            if bill.complete
                && (bill.extents != layout.extents
                    || bill.ranges != layout.ranges
                    || bill.record_bytes != layout.record_bytes
                    || verified != layout.group_bytes)
            {
                return Err(Error::Corrupt("incomplete cell sweep"));
            }
            Ok(CellRun {
                work: bill,
                policy,
                busy_turns,
                charged_bytes,
                paced_us: paced.as_micros() as u64,
                elapsed_us: begin.elapsed().as_micros() as u64,
            })
        })
    }
}

#[test]
fn demand_changes_the_service_period_without_making_progress_optional() {
    let mut p = CellPolicy {
        extents: 1,
        idle_bps: 20_000_000,
        busy_bps: 2_000_000,
    };
    p.validate().unwrap();
    assert_eq!(p.period(2001, false).as_micros(), 101);
    assert_eq!(p.period(2001, true).as_micros(), 1001);
    p.busy_bps = 0;
    assert!(p.validate().is_err());
    p.busy_bps = p.idle_bps + 1;
    assert!(p.validate().is_err());
    p.extents = 0;
    assert!(p.validate().is_err());
}
