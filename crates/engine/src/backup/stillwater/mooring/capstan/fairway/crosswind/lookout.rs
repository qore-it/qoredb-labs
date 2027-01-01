//! Matched live verification using the same reader lease and page checks.
pub(super) mod tests;

use super::{BAD, Copy, Mode, Profile, Result, Timeline, Value, digest, ensure, json, scratch};
use crate::audit_lane::timing::Mark;
use crate::backup::stillwater::lookout::Walk;
use crate::{AuditBudget, AuditLane, AuditReader, Cut, PageLimits, Store};
use std::{
    fs::File,
    io::Write,
    path::Path,
    thread,
    time::{Duration, Instant},
};

pub(super) const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/lookout-protocol.md"
));
const BUDGET: AuditBudget = AuditBudget {
    limits: PageLimits {
        rows: 32,
        bytes: 32 << 20,
        examined: 256,
    },
    interval: Duration::from_millis(8),
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(in super::super) enum Placement {
    Inline,
    Separate,
}

pub(super) const ORDER: [(Placement, bool); 8] = {
    use Placement::{Inline, Separate};
    [
        (Inline, false),
        (Separate, false),
        (Separate, true),
        (Inline, true),
        (Inline, true),
        (Separate, true),
        (Separate, false),
        (Inline, false),
    ]
};

struct Inline {
    reader: AuditReader,
    through: u64,
    last: Option<Instant>,
    eligible: Option<Instant>,
    pages: Vec<Mark>,
}

impl Inline {
    fn publish(&mut self) {
        // A newer target cannot postpone a page already owed.
        if self.eligible.is_none() {
            let now = Instant::now();
            self.eligible = Some(
                self.last
                    .map_or(now, |last| now.max(last + BUDGET.interval)),
            );
        }
    }

    fn drive(&mut self, target: Cut, until: Instant) -> Result<()> {
        while let Some(due) = self.eligible
            && due < until
        {
            let delay = due.saturating_duration_since(Instant::now());
            if !delay.is_zero() {
                thread::sleep(delay);
            }
            let start = Instant::now();
            let page = self
                .reader
                .audit_page(target, self.through, BUDGET.limits)?;
            let mark = Mark::inline(start, &page, target, self.through)?;
            self.last = Some(start);
            self.through = mark.through;
            self.pages.push(mark);
            self.eligible = (self.through < target.sequence).then_some(start + BUDGET.interval);
        }
        Ok(())
    }
}

enum Driver {
    Inline(Inline),
    Separate(AuditLane),
}

impl Driver {
    fn publish(&mut self, target: Cut) -> Result<()> {
        match self {
            Self::Separate(lane) => lane.publish(target),
            Self::Inline(owner) => {
                owner.publish();
                Ok(())
            }
        }
    }

    fn complete(&mut self, target: Cut, bound: Duration) -> Result<Vec<Mark>> {
        match self {
            Self::Separate(lane) => lane.drain_marks(target, bound),
            Self::Inline(owner) => {
                owner.drive(target, Instant::now() + bound)?;
                ensure(owner.through == target.sequence, BAD)?;
                Ok(std::mem::take(&mut owner.pages))
            }
        }
    }
}

pub(in super::super) struct Live {
    driver: Driver,
    target: Cut,
    origin: Option<Instant>,
    notification: Duration,
    walk: Walk,
}

impl Live {
    pub(super) fn warm(db: &Store, placement: Placement) -> Result<Self> {
        let start = Instant::now();
        let target = db.pin(None)?;
        let initial = target.sequence;
        let (seed, events, bytes) = match initial {
            25_000 => (64, 4, 4_000_000),
            4 => (2, 1, 1),
            _ => return Err(BAD),
        };
        let prefix = db.pin(Some(initial - seed))?;
        let reader = db.audit_reader()?;
        ensure(reader.store_id() == target.store_id, BAD)?;
        let mut driver = match placement {
            Placement::Inline => Driver::Inline(Inline {
                reader,
                through: 0,
                last: None,
                eligible: None,
                pages: vec![],
            }),
            Placement::Separate => {
                let lane = AuditLane::start(reader, BUDGET)?;
                lane.track_pages();
                Driver::Separate(lane)
            }
        };
        driver.publish(prefix)?;
        let pages = driver.complete(prefix, Duration::from_secs(260))?;
        let mut through = 0;
        let mut warm_events = 0;
        let mut warm_bytes = 0;
        for page in &pages {
            ensure(
                page.target == prefix.sequence && page.after == through && page.through > through,
                BAD,
            )?;
            warm_events += page.events;
            warm_bytes += page.logical;
            through = page.through;
        }
        ensure(
            through == prefix.sequence
                && warm_events == events * through
                && warm_bytes == bytes * through,
            BAD,
        )?;
        let walk = Walk {
            lane: format!("{placement:?}"),
            initial,
            seed,
            warm_ns: start.elapsed().as_nanos() as u64,
            warm_pages: pages.len() as u64,
            warm_events,
            warm_bytes,
            commits: vec![],
            pages: vec![],
            steps: vec![],
        };
        Ok(Self {
            driver,
            target,
            origin: None,
            notification: Duration::ZERO,
            walk,
        })
    }

    pub(super) fn begin(&mut self, origin: Instant) -> Result<()> {
        ensure(self.origin.replace(origin).is_none(), BAD)?;
        self.notify()
    }

    fn notify(&mut self) -> Result<()> {
        let at = Instant::now();
        self.driver.publish(self.target)?;
        self.notification += at.elapsed();
        Ok(())
    }

    pub(in super::super) fn before(&mut self, due: Instant) -> Result<()> {
        if let Driver::Inline(owner) = &mut self.driver {
            owner.drive(self.target, due)?;
        }
        Ok(())
    }

    pub(in super::super) fn committed(&mut self, seq: u64, replied: Instant) -> Result<()> {
        let origin = self.origin.ok_or(BAD)?;
        ensure(seq == self.target.sequence + 1 && replied >= origin, BAD)?;
        self.target.sequence = seq;
        self.walk
            .commits
            .push([seq, (replied - origin).as_nanos() as u64]);
        self.notify()
    }

    pub(in super::super) fn drain(&mut self) -> Result<()> {
        let origin = self.origin.ok_or(BAD)?;
        let ns = |instant: Instant| (instant - origin).as_nanos() as u64;
        for m in self.driver.complete(self.target, Duration::from_secs(30))? {
            self.walk.pages.push([
                ns(m.start),
                ns(m.done),
                m.target,
                m.after,
                m.through,
                m.events,
                m.logical,
                m.decoded,
            ]);
        }
        Ok(())
    }

    pub(super) fn save(
        mut self,
        data: &Timeline,
        copy: &Copy,
        dir: &Path,
        row: &mut Value,
        profile: Profile,
    ) -> Result<()> {
        if let Driver::Separate(lane) = self.driver {
            let progress = lane.stop()?;
            ensure(
                progress.failure.is_none()
                    && progress.audited_through == self.target.sequence
                    && progress.pages == self.walk.warm_pages + self.walk.pages.len() as u64,
                BAD,
            )?;
        }
        let origin = self.origin.ok_or(BAD)?;
        let ns = |instant: Instant| (instant - origin).as_nanos() as u64;
        for &(n, start, end) in copy.writes.steps() {
            ensure(end <= origin + Duration::from_nanos(data.receiver[0]), BAD)?;
            self.walk.steps.push([n, ns(start), ns(end)]);
        }
        let raw = serde_json::to_vec(&self.walk).map_err(|_| BAD)?;
        ensure(raw.len() <= 4 << 20, BAD)?;
        let mut file = File::create_new(dir.join("walk.json"))?;
        file.write_all(&raw)?;
        file.sync_all()?;
        row["walk_sha256"] = json!(digest(&raw));
        row["lane"] = json!(self.walk.lane);
        row["entry_wait_us"] = json!(data.samples.first().ok_or(BAD)?.at_us.unsigned_abs());
        row["warm_ns"] = json!(self.walk.warm_ns);
        row["warm_pages"] = json!(self.walk.warm_pages);
        row["step_stalls"] = json!(
            data.sources
                .iter()
                .filter(|&&[start, end]| {
                    end - start >= 100_000_000
                        && self
                            .walk
                            .steps
                            .iter()
                            .any(|&[_, a, b]| a.max(start) < b.min(end))
                })
                .count()
        );
        row["longest_page_ns"] = json!(
            self.walk
                .pages
                .iter()
                .map(|p| p[1] - p[0])
                .max()
                .ok_or(BAD)?
        );
        row["audit"] = match profile.policy {
            Some(policy) => {
                super::outrigger::save_flow(
                    policy,
                    origin,
                    copy,
                    dir,
                    &self.walk.steps,
                    data.receiver,
                    row,
                )?;
                if profile.writer.cohorts() {
                    self.walk.analyze_convoy(&data.groups, row)?
                } else {
                    self.walk
                        .analyze_for(&data.groups, row, policy.flush() != super::Flush::End)?
                }
            }
            None => self.walk.analyze(&data.groups, row)?,
        };
        let active = row["audit"]["occupancy_ns"].as_u64().ok_or(BAD)?;
        row["notify_ns"] = json!(self.notification.as_nanos());
        let occupied = active + self.notification.as_nanos() as u64;
        row["reserve_with_audit"] = json!(
            row["headroom_met"] == true
                && row["audit"]["audit_met"] == true
                && occupied * 10 <= row["clock"]["offers"].as_u64().ok_or(BAD)? * 16_000_000 * 9
        );
        Ok(())
    }
}

#[test]
#[ignore = "release only after fresh 100 GB load and host controls"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_LOOKOUT_ARM")
        .unwrap()
        .parse()
        .unwrap();
    let &(lane, busy) = ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"protocol":plan,"mode":"Paced","variant":"Pair","busy":busy,"lane":format!("{lane:?}")
        }),
    );
    let profile = Profile {
        index,
        busy,
        writer: super::Variant::Pair,
        lane: Some(lane),
        policy: None,
    };
    let mut row =
        super::run_cell(&root, &plan, "lookout", Mode::Paced, profile).inspect_err(|e| {
            scratch::record(
                &root,
                &format!("failed-{index}.json"),
                &json!({"index":index,"error":e.to_string()}),
            );
        })?;
    scratch::record(&root, &format!("lookout-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nLookout detail: {row}");
    Ok(())
}
