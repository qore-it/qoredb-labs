//! Bounded sync-load sidecar and writer thread.
//!
//! Both arms prepare the same 64 MiB sidecar outside the measured window and
//! sync it before the window epoch. The `on` arm overwrites 256 KiB blocks in a
//! fixed ring from one separate thread, one offered start per 8 ms on absolute
//! slots, skipping slots missed by more than one interval. The `off` arm starts
//! no writer and reports zero actual activity while retaining prep identity.

use std::fs::File;
use std::io::{Seek, SeekFrom, Write};
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use qoredb::StoreId;
use serde_json::{Value, json};

use super::workspace::Workspace;
use super::{
    Result, SYNC_LOAD_FILE_BYTES, SYNC_LOAD_INTERVAL_US, SYNC_LOAD_MAX_OFFERS, SYNC_LOAD_OP_BYTES,
    duration_ns, unix_ns,
};

#[cfg(test)]
mod fd_tests;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LoadArm {
    Off,
    On,
}

impl LoadArm {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::On => "on",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct LoadPlan {
    pub horizon_ns: u64,
    pub interval_ns: u64,
    pub op_bytes: u64,
    pub file_bytes: u64,
    pub blocks: u64,
    pub max_offers: u64,
    pub planned_offers: u64,
    pub planned_bytes: u64,
}

impl LoadPlan {
    pub fn for_window(horizon_ns: u64) -> Self {
        let interval_ns = SYNC_LOAD_INTERVAL_US * 1_000;
        let planned_offers = (horizon_ns / interval_ns).min(SYNC_LOAD_MAX_OFFERS);
        let op_bytes = SYNC_LOAD_OP_BYTES;
        let file_bytes = SYNC_LOAD_FILE_BYTES;
        Self {
            horizon_ns,
            interval_ns,
            op_bytes,
            file_bytes,
            blocks: file_bytes / op_bytes,
            max_offers: SYNC_LOAD_MAX_OFFERS,
            planned_offers,
            planned_bytes: planned_offers.saturating_mul(op_bytes),
        }
    }
}

#[derive(Clone, Debug)]
pub struct InitReport {
    pub file_bytes: u64,
    pub op_bytes: u64,
    pub blocks: u64,
    pub wall_ns: u64,
    pub sync_ns: u64,
    pub prepared_unix_ns: Option<u64>,
    pub file_dev: u64,
    pub file_ino: u64,
}

pub struct LoadReport {
    pub enabled: bool,
    pub thread: bool,
    pub admission: &'static str,
    pub plan: LoadPlan,
    pub path: PathBuf,
    pub init: InitReport,
    pub store_id: StoreId,
    pub started: u64,
    pub started_in_window: u64,
    pub completed_before_window: u64,
    pub completed_after_window: u64,
    pub skipped: u64,
    pub lost: u64,
    pub failed: u64,
    pub start_first_ns: Option<u64>,
    pub start_last_ns: Option<u64>,
    pub write_ns_total: u64,
    pub write_ns_max: u64,
    pub sync_ns_total: u64,
    pub sync_ns_max: u64,
    pub sync_ns_min: Option<u64>,
    pub stop_reason: &'static str,
    pub stop_ns: Option<u64>,
    pub failure: Option<String>,
}

impl LoadReport {
    pub fn off(plan: LoadPlan, path: PathBuf, init: InitReport, store_id: StoreId) -> Self {
        Self {
            enabled: false,
            thread: false,
            admission: "disabled",
            plan,
            path,
            init,
            store_id,
            started: 0,
            started_in_window: 0,
            completed_before_window: 0,
            completed_after_window: 0,
            skipped: 0,
            lost: 0,
            failed: 0,
            start_first_ns: None,
            start_last_ns: None,
            write_ns_total: 0,
            write_ns_max: 0,
            sync_ns_total: 0,
            sync_ns_max: 0,
            sync_ns_min: None,
            stop_reason: "disabled",
            stop_ns: None,
            failure: None,
        }
    }

    pub fn accounting_ok(&self) -> bool {
        if !self.enabled {
            return self.started == 0
                && self.completed_before_window == 0
                && self.completed_after_window == 0
                && self.skipped == 0
                && self.lost == 0
                && self.failed == 0;
        }
        self.started
            .saturating_add(self.skipped)
            .saturating_add(self.lost)
            == self.plan.planned_offers
            && self
                .completed_before_window
                .saturating_add(self.completed_after_window)
                .saturating_add(self.failed)
                == self.started
    }

    pub fn ok(&self) -> bool {
        self.failure.is_none() && self.accounting_ok()
    }

    pub fn completed_in_window_bytes(&self) -> u64 {
        self.completed_before_window
            .saturating_mul(self.plan.op_bytes)
    }

    pub fn json(&self) -> Value {
        json!({
            "file": self.path.display().to_string(),
            "prepared_file_bytes": self.init.file_bytes,
            "op_bytes": self.plan.op_bytes,
            "interval_us": self.plan.interval_ns / 1_000,
            "planned": self.plan.planned_offers,
            "started_in_window": self.started_in_window,
            "completed_in_window": self.completed_before_window,
            "completion_receipt_cutoff": "nominal_offer_horizon",
            "completed_payload_bytes": self.completed_in_window_bytes(),
            "error": self.failure,
            "failure": self.failure,
            "enabled": self.enabled,
            "thread": self.thread,
            "admission": self.admission,
            "arm": if self.enabled { "on" } else { "off" },
            "plan": {
                "horizon_ns": self.plan.horizon_ns,
                "interval_us": self.plan.interval_ns / 1_000,
                "planned": self.plan.planned_offers,
                "planned_bytes": self.plan.planned_bytes,
                "max_offers": self.plan.max_offers,
                "op_bytes": self.plan.op_bytes,
                "file_bytes": self.plan.file_bytes,
                "blocks": self.plan.blocks,
            },
            "initialization": {
                "outside_window": true,
                "prepared_before_window": true,
                "file_bytes": self.init.file_bytes,
                "op_bytes": self.init.op_bytes,
                "blocks": self.init.blocks,
                "wall_ns": self.init.wall_ns,
                "sync_ns": self.init.sync_ns,
                "prepared_unix_ns": self.init.prepared_unix_ns,
            },
            "started": self.started,
            "started_bytes": self.started.saturating_mul(self.plan.op_bytes),
            "completed_before_window": self.completed_before_window,
            "completed_before_window_bytes": self.completed_in_window_bytes(),
            "completed_after_window": self.completed_after_window,
            "completed_after_window_bytes": self
                .completed_after_window
                .saturating_mul(self.plan.op_bytes),
            "skipped": self.skipped,
            "lost": self.lost,
            "failed": self.failed,
            "start_first_ns": self.start_first_ns,
            "start_last_ns": self.start_last_ns,
            "write_ns": {
                "count": self.started.saturating_sub(self.failed),
                "total": self.write_ns_total,
                "max": self.write_ns_max,
            },
            "sync_ns": {
                "count": self
                    .completed_before_window
                    .saturating_add(self.completed_after_window),
                "total": self.sync_ns_total,
                "max": self.sync_ns_max,
                "min": self.sync_ns_min,
            },
            "stop_reason": self.stop_reason,
            "stop_ns": self.stop_ns,
            "accounting_ok": self.accounting_ok(),
            "control_identity": {
                "path": self.path.display().to_string(),
                "file_dev": self.init.file_dev,
                "file_ino": self.init.file_ino,
                "store_id": self.store_id.to_string(),
                "shared_host": true,
                "dedicated_device": false,
                "raw_device_access": false,
            },
        })
    }
}

pub fn prepare(
    workspace: &mut Workspace,
    name: &str,
    plan: LoadPlan,
) -> Result<(PathBuf, File, InitReport)> {
    let (path, mut file) = workspace.create_sidecar(name)?;
    let started = Instant::now();
    let mut buffer = vec![0u8; plan.op_bytes as usize];
    for block in 0..plan.blocks {
        buffer.fill((block % 251) as u8);
        file.write_all(&buffer)
            .map_err(|error| format!("initialize sidecar block {block}: {error}"))?;
    }
    let sync_started = Instant::now();
    file.sync_data()
        .map_err(|error| format!("sync sidecar: {error}"))?;
    let sync_ns = duration_ns(sync_started.elapsed());
    let wall_ns = duration_ns(started.elapsed());
    let prepared_unix_ns = unix_ns();
    let meta = file
        .metadata()
        .map_err(|error| format!("sidecar metadata: {error}"))?;
    let init = InitReport {
        file_bytes: plan.file_bytes,
        op_bytes: plan.op_bytes,
        blocks: plan.blocks,
        wall_ns,
        sync_ns,
        prepared_unix_ns,
        file_dev: meta.dev(),
        file_ino: meta.ino(),
    };
    Ok((path, file, init))
}

pub struct RunningLoad {
    stop: Arc<AtomicBool>,
    handle: JoinHandle<LoadReport>,
    plan: LoadPlan,
    path: PathBuf,
    init: InitReport,
    store_id: StoreId,
}

impl RunningLoad {
    pub fn start(
        path: PathBuf,
        file: File,
        plan: LoadPlan,
        epoch: Instant,
        init: InitReport,
        store_id: StoreId,
    ) -> Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let thread_path = path.clone();
        let thread_init = init.clone();
        let handle = thread::Builder::new()
            .name("qoredb-sync-load".into())
            .spawn(move || {
                writer_loop(
                    thread_path,
                    file,
                    plan,
                    epoch,
                    thread_init,
                    store_id,
                    thread_stop,
                )
            })
            .map_err(|error| format!("spawn sync-load writer: {error}"))?;
        Ok(Self {
            stop,
            handle,
            plan,
            path,
            init,
            store_id,
        })
    }

    /// Stops admission and joins, allowing one in-flight write/sync to finish.
    pub fn stop(self) -> LoadReport {
        self.stop.store(true, Ordering::Release);
        match self.handle.join() {
            Ok(report) => report,
            Err(_) => {
                let mut report = LoadReport::off(self.plan, self.path, self.init, self.store_id);
                report.enabled = true;
                report.thread = true;
                report.admission = "slots";
                report.lost = self.plan.planned_offers;
                report.failure = Some("sync-load writer thread panicked".into());
                report.stop_reason = "failure";
                report
            }
        }
    }
}

fn writer_loop(
    path: PathBuf,
    mut file: File,
    plan: LoadPlan,
    epoch: Instant,
    init: InitReport,
    store_id: StoreId,
    stop: Arc<AtomicBool>,
) -> LoadReport {
    let mut report = LoadReport::off(plan, path.clone(), init, store_id);
    report.enabled = true;
    report.thread = true;
    report.admission = "slots";
    report.stop_reason = "horizon";
    let mut buffer = vec![0u8; plan.op_bytes as usize];
    let period = Duration::from_nanos(plan.interval_ns);
    let horizon_at = epoch + Duration::from_nanos(plan.horizon_ns);
    let mut slot = 0u64;
    while slot < plan.planned_offers {
        if stop.load(Ordering::Acquire) {
            report.stop_reason = "foreground_terminal";
            report.stop_ns = Some(duration_ns(Instant::now().saturating_duration_since(epoch)));
            break;
        }
        let due = epoch + period * slot as u32;
        if due >= horizon_at {
            break;
        }
        let now = Instant::now();
        if now < due {
            let wait = due
                .saturating_duration_since(now)
                .min(Duration::from_millis(1));
            thread::sleep(wait);
            continue;
        }
        if now >= due + period {
            report.skipped = report.skipped.saturating_add(1);
            slot = slot.saturating_add(1);
            continue;
        }
        if now >= horizon_at {
            break;
        }
        let start_ns = duration_ns(now.saturating_duration_since(epoch));
        report.started = report.started.saturating_add(1);
        report.started_in_window = report.started_in_window.saturating_add(1);
        report.start_first_ns.get_or_insert(start_ns);
        report.start_last_ns = Some(start_ns);
        buffer.fill((slot % 251) as u8);
        let offset = (slot % plan.blocks).saturating_mul(plan.op_bytes);
        if let Err(error) = file.seek(SeekFrom::Start(offset)) {
            report.failed = report.failed.saturating_add(1);
            report.failure = Some(format!("seek sidecar: {error}"));
            report.stop_reason = "failure";
            break;
        }
        let write_started = Instant::now();
        if let Err(error) = file.write_all(&buffer) {
            report.failed = report.failed.saturating_add(1);
            report.failure = Some(format!("write sidecar: {error}"));
            report.stop_reason = "failure";
            break;
        }
        let write_ns = duration_ns(write_started.elapsed());
        report.write_ns_total = report.write_ns_total.saturating_add(write_ns);
        report.write_ns_max = report.write_ns_max.max(write_ns);
        let sync_started = Instant::now();
        if let Err(error) = file.sync_data() {
            report.failed = report.failed.saturating_add(1);
            report.failure = Some(format!("sync sidecar: {error}"));
            report.stop_reason = "failure";
            break;
        }
        let sync_ns = duration_ns(sync_started.elapsed());
        report.sync_ns_total = report.sync_ns_total.saturating_add(sync_ns);
        report.sync_ns_max = report.sync_ns_max.max(sync_ns);
        report.sync_ns_min = Some(report.sync_ns_min.map_or(sync_ns, |min| min.min(sync_ns)));
        let completed_ns = duration_ns(Instant::now().saturating_duration_since(epoch));
        if completed_ns <= plan.horizon_ns {
            report.completed_before_window = report.completed_before_window.saturating_add(1);
        } else {
            report.completed_after_window = report.completed_after_window.saturating_add(1);
        }
        slot = slot.saturating_add(1);
    }
    report.lost = plan
        .planned_offers
        .saturating_sub(report.started)
        .saturating_sub(report.skipped);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn init() -> InitReport {
        InitReport {
            file_bytes: SYNC_LOAD_FILE_BYTES,
            op_bytes: SYNC_LOAD_OP_BYTES,
            blocks: SYNC_LOAD_FILE_BYTES / SYNC_LOAD_OP_BYTES,
            wall_ns: 1,
            sync_ns: 1,
            prepared_unix_ns: Some(1),
            file_dev: 1,
            file_ino: 2,
        }
    }

    #[test]
    fn plan_is_floor_and_capped() {
        let short = LoadPlan::for_window(40_000_000);
        assert_eq!(short.planned_offers, 5);
        assert_eq!(short.planned_bytes, 5 * SYNC_LOAD_OP_BYTES);
        let long = LoadPlan::for_window(60 * 60 * 1_000_000_000);
        assert_eq!(long.planned_offers, SYNC_LOAD_MAX_OFFERS);
        assert_eq!(long.planned_bytes, 512 * 1024 * 1024);
        assert_eq!(long.blocks, 256);
    }

    #[test]
    fn off_report_has_canonical_keys_and_zero_activity() {
        let plan = LoadPlan::for_window(40_000_000);
        let report = LoadReport::off(
            plan,
            PathBuf::from("/tmp/sidecar.bin"),
            init(),
            StoreId([1; 16]),
        );
        let value = report.json();
        assert_eq!(value["prepared_file_bytes"], 64 * 1024 * 1024);
        assert_eq!(value["op_bytes"], 262_144);
        assert_eq!(value["interval_us"], 8_000);
        assert_eq!(value["planned"], 5);
        assert_eq!(value["started_in_window"], 0);
        assert_eq!(value["completed_in_window"], 0);
        assert_eq!(value["completed_payload_bytes"], 0);
        assert!(value["error"].is_null());
        assert!(report.accounting_ok());
        assert!(report.ok());
    }
}
