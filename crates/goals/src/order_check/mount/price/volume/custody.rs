//! D056 conditional custody ledger over independently verified D055/D054 receipts.
use super::super::plan::{self, add, ceil_div, mul};
use crate::order_check::{Result, bad, require};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const SIZES: [u64; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const PAYLOAD_BPS: u128 = 100_000_000;
const COLD_EQUIV_DEN: u128 = 8_699_904;
const PAGE_BYTES: u128 = 4160;
const GUARD_BYTES: u128 = 64;
const GUARD_STEP: u128 = 4096;
const ROOT_PAGES: u128 = 2;
const JOURNAL_PAGES: u128 = 2;
const TEMP_WATCHES: u128 = 16;
const TEMP_INSTANCES: u128 = 2;
const TEMP_FILES: u128 = 6;
const TEMP_MEMORY: u128 = 32 * 1024 * 1024;
const PRIVATE_PACKS: u128 = 2;
const REOPEN_PACKS: u128 = 1;
const RETRY_PACKS: u128 = 5;
const PUSH_BYTES: u128 = 128;
const MILLION: u128 = 1_000_000;

#[derive(Clone, Copy, Debug)]
struct Limits {
    watches: u128,
    instances: u128,
    queue: u128,
    files: u128,
}

fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("custody result exceeds JSON integer range"))
}

fn opt_u64(value: Option<u128>) -> Result<Option<u64>> {
    value.map(to_u64).transpose()
}

fn field(v: &Value, key: &str) -> Result<u64> {
    let n = v
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned custody field"))?;
    require(n > 0, "zero custody field")?;
    Ok(n)
}

fn optional(v: &Value, key: &str) -> Result<Option<u64>> {
    match v.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned custody field")),
        None => Err(bad("missing custody field")),
    }
}

fn flag(v: &Value, key: &str) -> Result<bool> {
    v.get(key)
        .and_then(Value::as_bool)
        .ok_or_else(|| bad("missing custody boolean"))
}

fn object<'a>(v: &'a Value, key: &str) -> Result<&'a Value> {
    v.get(key)
        .filter(|x| x.is_object())
        .ok_or_else(|| bad("missing custody object"))
}

fn array<'a>(v: &'a Value, key: &str) -> Result<&'a Vec<Value>> {
    v.get(key)
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing custody array"))
}

fn repairs(
    restore_bps: u128,
    restore_io_bps: u128,
    cold_archive_bps: u128,
    pack: u128,
) -> Result<(u128, u128)> {
    let delta = plan::sub(restore_io_bps, restore_bps)?;
    let cold_equiv = ceil_div(mul(PAYLOAD_BPS, pack)?, COLD_EQUIV_DEN)?;
    let numerator = mul(mul(delta, 5)?, cold_equiv)?;
    let denominator = mul(cold_archive_bps, pack)?;
    require(denominator > 0, "zero custody rate denominator")?;
    let low = numerator / denominator;
    let high = ceil_div(restore_bps, pack)?;
    Ok((low, high))
}

fn fit(resources: bool, free: Option<u128>, cost: u128) -> bool {
    resources && free.is_some_and(|room| cost <= room)
}

fn margin(resources: bool, free: Option<u128>, cost: u128) -> Option<u128> {
    if !resources {
        return None;
    }
    free.and_then(|room| room.checked_sub(cost))
}

fn per_million(room: Option<u128>, bytes: u128) -> Result<Option<u64>> {
    require(bytes > 0, "zero custody retry charge")?;
    room.map(|available| to_u64(mul(available, MILLION)? / bytes))
        .transpose()
}

pub(in crate::order_check) fn compare(fence: &Value, columns: &Value) -> Result<Value> {
    require(
        fence.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-fence/v1")
            && fence.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified fence receipt",
    )?;
    require(
        columns.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-columns/v1")
            && columns.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified column receipt",
    )?;
    require(
        fence["qualification"] == "none" && columns["qualification"] == "none",
        "wrong custody qualification",
    )?;
    let columns_pin = columns
        .get("report_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing column report pin"))?;
    let linked_pin = fence
        .get("columns_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing linked column pin"))?;
    require(columns_pin == linked_pin, "custody column pin mismatch")?;

    let fcap = object(fence, "capacity")?;
    let ccap = object(columns, "capacity")?;
    let fpin = fcap
        .get("frontier_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing fence frontier pin"))?;
    let cpin = ccap
        .get("frontier_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing column frontier pin"))?;
    require(
        fpin == cpin && fpin == plan::PIN,
        "custody frontier pin mismatch",
    )?;
    let device = field(fcap, "device_ns")?;
    require(
        device == field(ccap, "device_ns")?,
        "custody device clock mismatch",
    )?;

    let limits_obj = object(fence, "limits")?;
    let limits = Limits {
        watches: u128::from(field(limits_obj, "watches")?),
        instances: u128::from(field(limits_obj, "instances")?),
        queue: u128::from(field(limits_obj, "queue")?),
        files: u128::from(field(limits_obj, "files")?),
    };

    let histories = array(columns, "histories")?;
    require(histories.len() == 2, "custody needs two column histories")?;
    let mut keys = BTreeMap::new();
    let mut pack = None;
    for history in histories {
        let dense = flag(history, "dense")?;
        let key_bytes = u128::from(field(history, "keys")?);
        let history_pack = u128::from(field(history, "pack")?);
        match pack {
            Some(first) => require(first == history_pack, "custody pack mismatch")?,
            None => pack = Some(history_pack),
        }
        require(
            keys.insert(dense, key_bytes).is_none(),
            "duplicate custody profile",
        )?;
    }
    let pack = pack.ok_or_else(|| bad("missing custody pack"))?;
    require(
        keys.len() == 2 && keys.contains_key(&false) && keys.contains_key(&true),
        "custody history profiles",
    )?;

    let frows = array(fcap, "rows")?;
    let crows = array(ccap, "rows")?;
    require(
        frows.len() == 40 && crows.len() == 40,
        "custody needs forty rows",
    )?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(frows.len());

    for (frow, crow) in frows.iter().zip(crows) {
        let dense = flag(frow, "dense")?;
        let pb = field(frow, "pb")?;
        let n = field(frow, "n")?;
        let volumes = field(frow, "volumes")?;
        require(
            flag(crow, "dense")? == dense
                && field(crow, "pb")? == pb
                && field(crow, "n")? == n
                && field(crow, "volumes")? == volumes,
            "custody rows differ or reorder",
        )?;
        require(field(crow, "k")? == 3, "custody requires three donors")?;
        let n_u = u128::from(n);
        require(n > 5, "custody needs five roles and a spare")?;
        require(
            seen.insert((dense, pb, n)),
            "duplicate custody row identity",
        )?;
        require(
            plan::SIZES.contains(&u128::from(pb))
                && [6, 8, 12, 16, 24, 32, 48, 64, 96, 128].contains(&n),
            "custody placement",
        )?;

        let extra = optional(frow, "extra_bps")?.map(u128::from);
        let push = u128::from(field(frow, "push_bps")?);
        let wide = u128::from(field(frow, "wide_map_bytes")?);
        let restore_bps = u128::from(field(crow, "restore_bps")?);
        let restore_io_bps = u128::from(field(crow, "restore_io_bps")?);
        let cold_archive_bps = u128::from(field(crow, "cold_archive_bps")?);
        let budget_ns = field(crow, "budget_ns")?;
        let resident = u128::from(field(crow, "resident_budget")?);
        let key_bytes = *keys
            .get(&dense)
            .ok_or_else(|| bad("missing custody profile"))?;
        let (low, high) = repairs(restore_bps, restore_io_bps, cold_archive_bps, pack)?;
        require(
            low <= high && pack.is_multiple_of(GUARD_STEP) && key_bytes.is_multiple_of(GUARD_STEP),
            "invalid custody rates or pages",
        )?;

        let guarded_pack = plan::guarded(pack)?;
        let guarded_keys = plan::guarded(key_bytes)?;
        let guard_blocks = pack / GUARD_STEP;
        let guard_sensitivity = mul(4, mul(guard_blocks, GUARD_BYTES)?)?;
        let root_auth = mul(ROOT_PAGES, PAGE_BYTES)?;
        let journal = mul(JOURNAL_PAGES, PAGE_BYTES)?;
        let live_event = add(add(guard_sensitivity, root_auth)?, journal)?;
        let live_low = mul(low, live_event)?;
        let live_high = mul(high, live_event)?;
        let keys_low = mul(low, guarded_keys)?;
        let keys_high = mul(high, guarded_keys)?;
        let spare_num = plan::sub(n_u, 5)?;
        let sites_den = plan::sub(n_u, 1)?;
        let pack_low = ceil_div(mul(mul(low, guarded_pack)?, spare_num)?, sites_den)?;
        let pack_high = ceil_div(mul(mul(high, guarded_pack)?, spare_num)?, sites_den)?;
        let full_low = add(live_low, add(keys_low, pack_low)?)?;
        let full_high = add(live_high, add(keys_high, pack_high)?)?;
        // Canonical copy changes for role zero, or role one with zero withheld.
        let copied = add(mul(n_u, guarded_keys)?, mul(spare_num, guarded_pack)?)?;
        let switch = |count, live| add(live, ceil_div(mul(count, copied)?, mul(5, sites_den)?)?);
        let switch_low = switch(low, live_low)?;
        let switch_high = switch(high, live_high)?;
        let private_bytes = mul(PRIVATE_PACKS, guarded_pack)?;
        let private_low = mul(low, private_bytes)?;
        let private_high = mul(high, private_bytes)?;
        let reopen_bytes = mul(REOPEN_PACKS, guarded_pack)?;
        let reopen_low = mul(low, reopen_bytes)?;
        let reopen_high = mul(high, reopen_bytes)?;
        let live_private_low = add(live_low, private_low)?;
        let live_private_high = add(live_high, private_high)?;
        let live_reopen_low = add(live_low, reopen_low)?;
        let live_reopen_high = add(live_high, reopen_high)?;
        let retry = add(
            add(mul(RETRY_PACKS, guarded_pack)?, mul(4, PAGE_BYTES)?)?,
            mul(PUSH_BYTES, n_u)?,
        )?;
        let clock_fit = device <= budget_ns;
        let temp_memory = mul(TEMP_MEMORY, n_u)?;
        let cases_in = array(frow, "cases")?;
        require(cases_in.len() == SIZES.len(), "custody needs twelve cases")?;
        let mut cases = Vec::with_capacity(cases_in.len());
        for (input, &expected) in cases_in.iter().zip(&SIZES) {
            let size = field(input, "size")?;
            require(size == expected, "custody case order")?;
            let d055_fit = flag(input, "resources_fit")?;
            let watches = u128::from(field(input, "watches")?);
            let instances = u128::from(field(input, "instances")?);
            let files = u128::from(field(input, "files")?);
            let memory = u128::from(field(input, "memory")?);
            require(memory >= wide, "custody lost D055 wide memory")?;
            let renew = u128::from(field(input, "renew_bps")?);
            let free =
                extra.and_then(|room| room.checked_sub(push).and_then(|x| x.checked_sub(renew)));
            let w_head = add(watches, TEMP_WATCHES)?;
            let i_head = add(instances, TEMP_INSTANCES)?;
            let f_head = add(files, TEMP_FILES)?;
            let queue_head = ceil_div(w_head, i_head)?.max(8);
            let mem_head = add(memory, temp_memory)?;
            let headroom_limits = w_head <= limits.watches
                && i_head <= limits.instances
                && queue_head <= limits.queue
                && f_head <= limits.files;
            let headroom_memory = mem_head <= resident;
            let headroom_fit = headroom_limits && headroom_memory;
            let resources_fit = d055_fit && headroom_fit && free.is_some();
            let live_low_fit = fit(resources_fit, free, live_low);
            let live_high_fit = fit(resources_fit, free, live_high);
            let full_low_fit = fit(resources_fit, free, full_low);
            let full_high_fit = fit(resources_fit, free, full_high);
            let live_margin_low = margin(resources_fit, free, live_low);
            let live_margin_high = margin(resources_fit, free, live_high);
            let failed_low = per_million(live_margin_low, retry)?;
            let failed_high = per_million(live_margin_high, retry)?;
            let extra_packs = u128::from(size - 1);
            let grouped_event = mul(extra_packs, guarded_pack)?;
            let grouped_low = mul(low, grouped_event)?;
            let grouped_high = mul(high, grouped_event)?;
            let grouped_live_low = add(live_low, grouped_low)?;
            let grouped_live_high = add(live_high, grouped_high)?;
            let mut case = json!({
                "size": size,
                "watches": to_u64(watches)?,
                "instances": to_u64(instances)?,
                "files": to_u64(files)?,
                "memory": to_u64(memory)?,
                "renew_bps": to_u64(renew)?,
                "d055_resources_fit": d055_fit,
                "temporary_watches": to_u64(TEMP_WATCHES)?,
                "temporary_instances": to_u64(TEMP_INSTANCES)?,
                "temporary_descriptors": to_u64(TEMP_FILES)?,
                "temporary_memory_bytes": to_u64(temp_memory)?,
                "watches_with_headroom": to_u64(w_head)?,
                "instances_with_headroom": to_u64(i_head)?,
                "files_with_headroom": to_u64(f_head)?,
                "queue_with_headroom": to_u64(queue_head)?,
                "memory_with_headroom": to_u64(mem_head)?,
                "headroom_limits_fit": headroom_limits,
                "headroom_memory_fit": headroom_memory,
                "headroom_fit": headroom_fit,
                "resources_fit": resources_fit,
                "clock_fit": clock_fit,
                "joint_device": live_high_fit && clock_fit,
                "free_bps": opt_u64(free)?,
                "live_low_fit": live_low_fit,
                "live_high_fit": live_high_fit,
                "full_low_fit": full_low_fit,
                "full_high_fit": full_high_fit,
                "switch_low_fit":fit(resources_fit,free,switch_low),
                "switch_high_fit":fit(resources_fit,free,switch_high),
                "live_margin_low_bps": opt_u64(live_margin_low)?,
                "live_margin_high_bps": opt_u64(live_margin_high)?,
                "live_private_low_fit":fit(resources_fit,free,live_private_low),
                "live_private_high_fit":fit(resources_fit,free,live_private_high),
                "live_reopen_low_fit":fit(resources_fit,free,live_reopen_low),
                "live_reopen_high_fit":fit(resources_fit,free,live_reopen_high),
                "failed_handoff_bytes": to_u64(retry)?,
                "failed_handoffs_per_million_s_low": failed_low,
                "failed_handoffs_per_million_s_high": failed_high,
                "grouped_live_low_fit": fit(resources_fit, free, grouped_live_low),
                "grouped_live_high_fit": fit(resources_fit, free, grouped_live_high),
            });
            case["grouped_extra_low_bps"] = json!(to_u64(grouped_low)?);
            case["grouped_extra_high_bps"] = json!(to_u64(grouped_high)?);
            cases.push(case);
        }
        let charges = json!({
            "live_low_bps":to_u64(live_low)?,"live_high_bps":to_u64(live_high)?,
            "full_low_keys_bps":to_u64(keys_low)?,"full_high_keys_bps":to_u64(keys_high)?,
            "full_low_pack_bps":to_u64(pack_low)?,"full_high_pack_bps":to_u64(pack_high)?,
            "full_low_bps":to_u64(full_low)?,"full_high_bps":to_u64(full_high)?,
            "switch_low_bps":to_u64(switch_low)?,"switch_high_bps":to_u64(switch_high)?,
            "live_private_low_bps":to_u64(live_private_low)?,"live_private_high_bps":to_u64(live_private_high)?,
            "live_reopen_low_bps":to_u64(live_reopen_low)?,"live_reopen_high_bps":to_u64(live_reopen_high)?
        });
        rows.push(json!({
            "dense": dense,
            "pb": pb,
            "n": n,
            "k": field(crow, "k")?,
            "volumes": volumes,
            "extra_bps": opt_u64(extra)?,
            "push_bps": to_u64(push)?,
            "wide_map_bytes": to_u64(wide)?,
            "restore_bps": to_u64(restore_bps)?,
            "restore_io_bps": to_u64(restore_io_bps)?,
            "cold_archive_bps": to_u64(cold_archive_bps)?,
            "budget_ns": budget_ns,
            "resident_budget": to_u64(resident)?,
            "pack_bytes": to_u64(pack)?,
            "key_bytes": to_u64(key_bytes)?,
            "guarded_pack_bytes": to_u64(guarded_pack)?,
            "guarded_keys_bytes": to_u64(guarded_keys)?,
            "live_extra_bytes": to_u64(live_event)?,
            "surviving_pack_numerator": to_u64(spare_num)?,
            "surviving_pack_denominator": to_u64(sites_den)?,
            "low_repairs_per_s": to_u64(low)?,
            "high_repairs_per_s": to_u64(high)?,
            "clock_fit": clock_fit,
            "charges":charges,
            "cases": cases,
        }));
    }

    Ok(json!({
        "rows": rows,
        "device_ns": device,
        "frontier_sha256": plan::PIN,
        "limits": {
            "watches": to_u64(limits.watches)?,
            "instances": to_u64(limits.instances)?,
            "queue": to_u64(limits.queue)?,
            "files": to_u64(limits.files)?,
        },
        "pack_bytes": to_u64(pack)?,
        "conditional": true,
        "grouped_reread_modelled": true,
        "grouped_reread_implemented": false,
        "assumptions": [
            "Conditional D056 custody ledger over independently verified D055 fence and D054 column receipts. The same three verified donor reads and one target readback are paid already in both arms; no audit credit is granted and no grouping is forced.",
            "Live additionally charges per event 4*(P/4096)*64 B guard sensitivity plus 2*4160 B root authorization and 2*4160 B selection journal pages. Full charges the same Live additions plus guarded key bytes and the aggregate ceiling of guarded pack bytes times (n-5)/(n-1) surviving non-donor packs per event under balanced support, with one spare except when the second withheld site is among the other four roles; P and key bytes come from the verified D054 histories, with key bytes per profile.",
            "Rates are low=floor((restore_io_bps-restore_bps)*5*ceil(100000000*P/8699904)/(cold_archive_bps*P)), a proportional cold-readback sensitivity, and high=ceil(restore_bps/P), a conservative all-repair sensitivity, not an actual workload.",
            "Keep D055 push, wide map, 900 s recovery and all six inherited screens. Reserve another 16 watches, 2 instances, 6 descriptors and 32 MiB per site. Price at least 8 events per queue, or the ceiling of watches/instances if larger. Missing or overdrawn margins grant no credit.",
            "Live assumes unchanged root/key selection. Switch prices a hypothetical Full fallback only where repair changes that selection: role zero or role one with zero withheld. No such transition is credited to the implementation.",
            "Private copy adds two guarded packs; reopening and checking adds one. A failed attempt costs five guarded packs (donors, write, readback), four guarded pages and 128*n push bytes. joint_device intersects live_high_fit with the inherited clock, not a product verdict.",
            "Group amplification separately models rereading a grouped pack as a unit on a dispersed repair with (size-1) more guarded packs per event. It is a flagged sensitivity only, not implemented and not credited in the base ledger; polling, media, kernel, distributed ownership and actual failed-handoff claims remain conditional."
        ],
    }))
}

#[cfg(test)]
mod tests;
