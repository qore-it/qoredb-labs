use super::super::super::plan::{self, add, mul};
use super::prior::{self, RowDraft, array, field, flag, object, optional};
use super::*;
use crate::order_check::require;
use serde_json::Value;
use std::collections::BTreeSet;

fn max_windows(samples: &[Sample]) -> Result<[[Window; 2]; 2]> {
    let mut out = [[Window::default(); 2]; 2];
    let mut seen = [[false; 2]; 2];
    for sample in samples {
        let cut_ns = u128::from(sample.cut_ns);
        let selector_ns = u128::from(sample.selector_ns);
        let cleanup_ns = u128::from(sample.cleanup_ns);
        let occupied_ns = u128::from(sample.occupied_ns);
        let foreground_ns = u128::from(sample.foreground_ns);
        let total_ns = u128::from(sample.total_ns);
        require(
            cut_ns > 0
                && selector_ns > 0
                && cleanup_ns > 0
                && occupied_ns > 0
                && foreground_ns > 0
                && total_ns > 0
                && cut_ns <= selector_ns
                && selector_ns <= foreground_ns
                && foreground_ns <= total_ns
                && selector_ns <= occupied_ns
                && occupied_ns <= total_ns
                && cleanup_ns <= occupied_ns,
            "bad retirement sample window",
        )?;
        let d = sample.dense as usize;
        let m = sample.queued as usize;
        seen[d][m] = true;
        let cell = &mut out[d][m];
        cell.cut_ns = cell.cut_ns.max(cut_ns);
        cell.selector_ns = cell.selector_ns.max(selector_ns);
        cell.cleanup_ns = cell.cleanup_ns.max(cleanup_ns);
        cell.occupied_ns = cell.occupied_ns.max(occupied_ns);
        cell.foreground_ns = cell.foreground_ns.max(foreground_ns);
        cell.total_ns = cell.total_ns.max(total_ns);
    }
    require(
        seen.iter().flatten().all(|x| *x),
        "missing retirement sample profile or mode",
    )?;
    Ok(out)
}

pub(super) fn parse(prior_in: &Value, samples: &[Sample]) -> Result<Source> {
    require(
        prior_in.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-pair/v1")
            && prior_in.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified D058 receipt",
    )?;
    require(
        prior_in.get("qualification").and_then(Value::as_str) == Some("none"),
        "wrong D058 qualification",
    )?;
    let capacity = object(prior_in, "capacity")?;
    require(
        capacity.get("frontier_sha256").and_then(Value::as_str) == Some(plan::PIN),
        "D058 frontier pin mismatch",
    )?;
    require(flag(capacity, "conditional")?, "unconditional D058 receipt")?;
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
    require(rows_in.len() == 40, "retirement needs forty rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(rows_in.len());
    for input in rows_in {
        let dense = flag(input, "dense")?;
        let pb = field(input, "pb")?;
        let n = field(input, "n")?;
        let k = field(input, "k")?;
        require(k == 3, "D058 requires three donors")?;
        require(
            plan::SIZES.contains(&u128::from(pb)) && SITE_COUNTS.contains(&n),
            "bad D058 row placement",
        )?;
        require(seen.insert((dense, pb, n)), "duplicate D058 row")?;
        let volumes = field(input, "volumes")?;
        let pack = u128::from(field(input, "pack_bytes")?);
        let key = u128::from(field(input, "key_bytes")?);
        let guarded_pack = u128::from(field(input, "guarded_pack_bytes")?);
        let guarded_keys = u128::from(field(input, "guarded_keys_bytes")?);
        require(
            guarded_pack == plan::guarded(pack)? && guarded_keys == plan::guarded(key)?,
            "bad D058 guarded sizes",
        )?;
        let resident = u128::from(field(input, "resident_budget")?);
        let low = field(input, "low_repairs_per_s")?;
        let high = field(input, "high_repairs_per_s")?;
        require(low <= high, "invalid D058 repair rates")?;
        let full_retry = add(
            mul(5, guarded_pack)?,
            add(
                mul(3, add(guarded_keys, GUARD_PAGES)?)?,
                add(mul(4, 4160)?, mul(128, u128::from(n))?)?,
            )?,
        )?;
        require(
            u128::from(field(input, "full_retry_bytes")?) == full_retry,
            "D058 full retry mismatch",
        )?;
        let modes = object(input, "modes")?;
        let shared_window = prior::d058_window(object(modes, "shared")?)?;
        let _ = prior::d058_window(object(modes, "serial")?)?;
        let draft = RowDraft {
            n,
            pack,
            key,
            guarded_pack,
            guarded_keys,
            volumes,
            resident,
            full_retry,
            limits,
            shared: shared_window,
        };
        let cases_in = array(input, "cases")?;
        require(cases_in.len() == GROUP_SIZES.len(), "D058 case count")?;
        let mut cases = Vec::with_capacity(cases_in.len());
        for (case_in, &expected_size) in cases_in.iter().zip(&GROUP_SIZES) {
            let size = field(case_in, "size")?;
            require(size == expected_size, "D058 case order")?;
            let inherited = flag(case_in, "d055_resources_fit")?;
            let clock = flag(case_in, "clock_fit")?;
            let free = optional(case_in, "free_bps")?.map(u128::from);
            let rates = object(case_in, "rates")?;
            let g = u128::from(size);
            let (low_rate, low_base) =
                prior::parse_rate(object(rates, "low")?, low, free, inherited, g, &draft)?;
            let (high_rate, high_base) =
                prior::parse_rate(object(rates, "high")?, high, free, inherited, g, &draft)?;
            if let (Some(low), Some(high)) = (low_base, high_base) {
                require(low == high, "D058 base reserve drift")?;
            }
            cases.push(CaseInfo {
                size,
                g,
                inherited,
                clock,
                free,
                low: low_rate,
                high: high_rate,
            });
        }
        let row_windows = windows[dense as usize];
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
            windows: row_windows,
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
