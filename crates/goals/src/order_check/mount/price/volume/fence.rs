//! D055 conditional cost screen for grouped immutable ownership proofs.
use crate::order_check::{Result, bad, require};
use qoredb_goals::order::sector::volume::fence::Limits;
use serde_json::{Value, json};
use std::collections::BTreeSet;

const SIZES: [u128; 12] = [1, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096, 8192];
const PACK_BYTES: u128 = 3_637_248;
const GROWTH_PAYLOAD_BPS: u128 = 100_000_000;
const VOLUME_BYTES: u128 = 4 * 4608 * 472;
const CHURN_DAILY_NUM: u128 = 11;
const CHURN_DAILY_DEN: u128 = 10_000;
const SECONDS_DAY: u128 = 86_400;
const RECHECK_SECONDS: u128 = 900;
const PUSH_BYTES: u128 = 128;
const PULL_BYTES: u128 = 64;
const WATCHES_PER_GROUP: u128 = 16;
const INSTANCES_PER_GROUP: u128 = 5;
const FILES_PER_GROUP: u128 = 13;
const RENEW_IDENTITY_BYTES: u128 = 32;
const WATCH_RESERVE_BYTES: u128 = 1024;
const INSTANCE_RESERVE_BYTES: u128 = 4096;

#[derive(Clone, Copy, Debug)]
struct Changes {
    growth: u128,
    total: u128,
}

fn add(a: u128, b: u128) -> Result<u128> {
    a.checked_add(b).ok_or_else(|| bad("fence cost overflow"))
}

fn mul(a: u128, b: u128) -> Result<u128> {
    a.checked_mul(b).ok_or_else(|| bad("fence cost overflow"))
}

fn ceil_div(a: u128, b: u128) -> Result<u128> {
    require(b > 0, "zero fence divisor")?;
    Ok(a.div_ceil(b))
}

fn to_u64(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("fence result exceeds JSON integer range"))
}

fn field(v: &Value, key: &str) -> Result<u64> {
    let n = v
        .get(key)
        .and_then(Value::as_u64)
        .ok_or_else(|| bad("missing unsigned fence field"))?;
    require(n > 0, "zero fence field")?;
    Ok(n)
}

fn optional(v: &Value, key: &str) -> Result<Option<u64>> {
    match v.get(key) {
        Some(x) if x.is_null() => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| bad("expected unsigned fence field")),
        None => Err(bad("missing fence field")),
    }
}

fn changes(volumes: u128, restore_bps: u128) -> Result<Changes> {
    let growth = ceil_div(GROWTH_PAYLOAD_BPS, VOLUME_BYTES)?;
    let churn = ceil_div(
        mul(volumes, CHURN_DAILY_NUM)?,
        CHURN_DAILY_DEN * SECONDS_DAY,
    )?;
    let restore = ceil_div(restore_bps, PACK_BYTES)?;
    let total = add(add(growth, churn)?, restore)?;
    Ok(Changes { growth, total })
}

fn case_memory(
    wide_map: u128,
    volumes: u128,
    watches: u128,
    instances: u128,
    n: u128,
) -> Result<u128> {
    let identity = mul(RENEW_IDENTITY_BYTES, volumes)?;
    let watch_reserve = mul(WATCH_RESERVE_BYTES, mul(watches, n)?)?;
    let instance_reserve = mul(INSTANCE_RESERVE_BYTES, mul(instances, n)?)?;
    add(
        add(wide_map, identity)?,
        add(watch_reserve, instance_reserve)?,
    )
}

fn adaptive_path(row: &Value) -> Result<&Value> {
    let paths = row
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing column paths"))?;
    let mut adaptive = paths
        .iter()
        .filter(|p| p.get("adaptive").and_then(Value::as_bool) == Some(true));
    let path = adaptive
        .next()
        .ok_or_else(|| bad("missing adaptive path"))?;
    require(adaptive.next().is_none(), "duplicate adaptive path")?;
    Ok(path)
}

fn effective_pass(path: &Value) -> Result<&Value> {
    let passes = path
        .get("passes")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing column passes"))?;
    let mut matching = passes.iter().filter(|p| {
        p.get("mode").and_then(Value::as_str) == Some("Effective")
            && p.get("width").and_then(Value::as_u64) == Some(512)
    });
    let pass = matching
        .next()
        .ok_or_else(|| bad("missing Effective 512 pass"))?;
    require(matching.next().is_none(), "duplicate Effective 512 pass")?;
    Ok(pass)
}

pub(in crate::order_check) fn compare(control: &Value, limits: &Limits) -> Result<Value> {
    require(
        control.get("schema").and_then(Value::as_str) == Some("qoredb-goals/verify-columns/v1")
            && control.get("verified").and_then(Value::as_bool) == Some(true),
        "wrong or unverified column receipt",
    )?;
    let capacity = control
        .get("capacity")
        .filter(|v| v.is_object())
        .ok_or_else(|| bad("missing column capacity receipt"))?;
    let device_ns = field(capacity, "device_ns")?;
    let frontier = capacity
        .get("frontier_sha256")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("missing frontier pin"))?;
    let inputs = capacity
        .get("rows")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("missing column rows"))?;
    require(!inputs.is_empty(), "empty column rows")?;
    let mut seen = BTreeSet::new();
    let mut rows = Vec::with_capacity(inputs.len());
    for input in inputs {
        let dense = input
            .get("dense")
            .and_then(Value::as_bool)
            .ok_or_else(|| bad("missing dense flag"))?;
        let pb = field(input, "pb")?;
        let n = field(input, "n")?;
        let budget_ns = field(input, "budget_ns")?;
        let volumes = u128::from(field(input, "volumes")?);
        let reload = u128::from(field(input, "reload_guarded_bytes")?);
        let restore = u128::from(field(input, "restore_bps")?);
        let budget = u128::from(field(input, "resident_budget")?);
        require(seen.insert((dense, pb, n)), "duplicate column row")?;
        let path = adaptive_path(input)?;
        let pass = effective_pass(path)?;
        let wide = u128::from(field(path, "wide_map_bytes")?);
        let requests = u128::from(field(pass, "requests_s")?);
        let base_pool = u128::from(field(pass, "pool")?);
        let live_checks = u128::from(field(pass, "live_checks_s_if_linear")?);
        let extra_opt = optional(pass, "extra_bps")?;
        let extra = extra_opt.map(u128::from);
        let n_u = u128::from(n);
        let ch = changes(volumes, restore)?;
        let push = mul(mul(PUSH_BYTES, n_u)?, ch.total)?;
        let pull = mul(mul(PULL_BYTES, n_u)?, requests)?;
        let second_growth = mul(ch.growth, reload)?;
        let recheck_all = mul(volumes, reload)?;
        let residual = extra.and_then(|b| b.checked_sub(push)).filter(|&x| x > 0);
        let max_group = residual.map(|b| b * RECHECK_SECONDS / reload);
        let restart_seconds = residual.map(|b| recheck_all.div_ceil(b));
        let lim_w = u128::from(limits.watches);
        let lim_i = u128::from(limits.instances);
        let lim_q = u128::from(limits.queue);
        let lim_f = u128::from(limits.files);
        let clock_fit = device_ns <= budget_ns;
        let mut cases = Vec::with_capacity(SIZES.len());
        for &size in &SIZES {
            let groups = ceil_div(volumes, size)?;
            let watches = ceil_div(mul(WATCHES_PER_GROUP, groups)?, n_u)?;
            let instances = ceil_div(mul(INSTANCES_PER_GROUP, groups)?, n_u)?;
            let files = add(ceil_div(mul(FILES_PER_GROUP, groups)?, n_u)?, 1)?;
            let queue_need = ceil_div(watches, instances)?;
            let group_bytes = mul(size, reload)?;
            let renew = ceil_div(group_bytes, RECHECK_SECONDS)?;
            let memory = case_memory(wide, volumes, watches, instances, n_u)?;
            let base_charge = add(push, renew)?;
            let pool = add(base_pool, base_charge)?;
            let traffic_fit = extra.is_some_and(|room| base_charge <= room);
            let memory_fit = memory <= budget;
            let limits_fit =
                watches <= lim_w && instances <= lim_i && queue_need <= lim_q && files <= lim_f;
            let resources_fit = traffic_fit && memory_fit && limits_fit;
            let full_second = add(base_charge, second_growth)?;
            let full_each = add(base_charge, mul(ch.total, group_bytes)?)?;
            let second_growth_fit = resources_fit && extra.is_some_and(|room| full_second <= room);
            let each_change_fit = resources_fit && extra.is_some_and(|room| full_each <= room);
            let free = extra.and_then(|room| room.checked_sub(base_charge));
            let max_refresh = free.map(|room| room * 1_000_000 / group_bytes);
            let joint_device = resources_fit && clock_fit;
            cases.push(json!({
                "size": to_u64(size)?,
                "groups": to_u64(groups)?,
                "watches": to_u64(watches)?,
                "instances": to_u64(instances)?,
                "files": to_u64(files)?,
                "memory": to_u64(memory)?,
                "renew_bps": to_u64(renew)?,
                "pool": to_u64(pool)?,
                "traffic_fit":traffic_fit,"memory_fit":memory_fit,"limits_fit":limits_fit,
                "max_extra_rechecks_per_million_s":max_refresh,
                "resources_fit": resources_fit,
                "joint_device": joint_device,
                "second_growth_fit": second_growth_fit,
                "each_change_fit": each_change_fit,
            }));
        }
        rows.push(json!({
            "dense": dense,
            "n": n,
            "pb": pb,
            "volumes": to_u64(volumes)?,
            "requests_s": to_u64(requests)?,
            "base_pool": to_u64(base_pool)?,
            "extra_bps": extra_opt,
            "wide_map_bytes": to_u64(wide)?,
            "live_checks_s": to_u64(live_checks)?,
            "changes_s": to_u64(ch.total)?,
            "push_bps": to_u64(push)?,
            "pull_bps": to_u64(pull)?,
            "second_growth_bps": to_u64(second_growth)?,
            "recheck_all_bytes": to_u64(recheck_all)?,
            "min_restart_seconds_at_margin":restart_seconds,
            "max_group_for_traffic":max_group,
            "cases": cases,
        }));
    }
    Ok(json!({
        "rows": rows,
        "device_ns": device_ns,
        "frontier_sha256": frontier,
        "assumptions": [
            "Independent D055 screen over the verified D054 receipt: adaptive path, Effective work, 512 B reads only. The D054 joint clock and six inherited traffic screens are unchanged; extra_bps is the exact inherited allowance and no audit credit is granted.",
            "Old holder checks are the inherited double pre/post walk. Optimistic pull adds 64 B per site per request. Push charges 128 B per site per ownership change, with changes/s = ceil(100 MB/s/(4*4608*472)) + ceil(volumes*11/(10000*86400)) + ceil(restore_bps/3637248).",
            "A second opening scan at growth adds growth*reload_guarded_bytes. One full group proof is rechecked every 900 s at size*reload_guarded_bytes, in addition to full audit and urgent restoration. Rechecking one whole group for every change per second is charged separately and in u128; recheck_all_bytes is one guarded reload of every volume, such as restart or signal recovery, and grants no credit.",
            "Restart, signal recovery, interrupted switches, stale grants, missing observation and unsafe re-entry require revalidation against original bindings; new bytes need verified initial binding and an owner restart never authorises absence or grants same-bytes credit.",
            "Grouping immutable volumes per proof is a sensitivity only. Sizes are powers of two from 1 to 8192; groups=ceil(volumes/size). Assume 5 pack roles on distinct sites and 3 co-located key/root roles: per-site watches=ceil(16*groups/n), instances=ceil(5*groups/n), files=ceil(13*groups/n)+1 for five queues, eight held files and one epoll fd. Limits are unchanged observed maxima, not claimed capacity. Queue capacity assumes at most one coalesced pending event per watched path on an instance, so ceil(watches/instances) must not exceed limits.queue.",
            "Memory keeps D054 wide_map_bytes unchanged with original stamp estimates and gives no shrink credit, then adds 32 B per volume renewal root identity plus 1 KiB per watch and 4 KiB per inotify instance across the fleet as explicit sensitivities. These are not claims about allocator, kernel, file table or actual OS cost.",
            "Sample twelve group sizes. The traffic bound and restart time are alternative uses of the post-push allowance. Extra rechecks per million seconds reserve the first group recheck. No distributed invalidation or kernel memory limit is proven."
        ],
    }))
}

#[cfg(test)]
mod tests;
