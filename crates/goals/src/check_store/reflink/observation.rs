use super::{
    ANSWERS, LAUNCH_REFUSALS, MALFORMED, PAGE_REFUSALS, Reflink, STATUSES, WIDTH, ensure, invalid,
    oracle,
};
use crate::check_store::{
    extent::Sheet,
    placement::{self, Object, RANGES},
    scrub::{Phase, Status},
    tier_code::Repair,
};
use qoredb_goals::GoalError;
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Capability {
    Clone,
    Fallback,
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Eligible,
    AllDamaged,
    WrongLength,
    Missing,
    Unexamined,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Shape {
    pub kind: Kind,
    pub extent: u64,
    pub slot: u8,
    pub pieces: u64,
    pub damaged: Vec<u64>,
    pub file_bytes: u64,
    pub reflink: Reflink,
    pub page: Repair,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Reading {
    pub status: Status,
    pub work: Reflink,
    pub return_work: Reflink,
}

impl Reading {
    pub(crate) fn parse(mut value: Value, store: [u8; 16]) -> Result<Self, GoalError> {
        let mut extract = |label: &str| {
            let counters = value
                .get_mut(label)
                .and_then(Value::as_object_mut)
                .and_then(|m| m.remove("reflink"))
                .ok_or_else(|| invalid("missing opted-in repair counters"))?;
            Reflink::parse(counters)
        };
        let work = extract("work")?;
        let return_work = extract("return_work")?;
        let status = Status::shape(value)?;
        status.bound(store)?;
        status.check_cursors()?;
        status.check_phase()?;
        Ok(Self {
            status,
            work,
            return_work,
        })
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Observation {
    pub store_id: [u8; 16],
    pub objects: Vec<Object>,
    pub head: u64,
    pub external_through: u64,
    pub external_ranges: u64,
    pub external_bytes: u64,
    pub width: u64,
    pub counts: Vec<u64>,
    pub files: u64,
    pub coded_bytes: u64,
    pub capability: Capability,
    pub single: Shape,
    pub multiple: Shape,
    pub wrong_length: Shape,
    pub all_damaged: Shape,
    pub missing: Shape,
    pub withheld: Shape,
    pub live: Reading,
    pub held: Reading,
    pub returned: Reading,
    pub pages: u64,
    pub answers: u64,
    pub statuses: u64,
    pub launch_refusals: u64,
    pub page_refusals: u64,
    pub malformed: u64,
}

pub(crate) fn validate(o: &Observation) -> Result<(), GoalError> {
    ensure(
        o.objects.len() as u64 == RANGES && o.objects == placement::seed::objects(o.store_id)?,
        "sealed lengths or hashes do not replay",
    )?;
    let bytes: u64 = o.objects.iter().map(|item| item.length).sum();
    let sheet = Sheet::derive(&o.objects, WIDTH)?;
    ensure(
        o.head == RANGES
            && o.external_through == RANGES
            && o.external_ranges == RANGES
            && o.external_bytes == bytes
            && o.width == WIDTH
            && o.counts == sheet.counts
            && o.files == sheet.files()
            && o.coded_bytes == sheet.coded_bytes(),
        "inconsistent grouped prefix or physical inventory",
    )?;
    for (actual, kind, bad) in [
        (&o.single, Kind::Eligible, 1),
        (&o.multiple, Kind::Eligible, 2),
        (&o.wrong_length, Kind::WrongLength, 0),
        (&o.all_damaged, Kind::AllDamaged, 0),
        (&o.missing, Kind::Missing, 0),
        (&o.withheld, Kind::Unexamined, 1),
    ] {
        let expected = oracle::offline(o.store_id, &o.objects, &sheet, o.capability, kind, bad)?;
        ensure(
            *actual == expected,
            &format!("invalid {kind:?} page or file charges"),
        )?;
    }
    for (reading, phase) in [
        (&o.live, Phase::Scanning),
        (&o.held, Phase::Waiting),
        (&o.returned, Phase::Complete),
    ] {
        oracle::sweep(o.store_id, &o.objects, &sheet, o.capability, reading, phase)?;
    }
    ensure(
        o.held.status.work == o.returned.status.work,
        "return changed previously completed work",
    )?;
    ensure(
        o.pages == 6
            && o.answers == ANSWERS
            && o.statuses == STATUSES
            && o.launch_refusals == LAUNCH_REFUSALS
            && o.page_refusals == PAGE_REFUSALS
            && o.malformed == MALFORMED,
        "probe counts disagree",
    )
}

pub(crate) fn validate_recorded(
    passed: impl Fn(&str) -> bool,
    observation: Option<&Observation>,
) -> Result<(), GoalError> {
    let audit = passed("reflink.audit");
    let Some(o) = observation else {
        return ensure(!audit, "audit passed without recorded evidence");
    };
    ensure(
        audit
            && super::super::runner::service::REFLINK_CHECKS
                .iter()
                .all(|id| passed(id)),
        "recorded evidence disagrees with the checks",
    )?;
    validate(o)
}
