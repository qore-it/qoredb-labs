//! The one recorded observation of the grouped extents, the automatic index of
//! every grouped range and the batched parallel scrub, all on the shared v20
//! sixteen-range fixture.
use super::charge::{self, Sheet, Sweep};
use super::report::{Layout, Workers};
use super::{
    BATCH, CONFLICTS, EMPTIED, HELD, INDEX_BYTES, INTERVAL_MS, LANES, MALFORMED, MARKER_BYTES,
    REFERENCE_BYTES, REFUSALS, WIDTH, ensure, invalid,
};
use crate::check_store::placement::{self, Object, RANGES};
use crate::check_store::scrub::{Phase, Status, Work};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The points answered while the grouped binding, its degraded copy and the
/// restored copy keep serving.
pub(crate) const ANSWERS: u64 = 4 * RANGES;
/// How many times the extent layout is read: live, offline, inherited and
/// after a restore.
pub(crate) const STATUSES: u64 = 4;

/// One bounded observation of the grouped extents.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    /// The sealed fixture's lengths and digests, in zero-based range order.
    pub objects: Vec<Object>,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    /// The grouped width, the ranges per extent and the resulting physical set.
    pub width: u64,
    pub counts: Vec<u64>,
    pub files: u64,
    pub coded_bytes: u64,
    pub marker_bytes: u64,
    pub reference_bytes: u64,
    pub record_bytes: u64,
    /// The legacy coded control: no grouping and no extent marker.
    pub legacy: Layout,
    pub legacy_workers: Workers,
    /// The grouped binding, its offline `status --extent-layout` projection,
    /// the width a rebind inherits and the copy a backup and restore keeps.
    pub layout: Layout,
    pub layout_workers: Workers,
    pub offline: Layout,
    pub restarted: Layout,
    pub restarted_workers: Workers,
    pub restored: Layout,
    pub healthy: Status,
    pub repaired: Status,
    pub repaired_extent: u64,
    pub repaired_slot: u8,
    pub held: Status,
    pub emptied_group: u8,
    pub complete: Status,
    pub degraded_mask: u8,
    pub parallel: Status,
    pub parallel_workers: Workers,
    pub names: u64,
    pub statuses: u64,
    pub answers: u64,
    pub degraded_answers: u64,
    pub restored_answers: u64,
    pub refusals: u64,
    pub conflicts: u64,
    pub malformed: u64,
}

fn shared(status: &Status, o: &Observation, label: &str) -> Result<(), GoalError> {
    status.bound(o.layout.store_id)?;
    status.check_cursors()?;
    status.check_phase()?;
    ensure(
        status.head == o.head
            && status.external_through == o.external_through
            && status.external_ranges == o.external_ranges
            && status.external_bytes == o.external_bytes,
        &format!("the {label} status names another prefix"),
    )
}

fn paced(status: &Status, label: &str) -> Result<(), GoalError> {
    ensure(
        status.interval_ms == Some(INTERVAL_MS),
        &format!("the {label} bind did not request the probe interval"),
    )
}

/// The exact charged work of one documented sweep shape.
fn agree(
    objects: &[Object],
    width: u64,
    sweep: Sweep,
    work: &Work,
    label: &str,
) -> Result<(), GoalError> {
    let expected = charge::charge(objects, width, sweep)?;
    let units = expected.scanned_ranges / RANGES * RANGES.div_ceil(width);
    ensure(
        work.max_work_us <= work.work_us
            && u128::from(work.work_us) <= u128::from(units) * u128::from(work.max_work_us),
        "extent service time is inconsistent with the physical unit count",
    )?;
    ensure(
        expected.agrees(work),
        &format!(
            "the {label} work disagrees with its independent charge ({})",
            expected.difference(work)
        ),
    )
}

pub(crate) fn layout(
    store: [u8; 16],
    head: u64,
    ranges: u64,
    bytes: u64,
    width: u64,
    sheet: &Sheet,
) -> Layout {
    Layout {
        store_id: store,
        head,
        external_through: ranges,
        external_ranges: ranges,
        external_bytes: bytes,
        width,
        durable: width != 0,
        extents: if width == 0 {
            0
        } else {
            sheet.counts.len() as u64
        },
        files: if width == 0 { 0 } else { sheet.files() },
        coded_bytes: if width == 0 { 0 } else { sheet.coded_bytes() },
        marker_bytes: if width == 0 { 0 } else { MARKER_BYTES },
        reference_bytes: if width == 0 {
            0
        } else {
            REFERENCE_BYTES * ranges
        },
    }
}

/// The worker billing of a bind that only installs transfers.
fn transferring(store: [u8; 16], head: u64, transfers: u64, ranges: u64, bytes: u64) -> Workers {
    Workers {
        store_id: store,
        head,
        transfers,
        max_transfer_ranges: ranges,
        max_transfer_bytes: bytes,
        scrub_batch: 0,
        scrub_lanes: 0,
        turns: 0,
        units: 0,
        max_batch_units: 0,
        max_live_lanes: 0,
        max_batch_bytes: 0,
        scrub_us: 0,
        max_scrub_us: 0,
    }
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the extent audit passed without its observation");
    };
    ensure(
        passed,
        "a failed extent audit still recorded a passing observation",
    )?;
    let store = o.layout.store_id;
    ensure(
        o.objects.len() as u64 == RANGES && o.objects == placement::seed::objects(store)?,
        "the sealed lengths or hashes do not replay",
    )?;
    let objects = &o.objects;
    let bytes: u64 = objects.iter().map(|object| object.length).sum();
    ensure(
        o.head == RANGES && o.external_through == RANGES && o.external_ranges == RANGES,
        "the recorded prefix is not the whole sealed fixture",
    )?;
    ensure(
        o.external_bytes == bytes,
        &format!("the recorded bytes {bytes} are not the sealed lengths"),
    )?;
    ensure(
        o.width == WIDTH,
        "the recorded grouped width is not the documented one",
    )?;
    let sheet = Sheet::derive(objects, o.width)?;
    ensure(
        o.counts == sheet.counts,
        &format!("the recorded extents are not {:?}", sheet.counts),
    )?;
    ensure(
        o.files == sheet.files() && o.coded_bytes == sheet.coded_bytes(),
        &format!(
            "the recorded {} files and {} bytes are not the derived {} and {}",
            o.files,
            o.coded_bytes,
            sheet.files(),
            sheet.coded_bytes()
        ),
    )?;
    ensure(
        o.marker_bytes == MARKER_BYTES
            && o.reference_bytes == REFERENCE_BYTES * RANGES
            && o.record_bytes == INDEX_BYTES * RANGES,
        "the recorded durable record sizes disagree",
    )?;
    let grouped = layout(store, RANGES, RANGES, bytes, o.width, &sheet);
    let legacy = layout(store, RANGES, RANGES, bytes, 0, &sheet);
    ensure(
        o.layout == grouped && o.offline == grouped && o.restarted == grouped,
        "a grouped layout read disagrees with its own derivation",
    )?;
    ensure(
        o.legacy == legacy,
        "the legacy control reported a grouped layout",
    )?;
    ensure(
        o.restored == Layout::portable(store),
        "the restored copy kept an external grouped layout",
    )?;
    let extents = sheet.counts.len() as u64;
    let largest = sheet.counts.iter().copied().max().unwrap_or(0);
    ensure(
        o.layout_workers == transferring(store, RANGES, extents, largest, sheet.max_extent_bytes()),
        "four grouped transfers are not one extent each",
    )?;
    for workers in [
        &o.layout_workers,
        &o.restarted_workers,
        &o.parallel_workers,
        &o.legacy_workers,
    ] {
        workers.check()?;
        workers.bound(store, RANGES)?;
    }
    ensure(
        o.restarted_workers.idle(),
        "a rebind of a completed grouped prefix installed or scrubbed work",
    )?;
    let longest = objects
        .iter()
        .map(|object| object.length)
        .max()
        .unwrap_or(0);
    ensure(
        o.legacy_workers == transferring(store, RANGES, RANGES, 1, longest),
        "a legacy coded bind did not install one transfer per range",
    )?;
    let turns = extents.div_ceil(BATCH);
    let max_bytes = sheet
        .originals
        .chunks(BATCH as usize)
        .map(|units| units.iter().sum::<u64>())
        .max()
        .unwrap_or(0);
    ensure(
        o.parallel_workers.scrub_batch == BATCH
            && o.parallel_workers.scrub_lanes == LANES
            && o.parallel_workers.transfers == 0
            && o.parallel_workers.max_live_lanes == LANES
            && o.parallel_workers.max_batch_units == BATCH
            && o.parallel_workers.max_batch_bytes == max_bytes
            && o.parallel.passes.checked_mul(extents) == Some(o.parallel_workers.units)
            && o.parallel.passes.checked_mul(turns) == Some(o.parallel_workers.turns),
        "the parallel bind did not bill a bounded batched sweep",
    )?;
    for (label, status) in [
        ("healthy", &o.healthy),
        ("repaired", &o.repaired),
        ("held", &o.held),
        ("complete", &o.complete),
        ("parallel", &o.parallel),
    ] {
        shared(status, &o, label)?;
    }
    for (label, status) in [
        ("healthy", &o.healthy),
        ("repaired", &o.repaired),
        ("parallel", &o.parallel),
    ] {
        paced(status, label)?;
        ensure(
            status.phase == Phase::Scanning
                && status.held_group.is_none()
                && status.passes >= 1
                && status.through == RANGES
                && status.ranges == RANGES
                && status.target_through == RANGES
                && status.target_ranges == RANGES
                && status.verified_through == RANGES
                && status.verified_ranges == RANGES
                && status.return_work.zero(),
            &format!("the {label} bind did not settle after complete sweeps"),
        )?;
    }
    agree(
        objects,
        o.width,
        Sweep::Healthy {
            sweeps: o.healthy.passes,
            damage: None,
        },
        &o.healthy.work,
        "healthy",
    )?;
    let extent = usize::try_from(o.repaired_extent)
        .map_err(|_| invalid("the repaired extent is out of range"))?;
    let slot = usize::from(o.repaired_slot);
    ensure(
        extent == 0 && sheet.first_file(0).is_some_and(|(i, _, _)| i == slot),
        "the repaired file is not a multi-piece extent file",
    )?;
    agree(
        objects,
        o.width,
        Sweep::Healthy {
            sweeps: o.repaired.passes,
            damage: Some((extent, slot)),
        },
        &o.repaired.work,
        "repaired",
    )?;
    let held = o
        .held
        .held_group
        .ok_or_else(|| invalid("the held bind names no group"))?;
    ensure(
        held == HELD && o.emptied_group == EMPTIED,
        "the held and emptied groups are not the documented two groups",
    )?;
    ensure(
        o.held.waiting(held)
            && o.held.interval_ms == Some(INTERVAL_MS)
            && o.held.target_through == RANGES
            && o.held.target_ranges == RANGES
            && o.held.through == RANGES
            && o.held.ranges == RANGES
            && o.held.passes == 0
            && o.held.verified_through == 0
            && o.held.verified_ranges == 0
            && o.held.return_work.zero(),
        "the automatic pass did not park waiting without credit",
    )?;
    agree(
        objects,
        o.width,
        Sweep::Withheld {
            withheld: held,
            emptied: o.emptied_group,
        },
        &o.held.work,
        "held",
    )?;
    ensure(
        o.degraded_mask == !(3 << (2 * held)),
        "the degraded foreground mask does not withhold exactly one group",
    )?;
    ensure(
        o.complete.complete(held)
            && o.complete.interval_ms == Some(INTERVAL_MS)
            && o.complete.passes == 1
            && o.complete.target_through == RANGES
            && o.complete.target_ranges == RANGES
            && o.complete.verified_through == RANGES
            && o.complete.verified_ranges == RANGES
            && o.complete.through == RANGES
            && o.complete.ranges == RANGES
            && o.complete.same_work(&o.held),
        "the explicit return did not complete the held group exactly once",
    )?;
    agree(
        objects,
        o.width,
        Sweep::Returned { returned: held },
        &o.complete.return_work,
        "return",
    )?;
    agree(
        objects,
        o.width,
        Sweep::Healthy {
            sweeps: o.parallel.passes,
            damage: None,
        },
        &o.parallel.work,
        "parallel",
    )?;
    ensure(
        o.names == o.files
            && o.statuses == STATUSES
            && o.answers == ANSWERS
            && o.degraded_answers == RANGES
            && o.restored_answers == RANGES
            && o.refusals == REFUSALS
            && o.conflicts == CONFLICTS
            && o.malformed == MALFORMED,
        "the extent probe counts disagree",
    )
}

/// Strict replay of recorded evidence for `--against` and the dashboard.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("extent.audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the extent audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    ensure(
        audit
            && super::super::runner::service::EXTENT_CHECKS
                .iter()
                .all(|id| passed(id)),
        "grouped extent evidence disagrees with its checks",
    )
}
