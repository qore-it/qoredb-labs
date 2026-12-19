use super::super::super::plan;
use super::Sample;
use crate::order_check::{Result, bad, require};
use serde_json::Value;
use std::collections::BTreeSet;

pub(super) const BUDGET_NS: u128 = 800_000_000;
pub(super) const URGENT_SECONDS: u128 = 900;
pub(super) const WEEKLY_SECONDS: u128 = 604_800;
const GROUP_SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const SITE_COUNTS: [u64; 10] = [6, 8, 12, 16, 24, 32, 48, 64, 96, 128];

#[derive(Clone, Copy, Default)]
pub(super) struct Window {
    pub(super) first_ns: u128,
    pub(super) cut_ns: u128,
    pub(super) peak_ns: u128,
    pub(super) selector_ns: u128,
    pub(super) cleanup_ns: u128,
    pub(super) settle_ns: u128,
    pub(super) packed_ns: u128,
    pub(super) reservation_ns: u128,
}

pub(super) struct Row {
    pub(super) dense: bool,
    pub(super) n: u64,
    pub(super) pb: u64,
    pub(super) g: u64,
    pub(super) rate: String,
    pub(super) q: u64,
    pub(super) prep_ns: u128,
    pub(super) guarded: u128,
    pub(super) retry: u128,
    pub(super) free: Option<u128>,
    pub(super) clock: bool,
    pub(super) pool_fit: bool,
    pub(super) headroom_fit: bool,
    pub(super) resources_fit: bool,
    pub(super) p: Option<u128>,
    pub(super) floor: Option<u128>,
    pub(super) h900: Option<u128>,
    pub(super) hweek: Option<u128>,
}

pub(super) struct Core {
    pub(super) p: u128,
    pub(super) floor: u128,
    pub(super) free: u128,
    pub(super) h900: u128,
    pub(super) hweek: u128,
}

impl Row {
    pub(super) fn core(&self) -> Option<Core> {
        Some(Core {
            p: self.p?,
            floor: self.floor?,
            free: self.free?,
            h900: self.h900?,
            hweek: self.hweek?,
        })
    }

    pub(super) fn inherited_fit(&self) -> bool {
        self.pool_fit
            && self.headroom_fit
            && self.resources_fit
            && self.p.is_some()
            && self.floor.is_some()
            && self.free.is_some()
            && self.h900.is_some()
            && self.hweek.is_some()
    }
}

pub(super) fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("readback result exceeds JSON integer range"))
}

pub(super) fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    match value {
        Some(x) => to_u64(x).map(Some),
        None => Ok(None),
    }
}

fn uint(v: &Value, k: &str) -> Result<u64> {
    v.get(k)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing readback field"))
}

fn positive(v: &Value, k: &str) -> Result<u64> {
    let n = uint(v, k)?;
    require(n > 0, "zero readback field")?;
    Ok(n)
}

fn optional(v: &Value, k: &str) -> Result<Option<u64>> {
    match v.get(k) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("bad readback field")),
        None => Err(bad("missing readback field")),
    }
}

fn optional_pos(v: &Value, k: &str) -> Result<Option<u128>> {
    match optional(v, k)? {
        Some(0) => Err(bad("zero readback field")),
        Some(n) => Ok(Some(u128::from(n))),
        None => Ok(None),
    }
}

fn flag(v: &Value, k: &str) -> Result<bool> {
    v.get(k)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing readback boolean"))
}

fn object<'a>(v: &'a Value, k: &str) -> Result<&'a Value> {
    v.get(k)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing readback object"))
}

fn array<'a>(v: &'a Value, k: &str) -> Result<&'a Vec<Value>> {
    v.get(k)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing readback array"))
}

pub(super) fn parse(prior: &Value) -> Result<Vec<Row>> {
    require(
        prior.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-admit/v1")
            && prior.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified D060 receipt",
    )?;
    require(
        prior.get("qualification").and_then(Value::as_str) == Some("none"),
        "wrong D060 qualification",
    )?;
    let capacity = object(prior, "capacity")?;
    require(
        capacity.get("frontier_sha256").and_then(Value::as_str) == Some(plan::PIN),
        "D060 frontier pin mismatch",
    )?;
    require(flag(capacity, "conditional")?, "conditional D060 receipt")?;
    let rows_in = array(capacity, "rows")?;
    require(rows_in.len() == 960, "readback needs 960 D060 rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(rows_in.len());
    for input in rows_in {
        let dense = flag(input, "dense")?;
        let pb = positive(input, "pb")?;
        let n = positive(input, "n")?;
        let g = positive(input, "g")?;
        let rate = input
            .get("rate")
            .and_then(Value::as_str)
            .ok_or_else(|| bad("missing readback rate"))?;
        require(
            (rate == "low" || rate == "high")
                && plan::SIZES.contains(&u128::from(pb))
                && SITE_COUNTS.contains(&n)
                && GROUP_SIZES.contains(&g),
            "bad readback row placement",
        )?;
        let q = positive(input, "q")?;
        require(
            seen.insert((dense, pb, n, g, rate.to_string())),
            "duplicate readback row",
        )?;
        let prep_ns = u128::from(positive(input, "prep_ns")?);
        let guarded = u128::from(positive(input, "guarded_pack_bytes")?);
        let retry = u128::from(positive(input, "conflict_retry_bytes")?);
        let free = optional(input, "free_after_bps")?.map(u128::from);
        let clock = flag(input, "clock_fit")?;
        let p = optional_pos(input, "required_lanes")?;
        let pool = object(input, "pool")?;
        let pool_fit = flag(pool, "fit")?;
        let headroom_fit = flag(pool, "headroom_fit")?;
        let resources_fit = flag(pool, "resources_fit")?;
        require(
            optional_pos(pool, "slots")? == p.map(|n| plan::add(n, 4)).transpose()?,
            "wrong readback slot count",
        )?;
        let baseline = object(pool, "baseline")?;
        rows.push(Row {
            dense,
            n,
            pb,
            g,
            rate: rate.to_string(),
            q,
            prep_ns,
            guarded,
            retry,
            free,
            clock,
            pool_fit,
            headroom_fit,
            resources_fit,
            p,
            floor: optional_pos(baseline, "min_useful")?,
            h900: optional_pos(baseline, "H_900")?,
            hweek: optional_pos(baseline, "H_week")?,
        });
    }
    Ok(rows)
}

pub(super) fn maxima(samples: &[Sample]) -> Result<[[Window; 3]; 2]> {
    let mut out = [[Window::default(); 3]; 2];
    let mut seen = [[false; 3]; 2];
    for sample in samples {
        require(sample.arm < 3, "unknown readback arm")?;
        let first = u128::from(sample.first_ns);
        let cut = u128::from(sample.cut_ns);
        let peak = u128::from(sample.peak_ns);
        let selector = u128::from(sample.selector_ns);
        let cleanup = u128::from(sample.cleanup_ns);
        let settle = u128::from(sample.settle_ns);
        let packed = u128::from(sample.packed_ns);
        let reservation = u128::from(sample.reservation_ns);
        require(
            first > 0 && cut > 0 && peak > 0 && selector > 0 && cleanup > 0 && settle > 0,
            "zero readback sample timing",
        )?;
        require(
            peak <= cut
                && cut <= selector
                && selector <= settle
                && reservation >= selector
                && settle <= packed
                && first <= packed
                && cleanup <= settle,
            "bad readback sample bounds",
        )?;
        let cell = &mut out[sample.dense as usize][sample.arm];
        cell.first_ns = cell.first_ns.max(first);
        cell.cut_ns = cell.cut_ns.max(cut);
        cell.peak_ns = cell.peak_ns.max(peak);
        cell.selector_ns = cell.selector_ns.max(selector);
        cell.cleanup_ns = cell.cleanup_ns.max(cleanup);
        cell.settle_ns = cell.settle_ns.max(settle);
        cell.packed_ns = cell.packed_ns.max(packed);
        cell.reservation_ns = cell.reservation_ns.max(reservation);
        seen[sample.dense as usize][sample.arm] = true;
    }
    require(
        seen.iter().flatten().all(|x| *x),
        "missing readback sample profile or arm",
    )?;
    Ok(out)
}

pub(super) fn sample_flags(window: &Window, q: u128) -> Result<(bool, bool, bool)> {
    let first = plan::mul(window.first_ns, q)? <= BUDGET_NS;
    let selector = plan::mul(window.selector_ns, q)? <= plan::mul(2, BUDGET_NS)?;
    let cut =
        plan::mul(window.cut_ns, q)? <= 2 * BUDGET_NS && plan::mul(window.peak_ns, q)? <= BUDGET_NS;
    Ok((first, selector, cut))
}
