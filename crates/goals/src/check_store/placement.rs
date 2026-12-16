//! Coded placement: the digest control, the eight-row cycle and online
//! list scheduling over the same four coded groups. Every counter is derived
//! from the sealed objects; only the durable marker records the policy.
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};

mod layout;
pub(crate) mod model;
pub(crate) mod seed;
#[cfg(test)]
mod tests;

pub(crate) use layout::{Policy, Reported};
pub(crate) use model::{Object, layout as derived};

/// Sealed one-position ranges the fixture routes; every policy is compared on
/// the same bytes.
pub(crate) const RANGES: u64 = 16;
/// The routed prefix shared by the partial and resumed probes.
pub(crate) const PARTIAL: u64 = RANGES / 2;
/// Sealed positions added after that prefix was routed.
pub(crate) const REMAINING: u64 = RANGES - PARTIAL;
/// One durable placement marker record.
pub(crate) const MARKER_BYTES: u64 = 108;
/// The three usage refusals the admission probe makes.
pub(crate) const REFUSALS: u64 = 3;
/// The conflicting explicit policy one marked binding refuses.
pub(crate) const CONFLICTS: u64 = 1;

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(format!("inconsistent coded placement: {why}"))
}

fn ensure(ok: bool, why: &str) -> Result<(), GoalError> {
    if ok { Ok(()) } else { Err(invalid(why)) }
}

fn sum(values: impl IntoIterator<Item = u64>) -> Result<u64, GoalError> {
    values
        .into_iter()
        .try_fold(0u64, |total, value| total.checked_add(value))
        .ok_or_else(|| invalid("a routed byte total overflowed"))
}

/// The exact reply one policy must report for a routed prefix. Only a durable
/// placement marker carries bucket, slot, odd or link loads; the digest control
/// keeps the legacy routing and reports none of them.
pub(crate) fn expected(
    policy: Policy,
    store: [u8; 16],
    head: u64,
    objects: &[Object],
    durable: bool,
) -> Result<Reported, GoalError> {
    let placed = model::layout(policy, objects)?;
    let through = objects.len() as u64;
    let marked = policy != Policy::Digest;
    Ok(Reported {
        store_id: store,
        head,
        external_through: through,
        external_ranges: through,
        external_bytes: sum(objects.iter().map(|object| object.length))?,
        enabled: true,
        mode: policy,
        durable: durable && marked,
        marker_bytes: if durable && marked { MARKER_BYTES } else { 0 },
        odd_ranges: if marked { placed.odd } else { 0 },
        bucket_bytes: if marked {
            placed.bucket_bytes
        } else {
            [0; model::BUCKETS]
        },
        slot_bytes: if marked {
            placed.slot_bytes
        } else {
            [0; model::MEMBERS]
        },
        peak_link_bytes: if marked { placed.peak_link_bytes } else { 0 },
    })
}

/// One bounded observation of coded placement over the shared 16-range history.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub ranges: u64,
    pub partial: u64,
    /// Length and digest of every routed object, in zero-based range order.
    pub objects: Vec<Object>,
    pub digest_peak_link_bytes: u64,
    /// The digest control: legacy slot bits, no bucket row and no marker.
    pub control: Reported,
    pub cycle: Reported,
    pub balanced: Reported,
    /// A legacy rebind without any placement flag inherits the cycle.
    pub inherited: Reported,
    /// Eight objects already routed with eight more still local.
    pub prefix: Reported,
    /// The resumed route of that same directory.
    pub grown: Reported,
    pub answers: u64,
    pub degraded_answers: u64,
    pub available_mask: u8,
    pub prefix_answers: u64,
    pub names: u64,
    pub statuses: u64,
    pub refusals: u64,
    pub conflicts: u64,
}

pub(crate) fn validate(passed: bool, observation: Option<Observation>) -> Result<(), GoalError> {
    let Some(o) = observation else {
        return ensure(
            !passed,
            "the coded placement audit passed without its observation",
        );
    };
    ensure(
        passed,
        "a failed placement audit still recorded a passing observation",
    )?;
    let store = o.control.store_id;
    ensure(
        o.ranges == RANGES && o.partial == PARTIAL && o.objects.len() as u64 == RANGES,
        "the placement fixture names another routed range count",
    )?;
    ensure(
        o.objects == seed::objects(store)?
            && o.digest_peak_link_bytes == derived(Policy::Digest, &o.objects)?.peak_link_bytes,
        "the sealed lengths, hashes or digest peak do not match independent replay",
    )?;
    let all = &o.objects;
    let prefix = &all[..PARTIAL as usize];
    ensure(
        o.control == expected(Policy::Digest, store, RANGES, all, false)?
            && o.cycle == expected(Policy::Cycle, store, RANGES, all, true)?
            && o.balanced == expected(Policy::Balanced, store, RANGES, all, true)?,
        "a placement policy disagrees with its independent derivation",
    )?;
    ensure(
        o.inherited == o.cycle,
        "a rebind without a placement flag changed the inherited policy",
    )?;
    ensure(
        o.prefix == expected(Policy::Balanced, store, RANGES, prefix, true)?,
        "the partly routed placement does not report its exact prefix",
    )?;
    ensure(
        o.grown == o.balanced,
        "the resumed mapping disagrees with uninterrupted byte balancing",
    )?;
    ensure(
        o.answers == RANGES
            && o.degraded_answers == RANGES
            && o.available_mask == 0x33
            && o.prefix_answers == PARTIAL
            && o.names == RANGES
            && o.statuses == 6
            && o.refusals == REFUSALS
            && o.conflicts == CONFLICTS,
        "the placement probe counts disagree",
    )
}

/// Strict replay of recorded evidence for `--against` and the dashboard.
pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<Observation>,
) -> Result<(), GoalError> {
    let audit = passed("placement.audit");
    let Some(observation) = observation else {
        return ensure(
            !audit,
            "the placement audit passed without its recorded observation",
        );
    };
    validate(true, Some(observation))?;
    ensure(
        audit
            && super::runner::service::PLACEMENT_CHECKS
                .iter()
                .all(|id| passed(id)),
        "coded placement evidence disagrees with its checks",
    )
}

/// A deterministic sample history: unequal, odd and even object lengths and
/// digest bytes that route every role differently.
#[cfg(test)]
pub(crate) fn fixture() -> Observation {
    let store = [0x5au8; 16];
    let objects = seed::objects(store).unwrap();
    let prefix = &objects[..PARTIAL as usize];
    Observation {
        ranges: RANGES,
        partial: PARTIAL,
        control: expected(Policy::Digest, store, RANGES, &objects, false).unwrap(),
        cycle: expected(Policy::Cycle, store, RANGES, &objects, true).unwrap(),
        balanced: expected(Policy::Balanced, store, RANGES, &objects, true).unwrap(),
        inherited: expected(Policy::Cycle, store, RANGES, &objects, true).unwrap(),
        prefix: expected(Policy::Balanced, store, RANGES, prefix, true).unwrap(),
        grown: expected(Policy::Balanced, store, RANGES, &objects, true).unwrap(),
        digest_peak_link_bytes: derived(Policy::Digest, &objects).unwrap().peak_link_bytes,
        available_mask: 0x33,
        answers: RANGES,
        degraded_answers: RANGES,
        prefix_answers: PARTIAL,
        names: RANGES,
        statuses: 6,
        refusals: REFUSALS,
        conflicts: CONFLICTS,
        objects,
    }
}
