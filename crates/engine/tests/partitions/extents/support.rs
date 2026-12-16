//! Fixtures for immutable per-slot coded extents on the real service.
//!
//! Every scenario compares two private copies of the same closed seed: the
//! conventional control keeps one individual coded file per range, and the
//! extent binding keeps one concatenated `.qex` file per populated slot. Real
//! bytes, names and offsets are checked against that control, never against an
//! assumed populated slot.
#[path = "support/physical.rs"]
mod physical;
#[path = "support/sizes.rs"]
mod sizes;
pub(crate) use physical::*;
pub(crate) use sizes::*;

pub(crate) use crate::support::*;
use qoredb::service::{CodeScrubStatus, CodeWorkerStatus, ScrubPhase, TierOptions, TierReadStatus};
use qoredb::{BranchCut, CodeExtentStatus, CodePlacement, StoreId, TierReadMode, VersionId};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

/// Recorded positions in one sealed range.
pub(crate) const ROWS: usize = 4;
pub(crate) const SLOTS: usize = 8;
pub(crate) const GROUPS: usize = 4;
const EXTENT_TAG: &[u8] = b"QoreDB/extent/v1";

pub(crate) fn member(root: &Path, slot: usize) -> PathBuf {
    root.join(format!("code/slot-{slot}"))
}

pub(crate) fn slots(root: &Path) {
    for slot in 0..SLOTS {
        fs::create_dir_all(member(root, slot)).unwrap();
    }
}

pub(crate) fn group_slots(group: u8) -> [usize; 2] {
    let first = 2 * group as usize;
    [first, first + 1]
}

/// The shared workload, closed, with eight real slot directories.
pub(crate) fn sample(positions: usize) -> tempfile::TempDir {
    let dir = temp();
    seed(&dir.path().join("db"), positions);
    slots(dir.path());
    dir
}

/// One position of the ramp seed. Bodies grow per sealed range, so the sealed
/// range lengths are strictly increasing and replay in seal order.
pub(crate) fn ramp_put(index: usize) -> Mutation {
    let mut noise = 0x9e37_79b9_7f4a_7c15u64 ^ index as u64;
    let mut body = String::new();
    for _ in 0..700 + 700 * (index / ROWS) {
        noise = noise
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        body.push(char::from(b'!' + (noise >> 33) as u8 % 90));
    }
    put(&entity(index), &body, index as i64)
}

pub(crate) fn ramp(positions: usize) -> tempfile::TempDir {
    let dir = temp();
    let mut store = Store::create(dir.path().join("db"), StoreOptions::default()).unwrap();
    for index in 0..positions {
        let receipt = store
            .commit(&request(&format!("w{index}"), ramp_put(index)))
            .unwrap();
        assert_eq!(receipt.sequence, index as u64 + 1);
    }
    drop(store);
    slots(dir.path());
    dir
}

/// One private copy of the closed seed, with no tier attached yet.
pub(crate) fn copy(root: &Path) -> tempfile::TempDir {
    let dir = temp();
    fs::create_dir(dir.path().join("db")).unwrap();
    for entry in fs::read_dir(root.join("db")).unwrap() {
        let entry = entry.unwrap();
        fs::copy(entry.path(), dir.path().join("db").join(entry.file_name())).unwrap();
    }
    slots(dir.path());
    dir
}

#[derive(Clone, Copy)]
pub(crate) enum Scrub {
    Serial(u64),
    Parallel {
        interval_ms: u64,
        batch: usize,
        lanes: usize,
    },
}

/// One real service bind.
#[derive(Clone, Copy)]
pub(crate) struct Plan {
    pub(crate) mode: Option<CodePlacement>,
    pub(crate) width: Option<usize>,
    pub(crate) reads: TierReadMode,
    pub(crate) partition: bool,
    pub(crate) paused: bool,
    pub(crate) interval_ms: u64,
    pub(crate) scrub: Option<Scrub>,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            mode: None,
            width: None,
            reads: TierReadMode::Whole,
            partition: true,
            paused: false,
            interval_ms: 1,
            scrub: None,
        }
    }
}

impl Plan {
    /// The conventional control: one coded file per range, same placement.
    pub(crate) fn coded() -> Self {
        Self {
            mode: Some(CodePlacement::Window),
            ..Self::default()
        }
    }

    pub(crate) fn extents(width: usize) -> Self {
        Self {
            width: Some(width),
            ..Self::coded()
        }
    }

    pub(crate) fn reads(mut self, reads: TierReadMode) -> Self {
        self.reads = reads;
        self
    }

    pub(crate) fn serial_scrub(mut self, interval_ms: u64) -> Self {
        self.scrub = Some(Scrub::Serial(interval_ms));
        self
    }

    pub(crate) fn scrub_parallel(mut self, interval_ms: u64, batch: usize, lanes: usize) -> Self {
        self.scrub = Some(Scrub::Parallel {
            interval_ms,
            batch,
            lanes,
        });
        self
    }

    /// Seal local ranges but transfer none of them.
    pub(crate) fn seal_only(mut self) -> Self {
        self.partition = true;
        self.paused = true;
        self
    }

    /// Serve only: no sealer, paused transfers.
    pub(crate) fn serve(mut self) -> Self {
        self.partition = false;
        self.paused = true;
        self
    }
}

/// Open the coded store offline, optionally fixing placement and extent width.
pub(crate) fn open(
    root: &Path,
    mode: Option<CodePlacement>,
    width: Option<usize>,
) -> qoredb::Result<Store> {
    let store = Store::open_code(root.join("db"), StoreOptions::default(), &root.join("code"))?;
    let store = match mode {
        Some(mode) => store.with_code_placement(mode)?,
        None => store,
    };
    match width {
        Some(width) => store.with_code_extents(width),
        None => Ok(store),
    }
}

pub(crate) fn bind(root: &Path, plan: Plan) -> io::Result<Running> {
    let socket = root.join("db.sock");
    let store = open(root, plan.mode, plan.width)
        .map_err(|error| io::Error::other(error.to_string()))?
        .with_tier_reads(plan.reads)
        .map_err(|error| io::Error::other(error.to_string()))?;
    let server = Server::bind_with_tier(
        store,
        &socket,
        ServerOptions::default(),
        8,
        MaintenanceOptions::default(),
        plan.partition.then_some(PartitionOptions {
            rows: ROWS,
            hot_rows: 0,
            interval_ms: 1,
        }),
        TierOptions {
            interval_ms: plan.interval_ms,
            paused: plan.paused,
        },
    )?;
    let server = match plan.scrub {
        None => server,
        Some(Scrub::Serial(interval_ms)) => server.with_code_scrub(interval_ms)?,
        Some(Scrub::Parallel {
            interval_ms,
            batch,
            lanes,
        }) => server.with_code_scrub_parallel(interval_ms, batch, lanes)?,
    };
    Ok(Running::spawn(server, &socket))
}

pub(crate) fn ready(c: &mut Client, through: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_code().unwrap();
        if state.external_through == through {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "coded sealing stalled at {} with head {}",
            state.external_through,
            state.head
        );
        thread::sleep(Duration::from_millis(4));
    }
}

pub(crate) fn wait_ranges(c: &mut Client, ranges: u64) -> CodeExtentStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.code_extents().unwrap();
        if state.external_ranges >= ranges {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "extents stalled at {} ranges over a {} prefix",
            state.external_ranges,
            state.external_through
        );
        thread::sleep(Duration::from_millis(4));
    }
}

pub(crate) fn wait_sealed(c: &mut Client, through: u64) {
    let deadline = Instant::now() + WAIT;
    loop {
        let status = c.partitions().unwrap();
        if !status.pending && status.info.through == through {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "local sealing stalled at {} of {through}",
            status.info.through
        );
        thread::sleep(Duration::from_millis(4));
    }
}

pub(crate) fn proofs(c: &mut Client, sealed: u64, ranges: u64) -> TierReadStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.tier_reads().unwrap();
        if state.info.external_through == sealed && state.info.through == sealed {
            assert_eq!(state.info.ranges, ranges, "proofs cover every range");
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "frame proof build stalled at {}/{} over {sealed}",
            state.info.through,
            state.info.ranges
        );
        thread::sleep(Duration::from_millis(4));
    }
}

pub(crate) fn workers(c: &mut Client) -> CodeWorkerStatus {
    c.code_workers().unwrap()
}

pub(crate) fn wait_workers(
    c: &mut Client,
    mut done: impl FnMut(&CodeWorkerStatus) -> bool,
) -> CodeWorkerStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.code_workers().unwrap();
        if done(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "workers stalled: transfers {} turns {} units {} batches {}/{} lanes {}",
            state.transfers,
            state.turns,
            state.units,
            state.max_batch_units,
            state.scrub_batch,
            state.max_live_lanes
        );
        thread::sleep(Duration::from_millis(5));
    }
}

fn phase_name(phase: &ScrubPhase) -> &'static str {
    match phase {
        ScrubPhase::Disabled => "disabled",
        ScrubPhase::Idle => "idle",
        ScrubPhase::Scanning => "scanning",
        ScrubPhase::Waiting => "waiting",
        ScrubPhase::Returning => "returning",
        ScrubPhase::Complete => "complete",
    }
}

pub(crate) fn wait_scrub(
    c: &mut Client,
    what: &str,
    mut done: impl FnMut(&CodeScrubStatus) -> bool,
) -> CodeScrubStatus {
    let deadline = Instant::now() + WAIT;
    loop {
        let state = c.code_scrub().unwrap();
        if done(&state) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "scrub did not reach {what}: phase {} verified {}/{} target {}/{} work {}",
            phase_name(&state.phase),
            state.verified_through,
            state.verified_ranges,
            state.target_through,
            state.target_ranges,
            state.work.scanned_ranges
        );
        thread::sleep(Duration::from_millis(5));
    }
}

pub(crate) fn wait_sweep(c: &mut Client, sealed: u64) -> CodeScrubStatus {
    wait_scrub(c, "a full sweep", |state| state.verified_through == sealed)
}

/// An intact binding: every piece checked, no loss, no write, no rejection.
pub(crate) fn assert_clean(state: &CodeScrubStatus, ranges: u64) {
    assert_eq!(state.held_group, None, "a healthy binding holds no group");
    assert!(
        matches!(
            state.phase,
            ScrubPhase::Idle | ScrubPhase::Scanning | ScrubPhase::Complete
        ),
        "a healthy binding is {}",
        phase_name(&state.phase)
    );
    assert!(state.passes >= 1, "no sweep has completed");
    assert!(state.work.scanned_ranges >= ranges);
    assert!(state.work.pair_checks > 0, "no pair was checked");
    assert_eq!(state.work.pair_rejections, 0);
    assert!(state.work.shard_bytes > 0);
    assert!(state.work.record_bytes > 0);
    assert!(state.work.route_bytes > 0);
    assert!(state.work.work_us > 0);
    assert!(state.work.max_work_us <= state.work.work_us);
    assert_eq!(state.work.members.len(), SLOTS);
    for (slot, work) in state.work.members.iter().enumerate() {
        assert_eq!(
            (work.missing, work.damaged, work.created, work.repaired),
            (0, 0, 0, 0),
            "slot {slot} lost or rewrote a piece"
        );
        assert_eq!(work.written_bytes, 0, "slot {slot} was rewritten");
    }
}
