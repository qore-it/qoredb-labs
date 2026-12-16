//! The one recorded observation of the automatic scrub and its degraded
//! returns on the shared sixteen-range fixture.
use super::charge::{self, Damage, Sweep, half};
use super::report::Status;
use super::{
    ANSWERS, MALFORMED, MAX_SCRUB_MS, RECORD_BYTES, REFUSALS, ROUTE_BYTES, ensure, invalid,
};
use crate::check_store::placement::{self, Object, RANGES};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// One bounded observation of the automatic coded scrub.
///
/// `healthy` and `repaired` each name the completed sweeps they had recorded
/// when they were read, so their work is re-derived exactly. `held` and
/// `complete` are two phases of one degraded bind: the automatic pass and its
/// explicit return. `idle` and `rebound` are the per-bind resets.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    /// The sealed fixture's lengths and digests, in zero-based range order.
    pub objects: Vec<Object>,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    /// Routed object bytes, derived from the sealed lengths.
    pub object_bytes: u64,
    /// The durable partition directory of those ranges, read from `tier`.
    pub directory_bytes: u64,
    /// Original object lengths already include their directories.
    pub external_bytes: u64,
    /// The route marker length every sweep pays at its start and its end.
    pub route_bytes: u64,
    /// The catalog record length of every one-position sealed range.
    pub record_bytes: u64,
    pub disabled: Status,
    pub healthy: Status,
    pub repaired: Status,
    pub repaired_range: u64,
    pub repaired_role: u8,
    pub held: Status,
    pub emptied_group: u8,
    pub complete: Status,
    /// The foreground mask while the held group was absent.
    pub degraded_mask: u8,
    pub idle: Status,
    pub rebound: Status,
    /// The interval both resets request.
    pub reset_ms: u64,
    pub names: u64,
    pub files: u64,
    pub bytes: u64,
    pub answers: u64,
    pub refusals: u64,
    pub malformed: u64,
}

/// The prefix one scan of `through` ranges leaves of the next sweep.
fn prefix(through: u64) -> u64 {
    if through == RANGES { 0 } else { through }
}

fn agree(status: &Status, sweep: Sweep, objects: &[Object], label: &str) -> Result<(), GoalError> {
    let expected = charge::charge(objects, sweep)?;
    ensure(
        expected.agrees(&status.work),
        &format!(
            "the {label} work disagrees with its independent charge ({})",
            expected.difference(&status.work)
        ),
    )
}

fn shared(status: &Status, o: &Observation, label: &str) -> Result<(), GoalError> {
    status.bound(o.healthy.store_id)?;
    status.check()?;
    ensure(
        status.head == o.head
            && status.external_through == o.external_through
            && status.external_ranges == o.external_ranges
            && status.external_bytes == o.external_bytes,
        &format!("the {label} status names another prefix or byte total"),
    )
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(!passed, "the scrub audit passed without its observation");
    };
    ensure(
        passed,
        "a failed scrub audit still recorded a passing observation",
    )?;
    let store = o.healthy.store_id;
    ensure(
        o.objects.len() as u64 == RANGES && o.objects == placement::seed::objects(store)?,
        "the sealed lengths or hashes do not replay",
    )?;
    let objects = &o.objects;
    let half = half(objects)?;
    let lengths: u64 = objects.iter().map(|object| object.length).sum();
    ensure(
        o.head == RANGES && o.external_through == RANGES && o.external_ranges == RANGES,
        "the recorded prefix is not the whole sealed fixture",
    )?;
    ensure(
        o.object_bytes == lengths,
        &format!(
            "the recorded object bytes {} are not the sealed lengths {lengths}",
            o.object_bytes
        ),
    )?;
    ensure(
        o.external_bytes == o.object_bytes
            && o.directory_bytes == 84 * RANGES
            && o.directory_bytes < o.external_bytes,
        &format!(
            "the external bytes {} are not the {lengths} inventoried object bytes around a {} directory",
            o.external_bytes, o.directory_bytes
        ),
    )?;
    ensure(
        o.route_bytes == ROUTE_BYTES && o.record_bytes == RECORD_BYTES,
        "the recorded durable record sizes disagree",
    )?;
    for (label, status) in [
        ("disabled", &o.disabled),
        ("healthy", &o.healthy),
        ("repaired", &o.repaired),
        ("held", &o.held),
        ("complete", &o.complete),
        ("rebound", &o.rebound),
    ] {
        shared(status, &o, label)?;
    }
    o.idle.bound(store)?;
    o.idle.check()?;
    ensure(
        o.idle.head == o.head
            && o.idle.external_through == 0
            && o.idle.external_ranges == 0
            && o.idle.external_bytes == 0,
        "the idle binding routed a prefix",
    )?;
    ensure(
        o.disabled.phase == super::Phase::Disabled
            && o.disabled.interval_ms.is_none()
            && o.disabled.held_group.is_none()
            && o.disabled.work.zero()
            && o.disabled.return_work.zero()
            && o.disabled.passes == 0,
        "an unrequested coded binding reported scrub work",
    )?;
    for (label, status) in [("healthy", &o.healthy), ("repaired", &o.repaired)] {
        ensure(
            status.phase == super::Phase::Scanning
                && status.minimum_interval()
                && status.held_group.is_none()
                && status.passes >= 1
                && status.through == status.ranges
                && status.through > 0
                && status.target_through == RANGES
                && status.target_ranges == RANGES
                && status.verified_through == RANGES
                && status.verified_ranges == RANGES
                && status.return_work.zero(),
            &format!("the {label} bind did not settle after complete sweeps"),
        )?;
    }
    ensure(o.healthy.passes >= 2, "healthy verification did not repeat")?;
    agree(
        &o.healthy,
        Sweep::Healthy {
            sweeps: o.healthy.passes,
            prefix: prefix(o.healthy.through),
            damage: None,
        },
        objects,
        "healthy",
    )?;
    ensure(
        o.repaired_range == 1 && o.repaired_role == 3,
        "the repaired piece is outside the sealed prefix",
    )?;
    agree(
        &o.repaired,
        Sweep::Healthy {
            sweeps: o.repaired.passes,
            prefix: prefix(o.repaired.through),
            damage: Some(Damage {
                range: o.repaired_range,
                role: o.repaired_role,
            }),
        },
        objects,
        "repaired",
    )?;
    let held = o
        .held
        .held_group
        .ok_or_else(|| invalid("the held bind names no group"))?;
    ensure(
        held == 3 && o.emptied_group == 1,
        "the held and emptied groups are not two coded groups",
    )?;
    ensure(
        o.held.waiting(held)
            && o.held.minimum_interval()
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
        &o.held,
        Sweep::Withheld {
            withheld: held,
            emptied: o.emptied_group,
        },
        objects,
        "held",
    )?;
    ensure(
        o.degraded_mask == !(3 << (2 * held)),
        "the degraded foreground mask does not withhold exactly one group",
    )?;
    ensure(
        o.complete.complete(held)
            && o.complete.minimum_interval()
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
    let expected = charge::charge(objects, Sweep::Returned { returned: held })?;
    ensure(
        expected.agrees(&o.complete.return_work),
        &format!(
            "the return work disagrees with its independent charge ({})",
            expected.difference(&o.complete.return_work)
        ),
    )?;
    ensure(
        o.idle.phase == super::Phase::Idle
            && o.idle.interval_ms == Some(o.reset_ms)
            && o.idle.work.zero()
            && o.idle.return_work.zero()
            && o.idle.passes == 0
            && o.idle.held_group.is_none(),
        "the empty routed prefix did not bind idle and uncharged",
    )?;
    ensure(
        o.reset_ms == MAX_SCRUB_MS
            && o.rebound.phase == super::Phase::Scanning
            && o.rebound.interval_ms == Some(o.reset_ms)
            && o.rebound.held_group.is_none()
            && o.rebound.passes == 0
            && o.rebound.verified_through == 0
            && o.rebound.verified_ranges == 0
            && o.rebound.return_work.zero()
            && o.rebound.target_through == RANGES
            && o.rebound.target_ranges == RANGES
            && o.rebound.through == o.rebound.ranges
            && o.rebound.ranges == o.rebound.work.scanned_ranges
            && o.rebound.work.scanned_ranges <= 1,
        "a rebind inherited coverage, a held group or a return",
    )?;
    agree(
        &o.rebound,
        Sweep::Healthy {
            sweeps: 0,
            prefix: o.rebound.work.scanned_ranges,
            damage: None,
        },
        objects,
        "rebound",
    )?;
    ensure(
        o.names == RANGES && o.files == 4 * RANGES && o.bytes == 4 * half,
        "the returned inventory is not four pieces of every sealed range",
    )?;
    ensure(
        o.answers == ANSWERS && o.refusals == REFUSALS && o.malformed == MALFORMED,
        "the scrub probe counts disagree",
    )
}

/// Strict replay of recorded evidence for `--against` and the dashboard.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("scrub.audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the scrub audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    ensure(
        audit
            && super::super::runner::service::SCRUB_CHECKS
                .iter()
                .all(|id| passed(id)),
        "coded scrub evidence disagrees with its checks",
    )
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let store = [0x5au8; 16];
    let objects = placement::seed::objects(store).expect("fixture objects");
    let lengths: u64 = objects.iter().map(|object| object.length).sum();
    let half = half(&objects).expect("halves");
    let directory_bytes = RANGES * 80 + RANGES * 4;
    let external_bytes = lengths;
    let base = |head: u64, through: u64, ranges: u64, bytes: u64| Status {
        store_id: store,
        head,
        external_through: through,
        external_ranges: ranges,
        external_bytes: bytes,
        interval_ms: None,
        phase: super::Phase::Disabled,
        held_group: None,
        target_through: 0,
        target_ranges: 0,
        through: 0,
        ranges: 0,
        passes: 0,
        verified_through: 0,
        verified_ranges: 0,
        work: Default::default(),
        return_work: Default::default(),
    };
    let with = |work: super::report::Work, passes: u64, phase: super::Phase| {
        let mut status = base(RANGES, RANGES, RANGES, external_bytes);
        status.interval_ms = Some(1);
        status.phase = phase;
        status.target_through = RANGES;
        status.target_ranges = RANGES;
        status.through = RANGES;
        status.ranges = RANGES;
        status.passes = passes;
        status.verified_through = RANGES;
        status.verified_ranges = RANGES;
        status.work = work;
        status
    };
    let sweep = |sweep: Sweep| {
        let charge = charge::charge(&objects, sweep).expect("charge");
        super::report::Work {
            scanned_ranges: charge.scanned_ranges,
            shard_bytes: charge.shard_bytes,
            record_bytes: charge.record_bytes,
            route_bytes: charge.route_bytes,
            pair_checks: charge.pair_checks,
            pair_rejections: charge.pair_rejections,
            members: charge.members,
            work_us: charge.scanned_ranges * 40,
            max_work_us: 40,
        }
    };
    let healthy = {
        let mut status = with(
            sweep(Sweep::Healthy {
                sweeps: 2,
                prefix: 3,
                damage: None,
            }),
            2,
            super::Phase::Scanning,
        );
        status.through = 3;
        status.ranges = 3;
        status
    };
    let repaired = with(
        sweep(Sweep::Healthy {
            sweeps: 1,
            prefix: 0,
            damage: Some(Damage { range: 1, role: 3 }),
        }),
        1,
        super::Phase::Scanning,
    );
    let held = {
        let mut status = with(
            sweep(Sweep::Withheld {
                withheld: 3,
                emptied: 1,
            }),
            0,
            super::Phase::Waiting,
        );
        status.held_group = Some(3);
        status.verified_through = 0;
        status.verified_ranges = 0;
        status
    };
    let complete = {
        let mut status = with(held.work, 1, super::Phase::Complete);
        status.held_group = Some(3);
        status.return_work = sweep(Sweep::Returned { returned: 3 });
        status
    };
    let mut disabled = base(RANGES, RANGES, RANGES, external_bytes);
    disabled.phase = super::Phase::Disabled;
    let mut idle = base(RANGES, 0, 0, 0);
    idle.interval_ms = Some(MAX_SCRUB_MS);
    idle.phase = super::Phase::Idle;
    let rebound = {
        let mut status = with(
            sweep(Sweep::Healthy {
                sweeps: 0,
                prefix: 1,
                damage: None,
            }),
            0,
            super::Phase::Scanning,
        );
        status.interval_ms = Some(MAX_SCRUB_MS);
        status.through = 1;
        status.ranges = 1;
        status.verified_through = 0;
        status.verified_ranges = 0;
        status
    };
    Observation {
        head: RANGES,
        external_through: RANGES,
        external_ranges: RANGES,
        object_bytes: lengths,
        directory_bytes,
        external_bytes,
        route_bytes: ROUTE_BYTES,
        record_bytes: RECORD_BYTES,
        disabled,
        healthy,
        repaired,
        repaired_range: 1,
        repaired_role: 3,
        held,
        emptied_group: 1,
        complete,
        degraded_mask: !(3 << (2 * 3)),
        idle,
        rebound,
        reset_ms: MAX_SCRUB_MS,
        names: RANGES,
        files: 4 * RANGES,
        bytes: 4 * half,
        answers: ANSWERS,
        refusals: REFUSALS,
        malformed: MALFORMED,
        objects,
    }
}
