use super::super::super::plan;
use super::*;
use crate::order_check::{bad, require};
use serde_json::Value;
use std::collections::BTreeSet;

#[derive(Clone, Copy, Default)]
pub(super) struct Profile {
    pub prep_ns: u128,
    pub selector_ns: u128,
    pub tail_ns: u128,
    pub cut_ns: u128,
    pub events: u64,
}

#[derive(Clone, Copy)]
pub(super) struct Limits {
    pub watches: u128,
    pub instances: u128,
    pub queue: u128,
    pub files: u128,
}

pub(super) struct Queued {
    pub lanes: Option<u128>,
    pub resources_fit: bool,
    pub deadlines_fit: bool,
    pub cut_fit: bool,
    pub selector_fit: bool,
    pub workers_fit: bool,
    pub free_after: Option<u128>,
    pub min_members: Option<u128>,
    pub headroom_watches: Option<u128>,
    pub headroom_instances: Option<u128>,
    pub headroom_files: Option<u128>,
    pub headroom_memory: Option<u128>,
}

pub(super) struct Inherited {
    pub lanes: u128,
    pub floor: u128,
    pub free: u128,
    pub base: model::Reserve,
}

impl Queued {
    pub(super) fn ready(&self) -> Option<Inherited> {
        if !(self.resources_fit
            && self.deadlines_fit
            && self.cut_fit
            && self.selector_fit
            && self.workers_fit)
        {
            return None;
        }
        Some(Inherited {
            lanes: self.lanes?,
            floor: self.min_members?,
            free: self.free_after?,
            base: model::Reserve {
                watches: self.headroom_watches?,
                instances: self.headroom_instances?,
                files: self.headroom_files?,
                memory: self.headroom_memory?,
            },
        })
    }
}

pub(super) struct Rate {
    pub q: u64,
    pub conflict_retry: u128,
    pub queued: Queued,
}

pub(super) struct Case {
    pub size: u64,
    pub g: u128,
    pub clock: bool,
    pub low: Rate,
    pub high: Rate,
}

pub(super) struct Row {
    pub dense: bool,
    pub pb: u64,
    pub n: u64,
    pub pack: u128,
    pub key: u128,
    pub guarded_pack: u128,
    pub resident: u128,
    pub cases: Vec<Case>,
}

pub(super) struct Source {
    pub device: u64,
    pub limits: Limits,
    pub profiles: [Profile; 2],
    pub rows: Vec<Row>,
}

fn uint(value: &Value, key: &str) -> Result<u64> {
    value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned admission field"))
}

fn positive(value: &Value, key: &str) -> Result<u64> {
    let n = uint(value, key)?;
    require(n > 0, "zero admission field")?;
    Ok(n)
}

fn optional(value: &Value, key: &str) -> Result<Option<u64>> {
    match value.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned admission field")),
        None => Err(bad("missing admission field")),
    }
}

fn optional_pos(value: &Value, key: &str) -> Result<Option<u128>> {
    match optional(value, key)? {
        Some(0) => Err(bad("zero admission field")),
        Some(n) => Ok(Some(u128::from(n))),
        None => Ok(None),
    }
}

fn flag(value: &Value, key: &str) -> Result<bool> {
    value
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing admission boolean"))
}

fn object<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing admission object"))
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing admission array"))
}

fn profiles(prior: &Value) -> Result<[Profile; 2]> {
    let histories = array(prior, "histories")?;
    require(histories.len() == 2, "admission needs two histories")?;
    let mut profiles = [Profile::default(); 2];
    let mut seen = [false; 2];
    for history in histories {
        let dense = flag(history, "dense")?;
        let index = dense as usize;
        require(!seen[index], "duplicate admission history")?;
        seen[index] = true;
        let arms = array(history, "arms")?;
        let mut found = None;
        for arm in arms {
            if !flag(arm, "queued")? {
                continue;
            }
            require(found.is_none(), "duplicate queued admission arm")?;
            let windows = array(arm, "windows")?;
            require(!windows.is_empty(), "empty admission windows")?;
            let mut profile = Profile::default();
            for window in windows {
                let events = array(window, "events")?;
                require(!events.is_empty(), "empty admission events")?;
                for event in events {
                    let foreground = u128::from(uint(event, "foreground_ns")?);
                    let selector = u128::from(uint(event, "selector_ns")?);
                    let occupied = u128::from(uint(event, "occupied_ns")?);
                    let cut = u128::from(uint(event, "cut_ns")?);
                    require(
                        selector > 0
                            && foreground > 0
                            && occupied > 0
                            && cut > 0
                            && cut <= selector
                            && selector <= foreground
                            && selector <= occupied,
                        "bad D059 queued event bounds",
                    )?;
                    let prep = plan::sub(foreground, selector)?;
                    let tail = plan::sub(occupied, selector)?;
                    profile.prep_ns = profile.prep_ns.max(prep);
                    profile.selector_ns = profile.selector_ns.max(selector);
                    profile.tail_ns = profile.tail_ns.max(tail);
                    profile.cut_ns = profile.cut_ns.max(cut);
                    profile.events = profile
                        .events
                        .checked_add(1)
                        .ok_or_else(|| bad("admission event count overflow"))?;
                }
            }
            require(profile.events > 0, "missing admission events")?;
            require(
                profile.prep_ns > 0 && profile.selector_ns > 0,
                "empty admission profile",
            )?;
            found = Some(profile);
        }
        profiles[index] = found.ok_or_else(|| bad("missing queued admission arm"))?;
    }
    require(seen.iter().all(|x| *x), "missing admission profile")?;
    Ok(profiles)
}

fn parse_rate(value: &Value, expected_q: u64) -> Result<Rate> {
    let q = positive(value, "q")?;
    require(q == expected_q, "admission rate mismatch")?;
    let conflict_retry = u128::from(positive(value, "conflict_retry_bytes")?);
    let modes = object(value, "modes")?;
    let queued = object(modes, "queued")?;
    let grouped = object(queued, "grouped")?;
    Ok(Rate {
        q,
        conflict_retry,
        queued: Queued {
            lanes: optional_pos(queued, "required_lanes")?,
            resources_fit: flag(queued, "resources_fit")?,
            deadlines_fit: flag(queued, "deadlines_fit")?,
            cut_fit: flag(queued, "cut_fit")?,
            selector_fit: flag(queued, "selector_fit")?,
            workers_fit: flag(queued, "workers_fit")?,
            free_after: optional(queued, "free_after_bps")?.map(u128::from),
            min_members: optional_pos(grouped, "min_members")?,
            headroom_watches: optional_pos(queued, "headroom_watches")?,
            headroom_instances: optional_pos(queued, "headroom_instances")?,
            headroom_files: optional_pos(queued, "headroom_files")?,
            headroom_memory: optional_pos(queued, "headroom_memory")?,
        },
    })
}

pub(super) fn parse(prior: &Value) -> Result<Source> {
    require(
        prior.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-retire/v1")
            && prior.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified D059 receipt",
    )?;
    require(
        prior.get("qualification").and_then(Value::as_str) == Some("none"),
        "wrong D059 qualification",
    )?;
    let capacity = object(prior, "capacity")?;
    require(
        capacity.get("frontier_sha256").and_then(Value::as_str) == Some(plan::PIN),
        "D059 frontier pin mismatch",
    )?;
    require(flag(capacity, "conditional")?, "unconditional D059 receipt")?;
    let device = positive(capacity, "device_ns")?;
    let limits_in = object(capacity, "limits")?;
    let limits = Limits {
        watches: u128::from(positive(limits_in, "watches")?),
        instances: u128::from(positive(limits_in, "instances")?),
        queue: u128::from(positive(limits_in, "queue")?),
        files: u128::from(positive(limits_in, "files")?),
    };
    let profiles = profiles(prior)?;
    let rows_in = array(capacity, "rows")?;
    require(rows_in.len() == 40, "admission needs forty rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(rows_in.len());
    for input in rows_in {
        let dense = flag(input, "dense")?;
        let pb = positive(input, "pb")?;
        let n = positive(input, "n")?;
        let k = positive(input, "k")?;
        require(k == 3, "admission requires three donors")?;
        require(
            plan::SIZES.contains(&u128::from(pb)) && SITE_COUNTS.contains(&n),
            "bad admission row placement",
        )?;
        require(seen.insert((dense, pb, n)), "duplicate admission row")?;
        let pack = u128::from(positive(input, "pack_bytes")?);
        let key = u128::from(positive(input, "key_bytes")?);
        let guarded_pack = u128::from(positive(input, "guarded_pack_bytes")?);
        require(
            guarded_pack == plan::guarded(pack)?,
            "bad admission guarded pack",
        )?;
        let resident = u128::from(positive(input, "resident_budget")?);
        let low_q = positive(input, "low_repairs_per_s")?;
        let high_q = positive(input, "high_repairs_per_s")?;
        require(low_q <= high_q, "invalid admission repair rates")?;
        let cases_in = array(input, "cases")?;
        require(cases_in.len() == GROUP_SIZES.len(), "admission case count")?;
        let mut cases = Vec::with_capacity(cases_in.len());
        for (case_in, &expected_size) in cases_in.iter().zip(&GROUP_SIZES) {
            let size = positive(case_in, "size")?;
            require(size == expected_size, "admission case order")?;
            let clock = flag(case_in, "clock_fit")?;
            let rates = object(case_in, "rates")?;
            cases.push(Case {
                size,
                g: u128::from(size),
                clock,
                low: parse_rate(object(rates, "low")?, low_q)?,
                high: parse_rate(object(rates, "high")?, high_q)?,
            });
        }
        rows.push(Row {
            dense,
            pb,
            n,
            pack,
            key,
            guarded_pack,
            resident,
            cases,
        });
    }
    Ok(Source {
        device,
        limits,
        profiles,
        rows,
    })
}
