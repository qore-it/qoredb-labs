//! Verified proof lookups: one record for both dependent frames of one point
//! read. Counters cover the bound process; the durable frame index survives it.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

/// The v18 fixture: three versions in one sealed range, head six.
pub(crate) use super::packing_plan::{HEAD, RANGES, ROWS, THROUGH, WIDTH};
/// The v18 seed store keeps its three positions in the catalog.
pub(crate) const LOCAL_HEAD: u64 = 3;
/// Two refused command lines and three replayed point answers.
pub(crate) const REFUSALS: u64 = 2;
pub(crate) const ANSWERS: u64 = 3;
/// Dependent lookups whose exact totals the repeated probe accumulates.
pub(crate) const REPEATS: u64 = 3;
pub(crate) const REBINDS: u64 = 2;
pub(crate) const DAMAGED: u64 = 1;
pub(crate) const INTACT: u64 = 1;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent shared proof lookups: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

/// The record one range lookup charges, including its locator.
pub(crate) fn record_bytes(width: u64) -> Result<u64, GoalError> {
    super::tier_cache::entry_bytes(width).ok_or_else(|| invalid("the proof record size overflowed"))
}

mod reply;
pub(crate) use reply::{Mode, Reply};
/// One bounded observation of shared proof lookups over the v18 plan fixture.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub rows: usize,
    pub head: u64,
    pub through: u64,
    pub ranges: u64,
    pub width: u64,
    pub record_bytes: u64,
    pub planned_lengths: [u64; ROWS],
    pub adaptive_lengths: [u64; ROWS],
    /// Counters since bind, immediately after the owning process was ready.
    pub fresh: Reply,
    /// One independent version: one record, one frame, no anchor.
    pub independent: Reply,
    /// One dependent version with sharing: one record for both frames.
    pub dependent_shared: Reply,
    /// The same dependent version with the current unshared path.
    pub dependent_unshared: Reply,
    /// The last version of the adaptive history with sharing.
    pub adaptive_shared: Reply,
    /// Repeated dependent lookups, a hot tail point and one feed page.
    pub repeated: Reply,
    /// A cold rebind: counters reset, one dependent lookup.
    pub rebound: Reply,
    /// Whole-object reads: no proof work at all.
    pub whole: Reply,
    /// The unbound v18 seed store: no external proof index.
    pub local: Reply,
    pub cache_cold: Reply,
    pub cache_warm: Reply,
    pub cache_whole_bytes: u64,
    pub cache_saved_bytes: u64,
    pub fenced: u64,
    pub answers: u64,
    pub repeats: u64,
    pub rebinds: u64,
    pub refusals: u64,
    pub damaged_refusals: u64,
    pub intact_matches: u64,
}

/// One expected counter snapshot. Shared proofs reuse every anchor read and
/// unshared proofs reuse none, so only the anchor totals are supplied.
struct Scan {
    shared: bool,
    mode: Mode,
    lookups: u64,
    frames: u64,
    frame_bytes: u64,
    anchors: u64,
    anchor_bytes: u64,
}

fn scan(
    shared: bool,
    lookups: u64,
    frames: u64,
    frame_bytes: u64,
    anchor_reads: u64,
    anchor_bytes: u64,
) -> Scan {
    Scan {
        shared,
        mode: Mode::Frame,
        lookups,
        frames,
        frame_bytes,
        anchors: anchor_reads,
        anchor_bytes,
    }
}

fn idle() -> Scan {
    Scan {
        shared: false,
        mode: Mode::Whole,
        lookups: 0,
        frames: 0,
        frame_bytes: 0,
        anchors: 0,
        anchor_bytes: 0,
    }
}

fn reply(
    store: [u8; 16],
    head: u64,
    through: u64,
    record: u64,
    snapshot: &Scan,
) -> Result<Reply, GoalError> {
    Ok(Reply {
        store_id: store,
        head,
        through,
        mode: snapshot.mode,
        shared: snapshot.shared,
        catalog_lookups: snapshot.lookups,
        catalog_bytes: snapshot
            .lookups
            .checked_mul(record)
            .ok_or_else(|| invalid("the proof byte total overflowed"))?,
        cache_lookups: 0,
        cache_bytes: 0,
        frame_reads: snapshot.frames,
        frame_bytes: snapshot.frame_bytes,
        anchor_reads: snapshot.anchors,
        anchor_bytes: snapshot.anchor_bytes,
        reuses: if snapshot.shared { snapshot.anchors } else { 0 },
        reused_bytes: if snapshot.shared {
            snapshot
                .anchors
                .checked_mul(record)
                .ok_or_else(|| invalid("the reused proof byte total overflowed"))?
        } else {
            0
        },
    })
}

fn sum(a: u64, b: u64) -> Result<u64, GoalError> {
    a.checked_add(b)
        .ok_or_else(|| invalid("the frame byte total overflowed"))
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(
            !passed,
            "the shared proof audit passed without its observation",
        );
    };
    let record = record_bytes(o.width)?;
    ensure(
        passed,
        "a failed proof audit still recorded a passing observation",
    )?;
    ensure(
        o.rows == ROWS
            && o.head == HEAD
            && o.through == THROUGH
            && o.ranges == RANGES
            && o.width == WIDTH,
        "the proof fixture names another plan range",
    )?;
    ensure(
        o.record_bytes == record,
        "the proof record size disagrees with the range width",
    )?;
    ensure(
        o.answers == ANSWERS
            && o.repeats == REPEATS
            && o.rebinds == REBINDS
            && o.refusals == REFUSALS
            && o.damaged_refusals == DAMAGED
            && o.fenced == DAMAGED
            && o.intact_matches == INTACT,
        "the proof probe counts disagree",
    )?;
    for lengths in [&o.planned_lengths, &o.adaptive_lengths] {
        ensure(
            lengths
                .iter()
                .all(|length| (42..=32768 + 41).contains(length)),
            "a measured version is outside the planning bounds",
        )?;
    }
    let [planned_first, planned_delta, _] = o.planned_lengths;
    let [_, adaptive_base, adaptive_delta] = o.adaptive_lengths;
    ensure(
        planned_delta < planned_first && adaptive_delta < adaptive_base,
        "the referenced version did not shrink against its stored base",
    )?;
    let store = o.fresh.store_id;
    for counted in [
        &o.independent,
        &o.dependent_shared,
        &o.dependent_unshared,
        &o.adaptive_shared,
        &o.repeated,
        &o.rebound,
        &o.whole,
        &o.local,
    ] {
        counted.check()?;
        ensure(
            counted.store_id == store,
            "a proof counter names another store",
        )?;
    }
    let frame = scan(true, 0, 0, 0, 0, 0);
    ensure(
        o.fresh == reply(store, HEAD, THROUGH, record, &frame)? && o.fresh.mode == Mode::Frame,
        "a fresh shared bind did not start at zero",
    )?;
    ensure(
        o.independent
            == reply(
                store,
                HEAD,
                THROUGH,
                record,
                &scan(true, 1, 1, planned_first, 0, 0),
            )?,
        "an independent version read an anchor or another record count",
    )?;
    let dependent_frames = sum(planned_first, planned_delta)?;
    let cache_cold = Reply {
        mode: Mode::Auto,
        through: 0,
        ..o.fresh
    };
    let cache_warm = Reply {
        mode: Mode::Auto,
        through: 0,
        catalog_lookups: 0,
        catalog_bytes: 0,
        cache_lookups: 1,
        cache_bytes: record,
        ..o.dependent_shared
    };
    let whole = sum(sum(dependent_frames, o.planned_lengths[2])?, 80 + 4 * WIDTH)?;
    ensure(
        o.cache_cold == cache_cold
            && o.cache_warm == cache_warm
            && o.cache_whole_bytes == whole
            && sum(o.cache_saved_bytes, dependent_frames)? == whole,
        "transient proof charge does not match both spans of the planned range",
    )?;
    ensure(
        o.dependent_shared
            == reply(
                store,
                HEAD,
                THROUGH,
                record,
                &scan(true, 1, 2, dependent_frames, 1, planned_first),
            )?
            && o.dependent_unshared
                == reply(
                    store,
                    HEAD,
                    THROUGH,
                    record,
                    &scan(false, 2, 2, dependent_frames, 1, planned_first),
                )?,
        "the dependent lookup disagrees with the shared or unshared path",
    )?;
    ensure(
        o.adaptive_shared
            == reply(
                store,
                HEAD,
                THROUGH,
                record,
                &scan(
                    true,
                    1,
                    2,
                    sum(adaptive_base, adaptive_delta)?,
                    1,
                    adaptive_base,
                ),
            )?,
        "the adaptive dependent lookup did not share one record",
    )?;
    let lookups = 2u64
        .checked_add(REPEATS)
        .ok_or_else(|| invalid("the repeat count overflowed"))?;
    let repeated_frames = REPEATS
        .checked_mul(2)
        .and_then(|n| n.checked_add(2))
        .ok_or_else(|| invalid("the frame total overflowed"))?;
    let anchors = REPEATS
        .checked_mul(planned_first)
        .ok_or_else(|| invalid("the anchor total overflowed"))?;
    let repeated_bytes = sum(planned_first, planned_first)?
        .checked_add(
            REPEATS
                .checked_mul(dependent_frames)
                .ok_or_else(|| invalid("repeat count overflowed"))?,
        )
        .ok_or_else(|| invalid("the repeated frame bytes overflowed"))?;
    ensure(
        o.repeated
            == reply(
                store,
                HEAD,
                THROUGH,
                record,
                &scan(
                    true,
                    lookups,
                    repeated_frames,
                    repeated_bytes,
                    REPEATS,
                    anchors,
                ),
            )?,
        "repeated lookups, the hot tail or the feed page changed the totals",
    )?;
    ensure(
        o.rebound == o.dependent_shared,
        "a cold rebind did not reset the counters or changed the lookup",
    )?;
    ensure(
        o.whole == reply(store, HEAD, THROUGH, record, &idle())?
            && o.local == reply(store, LOCAL_HEAD, 0, record, &idle())?,
        "whole or local reads counted proof work or a durable prefix",
    )?;
    Ok(())
}

/// Strict replay of recorded evidence for `--against` and the dashboard.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    plan: Option<super::packing_plan::Observation>,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("proof.audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the shared proof audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    let plan = plan.ok_or_else(|| invalid("shared proof evidence lost its v18 plan"))?;
    ensure(
        observation.planned_lengths == plan.planned_lengths
            && observation.adaptive_lengths == plan.adaptive_lengths
            && observation.fresh.store_id == plan.planned.store_id,
        "shared proof evidence disagrees with the v18 plan lengths or store",
    )?;
    ensure(
        audit
            && super::runner::service::PROOF_CHECKS
                .iter()
                .all(|id| passed(id)),
        "shared proof evidence disagrees with its checks",
    )
}

#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let plan = super::packing_plan::fixture();
    let store = plan.planned.store_id;
    let planned = plan.planned_lengths;
    let adaptive = plan.adaptive_lengths;
    let record = record_bytes(WIDTH).unwrap();
    let dependent = sum(planned[0], planned[1]).unwrap();
    let zero = |head: u64, through: u64, snapshot: &Scan| {
        reply(store, head, through, record, snapshot).unwrap()
    };
    let repeats = REPEATS * planned[0];
    let cache_whole_bytes = planned.iter().sum::<u64>() + 80 + 4 * WIDTH;
    let cache_cold = Reply {
        mode: Mode::Auto,
        shared: true,
        ..zero(HEAD, 0, &idle())
    };
    Observation {
        rows: ROWS,
        head: HEAD,
        through: THROUGH,
        ranges: RANGES,
        width: WIDTH,
        record_bytes: record,
        planned_lengths: planned,
        adaptive_lengths: adaptive,
        fresh: zero(HEAD, THROUGH, &scan(true, 0, 0, 0, 0, 0)),
        independent: zero(HEAD, THROUGH, &scan(true, 1, 1, planned[0], 0, 0)),
        dependent_shared: zero(HEAD, THROUGH, &scan(true, 1, 2, dependent, 1, planned[0])),
        dependent_unshared: zero(HEAD, THROUGH, &scan(false, 2, 2, dependent, 1, planned[0])),
        adaptive_shared: zero(
            HEAD,
            THROUGH,
            &scan(
                true,
                1,
                2,
                sum(adaptive[1], adaptive[2]).unwrap(),
                1,
                adaptive[1],
            ),
        ),
        repeated: zero(
            HEAD,
            THROUGH,
            &scan(
                true,
                2 + REPEATS,
                2 + REPEATS * 2,
                repeats + 2 * planned[0] + REPEATS * planned[1],
                REPEATS,
                repeats,
            ),
        ),
        rebound: zero(HEAD, THROUGH, &scan(true, 1, 2, dependent, 1, planned[0])),
        whole: zero(HEAD, THROUGH, &idle()),
        local: zero(LOCAL_HEAD, 0, &idle()),
        cache_cold,
        cache_warm: Reply {
            cache_lookups: 1,
            cache_bytes: record,
            frame_reads: 2,
            frame_bytes: dependent,
            anchor_reads: 1,
            anchor_bytes: planned[0],
            reuses: 1,
            reused_bytes: record,
            ..cache_cold
        },
        cache_whole_bytes,
        cache_saved_bytes: cache_whole_bytes - dependent,
        fenced: 1,
        answers: ANSWERS,
        repeats: REPEATS,
        rebinds: REBINDS,
        refusals: REFUSALS,
        damaged_refusals: DAMAGED,
        intact_matches: INTACT,
    }
}

#[cfg(test)]
mod tests;
