//! One bounded, resumable maintenance lane per managed server.
use super::dispatch::Database;
use crate::{
    MAX_FRAME_BYTES, PageLimits, Result, SearchOptions, SearchPage, SearchPath, SearchSelector,
    Selector, Store, StoreId, TextProgress, TimeProgress, schema::time::TimeBatch,
    search::TextBatch,
};
use serde::{Deserialize, Serialize};
use std::io;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const TRIGGER: u64 = 3;
mod frames;
#[cfg(test)]
pub(super) mod handoff_lab;
mod mirror;
mod scrub;
mod workers;
pub use mirror::TierMirrorStatus;
pub use scrub::{CodeScrubStatus, CodeScrubWork, ScrubPhase};
pub use workers::CodeWorkerStatus;
mod demand;
mod placement;
pub use demand::PackingPlanStatus;
pub use frames::TierReadStatus;
mod transfer;
use crate::FramePacking;
use placement::Movement;
pub use placement::{CompactionStatus, PackingStatus, PartitionOptions, PartitionStatus};
use transfer::Transfers;
pub use transfer::{TierOptions, TierStatus};
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Eq, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MaintenanceMode {
    #[default]
    Off,
    /// Resume both indexes, but create a text index only after selective main scans.
    Auto,
    /// Also create a text index on a store without one.
    Eager,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MaintenanceOptions {
    pub mode: MaintenanceMode,
    pub rows: usize,
    pub interval_ms: u64,
}

impl Default for MaintenanceOptions {
    fn default() -> Self {
        Self {
            mode: MaintenanceMode::Off,
            rows: 8,
            interval_ms: 25,
        }
    }
}

impl MaintenanceOptions {
    pub fn validate(self) -> io::Result<()> {
        if !(1..=16).contains(&self.rows) || !(1..=60_000).contains(&self.interval_ms) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected 1..=16 maintenance rows and 1..=60000 interval milliseconds",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize, Deserialize)]
pub struct MaintenanceStatus {
    pub store_id: StoreId,
    pub options: MaintenanceOptions,
    pub head: u64,
    pub text: Option<TextProgress>,
    pub time: Option<TimeProgress>,
    pub text_pending: bool,
    pub time_pending: bool,
    pub selective_scans: u64,
    pub selective_scan_bytes: u64,
    pub text_batches: u64,
    pub time_batches: u64,
    pub text_transactions: u64,
    pub time_transactions: u64,
    pub decoded_bytes: u64,
    pub max_batch_transactions: usize,
    pub max_batch_bytes: usize,
    pub prepare_us: u64,
    pub writer_us: u64,
    pub max_writer_us: u64,
}

#[derive(Default)]
struct Work {
    workers: workers::Counts,
    mirror: Option<Box<mirror::Progress>>,
    scrub: Option<Box<scrub::Progress>>,
    frames: frames::Progress,
    movement: Movement,
    transfer: Transfers,
    selective_scans: u64,
    selective_scan_bytes: u64,
    text_batches: u64,
    time_batches: u64,
    text_transactions: u64,
    time_transactions: u64,
    decoded_bytes: u64,
    max_batch_transactions: usize,
    max_batch_bytes: usize,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

pub(super) struct Maintenance {
    compact: bool,
    packing: FramePacking,
    recent: Option<Mutex<demand::Recent>>,
    options: MaintenanceOptions,
    partition: Option<PartitionOptions>,
    tier: Option<TierOptions>,
    observe_demand: bool,
    #[cfg(test)]
    pub(super) handoff: Option<Arc<handoff_lab::Probe>>,
    work: Mutex<Work>,
    wakeup: Condvar,
}

impl Maintenance {
    pub(super) fn set_packing(&mut self, mode: FramePacking) -> io::Result<()> {
        if mode != FramePacking::Off && !self.compact {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "frame packing requires compact sealing",
            ));
        }
        self.packing = mode;
        self.recent = (mode == FramePacking::Adaptive).then(Mutex::default);
        Ok(())
    }

    pub(super) fn enable_compaction(&mut self) -> io::Result<()> {
        if self.partition.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "compact frames require partitioning",
            ));
        }
        self.compact = true;
        Ok(())
    }

    pub fn new(
        options: MaintenanceOptions,
        partition: Option<PartitionOptions>,
        tier: Option<TierOptions>,
        store: &Store,
    ) -> Result<Self> {
        let observe_demand =
            options.mode == MaintenanceMode::Auto && store.text_progress()?.is_none();
        Ok(Self {
            compact: false,
            packing: FramePacking::Off,
            recent: None,
            options,
            partition,
            tier,
            observe_demand,
            #[cfg(test)]
            handoff: None,
            work: Mutex::new(Work {
                mirror: mirror::Progress::new(store)?,
                frames: frames::Progress::new(store)?,
                transfer: Transfers::new(store)?,
                movement: if partition.is_some() {
                    Movement::at(store.partitions()?)
                } else {
                    Movement::default()
                },
                ..Work::default()
            }),
            wakeup: Condvar::new(),
        })
    }

    fn counters(&self) -> MutexGuard<'_, Work> {
        self.work.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn wake(&self) {
        // Pair the stop flag with the sleeper's predicate check.
        let _guard = self.counters();
        self.wakeup.notify_all();
    }

    pub fn observe(&self, options: &SearchOptions, page: &SearchPage) {
        if !self.observe_demand
            || options.scan
            || options.after.is_some()
            || page.path != SearchPath::Scan
            || page.cut.sequence < 8
            || page.documents < 4
            || page.total_hits as u64 > page.cut.sequence / 8
            || page.total_hits as u64 > page.documents / 4
            || !matches!(
                options.selector,
                SearchSelector::All | SearchSelector::One(Selector::Latest | Selector::Oldest)
            )
        {
            return;
        }
        let mut work = self.counters();
        if work.selective_scans < TRIGGER {
            work.selective_scans += 1;
            work.selective_scan_bytes += page.decoded_bytes as u64;
            if work.selective_scans == TRIGGER {
                self.wakeup.notify_one();
            }
        }
    }

    // Called with the publication owner held, so both coverages describe one head.
    pub fn status(&self, store: &Store) -> Result<MaintenanceStatus> {
        let info = store.info()?;
        let text = store.text_progress()?;
        let time = store.time_progress()?;
        let w = self.counters();
        let enabled = self.options.mode != MaintenanceMode::Off;
        let create = self.options.mode == MaintenanceMode::Eager || w.selective_scans >= TRIGGER;
        Ok(MaintenanceStatus {
            store_id: info.store_id,
            options: self.options,
            head: info.head,
            text,
            time,
            text_pending: enabled && text.map_or(create, |p| !p.complete),
            time_pending: enabled && time.is_none_or(|p| !p.complete),
            selective_scans: w.selective_scans,
            selective_scan_bytes: w.selective_scan_bytes,
            text_batches: w.text_batches,
            time_batches: w.time_batches,
            text_transactions: w.text_transactions,
            time_transactions: w.time_transactions,
            decoded_bytes: w.decoded_bytes,
            max_batch_transactions: w.max_batch_transactions,
            max_batch_bytes: w.max_batch_bytes,
            prepare_us: w.prepare_us,
            writer_us: w.writer_us,
            max_writer_us: w.max_writer_us,
        })
    }
}

enum Batch {
    Text(TextBatch),
    Time(TimeBatch),
}

impl Batch {
    fn install(self, store: &mut Store, lane: &Maintenance, prepare_us: u64) -> Result<()> {
        let started = Instant::now();
        let (text, rows, bytes) = match self {
            Self::Text(batch) => {
                let size = (true, batch.transactions(), batch.decoded_bytes);
                batch.install(store)?;
                size
            }
            Self::Time(batch) => {
                let size = (false, batch.transactions(), batch.decoded_bytes);
                batch.install(store)?;
                size
            }
        };
        let writer_us = micros(started);
        let mut w = lane.counters();
        if text {
            w.text_batches += 1;
            w.text_transactions += rows as u64;
        } else {
            w.time_batches += 1;
            w.time_transactions += rows as u64;
        }
        w.decoded_bytes = w.decoded_bytes.saturating_add(bytes as u64);
        w.max_batch_bytes = w.max_batch_bytes.max(bytes);
        w.max_batch_transactions = w.max_batch_transactions.max(rows);
        w.prepare_us = w.prepare_us.saturating_add(prepare_us);
        w.writer_us = w.writer_us.saturating_add(writer_us);
        w.max_writer_us = w.max_writer_us.max(writer_us);
        Ok(())
    }
}

fn micros(start: Instant) -> u64 {
    u64::try_from(start.elapsed().as_micros()).unwrap_or(u64::MAX)
}

pub(super) fn start(db: &Arc<Database>) -> io::Result<Option<JoinHandle<Result<()>>>> {
    let protection = {
        let w = db.maintenance.counters();
        w.mirror.is_some() || w.scrub.is_some()
    };
    if db.maintenance.options.mode == MaintenanceMode::Off
        && db.maintenance.partition.is_none()
        && db.maintenance.tier.is_none_or(|p| p.paused)
        && !protection
    {
        return Ok(None);
    }
    let db = db.clone();
    thread::Builder::new()
        .name("qoredb-maintenance".into())
        .spawn(move || {
            let result = run(&db);
            if result.is_err() {
                db.stop();
            }
            result
        })
        .map(Some)
}

enum Task {
    Scrub(u64),
    Index { time: bool },
    Move(PartitionOptions),
    Transfer(TierOptions),
    Mirror(crate::MirrorOptions),
}

fn next_task(
    db: &Database,
    index_due: Instant,
    move_due: Instant,
    transfer_due: Instant,
    mirror_due: Instant,
    prefer_time: bool,
) -> Result<Option<Task>> {
    let lane = &db.maintenance;
    let status = if lane.options.mode == MaintenanceMode::Off {
        None
    } else {
        Some(lane.status(&*db.writer()?)?)
    };
    let mut w = lane.counters();
    while !db.stopping() {
        let index = status.filter(|s| {
            s.time_pending || s.text_pending || (s.text.is_none() && w.selective_scans >= TRIGGER)
        });
        let movement = lane.partition.filter(|p| w.movement.pending(*p));
        let transfer = lane
            .tier
            .filter(|p| !p.paused && (w.transfer.backlog > 0 || w.frames.backlog > 0));
        let tasks = [
            index.map(|s| {
                (
                    index_due,
                    Task::Index {
                        time: s.time_pending && (prefer_time || !s.text_pending),
                    },
                )
            }),
            movement.map(|p| (move_due, Task::Move(p))),
            transfer.map(|p| (transfer_due, Task::Transfer(p))),
            w.mirror
                .as_ref()
                .and_then(|progress| progress.ready())
                .map(|p| (mirror_due, Task::Mirror(p))),
            w.scrub
                .as_ref()
                .filter(|_| w.frames.backlog == 0 || lane.tier.is_some_and(|p| p.paused))
                .and_then(|p| p.due())
                .map(|interval| (mirror_due, Task::Scrub(interval))),
        ];
        let Some((due, task)) = tasks.into_iter().flatten().min_by_key(|t| t.0) else {
            w = lane.wakeup.wait(w).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        let wait = due.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Ok(Some(task));
        }
        w = lane
            .wakeup
            .wait_timeout(w, wait)
            .unwrap_or_else(|e| e.into_inner())
            .0;
    }
    Ok(None)
}

fn publish_batch(db: &Database, batch: Batch, started: Instant) -> Result<bool> {
    #[cfg(test)]
    if let Some(probe) = &db.maintenance.handoff {
        return probe.publish(db, batch, started);
    }
    let elapsed = micros(started);
    let mut writer = db.writer()?;
    if db.stopping() {
        return Ok(false);
    }
    batch.install(&mut writer, &db.maintenance, elapsed)?;
    Ok(true)
}

fn run(db: &Database) -> Result<()> {
    let lane = &db.maintenance;
    let options = lane.options;
    let limits = PageLimits {
        rows: options.rows,
        examined: options.rows,
        bytes: MAX_FRAME_BYTES,
    };
    let mut prefer_time = true;
    let mut index_due = Instant::now();
    let mut move_due = index_due;
    let mut transfer_due = index_due;
    let mut mirror_due = index_due;
    while let Some(task) = next_task(
        db,
        index_due,
        move_due,
        transfer_due,
        mirror_due,
        prefer_time,
    )? {
        let time = match task {
            Task::Move(p) => {
                lane.move_range(db, p)?;
                move_due = Instant::now() + Duration::from_millis(p.interval_ms);
                continue;
            }
            Task::Transfer(p) => {
                lane.transfer(db)?;
                transfer_due = Instant::now() + Duration::from_millis(p.interval_ms);
                continue;
            }
            Task::Mirror(p) => {
                lane.protect(&db.reader)?;
                mirror_due = Instant::now() + Duration::from_millis(p.interval_ms);
                continue;
            }
            Task::Scrub(interval) => {
                lane.scrub_turn(&db.reader)?;
                mirror_due = Instant::now() + Duration::from_millis(interval);
                continue;
            }
            Task::Index { time } => time,
        };
        let started = Instant::now();
        let batch = if time {
            TimeBatch::prepare(&db.reader, limits)?.map(Batch::Time)
        } else {
            TextBatch::prepare(&db.reader, limits)?.map(Batch::Text)
        };
        let Some(batch) = batch else {
            continue;
        };
        if !publish_batch(db, batch, started)? {
            break;
        }
        prefer_time = !time;
        index_due = Instant::now() + Duration::from_millis(options.interval_ms);
    }
    Ok(())
}
