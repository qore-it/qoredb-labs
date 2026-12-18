use super::super::super::plan::{self, add, ceil_div, mul, sub};
use super::*;
use crate::order_check::{bad, require};
use serde_json::Value;
use std::collections::BTreeSet;

fn field(value: &Value, key: &str) -> Result<u64> {
    let n = value
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned pair field"))?;
    require(n > 0, "zero pair field")?;
    Ok(n)
}

fn optional(value: &Value, key: &str) -> Result<Option<u64>> {
    match value.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned pair field")),
        None => Err(bad("missing pair field")),
    }
}

fn flag(value: &Value, key: &str) -> Result<bool> {
    value
        .get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing pair boolean"))
}

fn object<'a>(value: &'a Value, key: &str) -> Result<&'a Value> {
    value
        .get(key)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing pair object"))
}

fn array<'a>(value: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    value
        .get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing pair array"))
}

fn max_windows(samples: &[Sample]) -> Result<[[Window; 2]; 2]> {
    let mut out = [[Window::default(); 2]; 2];
    let mut seen = [[false; 2]; 2];
    for sample in samples {
        let total_ns = u128::from(sample.total_ns);
        let cut_ns = u128::from(sample.cut_ns);
        let peak_ns = u128::from(sample.peak_cut_ns);
        let delivery = u128::from(sample.delivery_ns);
        let selector = u128::from(sample.selector_ns);
        require(
            peak_ns > 0
                && peak_ns <= cut_ns
                && cut_ns <= delivery
                && delivery <= selector
                && selector <= total_ns,
            "bad sample window",
        )?;
        let d = sample.dense as usize;
        let s = sample.shared as usize;
        seen[d][s] = true;
        let cell = &mut out[d][s];
        cell.total_ns = cell.total_ns.max(total_ns);
        cell.cut_ns = cell.cut_ns.max(cut_ns);
        cell.peak_cut_ns = cell.peak_cut_ns.max(peak_ns);
        cell.delivery_ns = cell.delivery_ns.max(delivery);
        cell.selector_ns = cell.selector_ns.max(selector);
        cell.retire_ns = cell.retire_ns.max(selector - delivery);
    }
    require(
        seen.iter().flatten().all(|x| *x),
        "missing pair sample profile or schedule",
    )?;
    Ok(out)
}

struct Draft {
    n: u64,
    pack: u128,
    guarded_pack: u128,
    guarded_keys: u128,
    early_total: u128,
}

impl Draft {
    fn rate(&self, rates: &Value, key: &str, expected_q: u64) -> Result<RateSpec> {
        let rate = object(rates, key)?;
        let q = u128::from(field(rate, "q")?);
        require(q == u128::from(expected_q), "D057 rate q mismatch")?;
        let live = u128::from(field(rate, "live_bps")?);
        let added = u128::from(field(rate, "added_bps")?);
        let traffic = u128::from(field(rate, "traffic_bps")?);
        let event = add(
            mul(4, sub(self.guarded_pack, self.pack)?)?,
            mul(2, GUARD_PAGES)?,
        )?;
        require(live == mul(q, event)?, "D057 live rate mismatch")?;
        let book = add(self.guarded_keys, GUARD_PAGES)?;
        let donor = ceil_div(mul(mul(9, q)?, book)?, 5)?;
        let expected_added = add(donor, mul(GUARD_PAGES, q)?)?;
        require(
            added == expected_added && traffic == add(live, added)?,
            "D057 traffic mismatch",
        )?;
        let modes = object(rate, "modes")?;
        let early = object(modes, "early")?;
        let lanes = u128::from(field(early, "lanes")?);
        require(
            lanes == ceil_div(mul(q, self.early_total)?, BUDGET_NS)?,
            "D057 early lanes mismatch",
        )?;
        let watches = u128::from(field(early, "headroom_watches")?);
        let instances = u128::from(field(early, "headroom_instances")?);
        let files = u128::from(field(early, "headroom_files")?);
        let queue = u128::from(field(early, "headroom_queue")?);
        let memory = u128::from(field(early, "headroom_memory")?);
        let _ = flag(early, "headroom_fit")?;
        require(
            queue == ceil_div(watches, instances)?.max(MIN_QUEUE),
            "D057 early queue mismatch",
        )?;
        let base_watches = sub(watches, mul(WATCHES_PER_LAYER, lanes)?)?;
        let base_instances = sub(instances, mul(INSTANCES_PER_LAYER, lanes)?)?;
        let base_files = sub(files, mul(FILES_PER_LAYER, lanes)?)?;
        let memory_lanes = mul(u128::from(self.n), mul(LAYER_MEMORY, lanes)?)?;
        let base_memory = sub(memory, memory_lanes)?;
        require(
            base_watches > 0 && base_instances > 0 && base_files > 0 && base_memory > 0,
            "empty D057 base reserve",
        )?;
        Ok(RateSpec {
            q,
            traffic_prior: traffic,
            base: BaseReserve {
                watches: base_watches,
                instances: base_instances,
                files: base_files,
                memory: base_memory,
            },
        })
    }
}

pub(super) fn parse(prior: &Value, samples: &[Sample]) -> Result<Source> {
    require(
        prior.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-overlap/v1")
            && prior.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified D057 receipt",
    )?;
    require(
        prior.get("qualification").and_then(Value::as_str) == Some("none"),
        "wrong D057 qualification",
    )?;
    let capacity = object(prior, "capacity")?;
    require(
        capacity.get("frontier_sha256").and_then(Value::as_str) == Some(plan::PIN),
        "D057 frontier pin mismatch",
    )?;
    require(flag(capacity, "conditional")?, "unconditional D057 receipt")?;
    let device = field(capacity, "device_ns")?;
    let limits_in = object(capacity, "limits")?;
    let limits = Limits {
        watches: u128::from(field(limits_in, "watches")?),
        instances: u128::from(field(limits_in, "instances")?),
        queue: u128::from(field(limits_in, "queue")?),
        files: u128::from(field(limits_in, "files")?),
    };
    let windows = max_windows(samples)?;
    let rows_in = array(capacity, "rows")?;
    require(rows_in.len() == 40, "pair needs forty rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(rows_in.len());
    for input in rows_in {
        let dense = flag(input, "dense")?;
        let pb = field(input, "pb")?;
        let n = field(input, "n")?;
        let k = field(input, "k")?;
        require(k == 3, "pair requires three donors")?;
        require(
            plan::SIZES.contains(&u128::from(pb)) && SITE_COUNTS.contains(&n),
            "bad D057 row placement",
        )?;
        require(seen.insert((dense, pb, n)), "duplicate D057 row")?;
        let volumes = field(input, "volumes")?;
        let pack = u128::from(field(input, "pack_bytes")?);
        let key = u128::from(field(input, "key_bytes")?);
        let guarded_pack = u128::from(field(input, "guarded_pack_bytes")?);
        let guarded_keys = u128::from(field(input, "guarded_keys_bytes")?);
        require(
            guarded_pack == plan::guarded(pack)? && guarded_keys == plan::guarded(key)?,
            "bad D057 guarded sizes",
        )?;
        let resident = u128::from(field(input, "resident_budget")?);
        let low = field(input, "low_repairs_per_s")?;
        let high = field(input, "high_repairs_per_s")?;
        require(low <= high, "invalid D057 repair rates")?;
        let modes = object(input, "modes")?;
        let early = object(modes, "early")?;
        let early_cut = u128::from(field(early, "max_cut_ns")?);
        let early_total = u128::from(field(early, "max_total_ns")?);
        require(early_cut <= early_total, "bad D057 early window")?;
        let late = object(modes, "late")?;
        let late_cut = u128::from(field(late, "max_cut_ns")?);
        let late_total = u128::from(field(late, "max_total_ns")?);
        require(late_cut <= late_total, "bad D057 late window")?;
        let full_retry = add(
            mul(5, guarded_pack)?,
            add(
                mul(3, add(guarded_keys, GUARD_PAGES)?)?,
                add(mul(4, 4160)?, mul(128, u128::from(n))?)?,
            )?,
        )?;
        let cases_in = array(input, "cases")?;
        require(cases_in.len() == GROUP_SIZES.len(), "D057 case count")?;
        let draft = Draft {
            n,
            pack,
            guarded_pack,
            guarded_keys,
            early_total,
        };
        let mut cases = Vec::with_capacity(GROUP_SIZES.len());
        for (case_in, &expected) in cases_in.iter().zip(&GROUP_SIZES) {
            let size = field(case_in, "size")?;
            require(size == expected, "D057 case order")?;
            let inherited = flag(case_in, "d055_resources_fit")?;
            let clock = flag(case_in, "clock_fit")?;
            let free = optional(case_in, "free_bps")?.map(u128::from);
            let rates = object(case_in, "rates")?;
            let low_rate = draft.rate(rates, "low", low)?;
            let high_rate = draft.rate(rates, "high", high)?;
            cases.push(CaseInfo {
                size,
                g: u128::from(size),
                inherited,
                clock,
                free,
                low: low_rate,
                high: high_rate,
            });
        }
        let d = dense as usize;
        rows.push(RowInfo {
            dense,
            pb,
            n,
            volumes,
            pack,
            key,
            guarded_pack,
            guarded_keys,
            resident,
            low,
            high,
            full_retry,
            windows: Windows {
                shared: windows[d][1],
                serial: windows[d][0],
            },
            limits,
            cases,
        });
    }
    Ok(Source {
        device,
        limits,
        rows,
    })
}
