//! Offline D049 price verifier for indexed outcome archive custody.
use crate::order_check::{Result, bad, require};
use qoredb_goals::order::wave::{SHAPES, Shape};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub(in crate::order_check) mod generation;
mod model;
mod plan;
mod routing;
mod screens;
pub(in crate::order_check) mod sector;
#[cfg(test)]
mod tests;
pub(in crate::order_check) mod volume;

const FRONTIER_PLAN: &[u8] = include_bytes!("../../../../../docs/research/frontier-plan.json");

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Input {
    pub shape: Shape,
    pub useful: u64,
    pub bytes: u64,
    pub hits: u64,
    pub pages: u64,
}

fn num(value: u128) -> Result<u64> {
    u64::try_from(value).map_err(|_| bad("price result exceeds JSON integer range"))
}

fn screen_value(screen: &screens::Screens) -> Result<Value> {
    let mut resources = Map::new();
    for row in &screen.resources {
        resources.insert(
            row.name.to_string(),
            json!({
                "demand_bps": num(row.demand)?,
                "capacity_bps": num(row.capacity)?,
                "fits": row.fits,
                "headroom_bps": num(row.headroom)?,
                "shortfall_bps": num(row.shortfall)?,
                "ratio_ppm": num(row.ratio_ppm)?,
            }),
        );
    }
    let failed: Vec<&str> = screen.failed.clone();
    Ok(json!({
        "resources": Value::Object(resources),
        "bottleneck": screen.bottleneck,
        "failed_screens": failed,
        "resource_fit": screen.resource_fit,
        "min_common_provision_ppm": num(screen.min_ppm)?,
    }))
}

fn sensitivity_value(
    evaluation: &routing::Eval,
    screens: &screens::Screens,
    timing_device: bool,
    timing_probe: bool,
) -> Result<Value> {
    let failed: Vec<&str> = screens.failed.clone();
    Ok(json!({
        "point_demand_bps": num(evaluation.point_bps)?,
        "queries_bps": num(evaluation.queries)?,
        "pool_demand_bps": num(evaluation.pool)?,
        "source_demand_bps": num(evaluation.source)?,
        "min_common_provision_ppm": num(screens.min_ppm)?,
        "resource_fit": screens.resource_fit,
        "bottleneck": screens.bottleneck,
        "failed_screens": failed,
        "joint_fit_device_ns": screens.resource_fit && timing_device,
        "joint_fit_probe_32000_ns": screens.resource_fit && timing_probe,
    }))
}

struct RowParts<'a> {
    input: &'a Input,
    p: &'a plan::Plan,
    pb: u128,
    pl: model::Placement,
    base: &'a model::Base,
    rep: &'a routing::Repair,
    cb: &'a routing::CostBase,
    point: &'a routing::PointRates,
    eval: &'a routing::Eval,
    screens: &'a screens::Screens,
    zero_eval: &'a routing::Eval,
    zero_screens: &'a screens::Screens,
    ideal_eval: &'a routing::Eval,
    ideal_screens: &'a screens::Screens,
    payload: u64,
    device_ns: u64,
    budget_ns: u64,
    weekly_bps: u128,
    weekly: &'a screens::Screens,
}

fn row_value(parts: RowParts<'_>) -> Result<Value> {
    let RowParts {
        input,
        p,
        pb,
        pl,
        base,
        rep,
        cb,
        point,
        eval,
        screens,
        zero_eval,
        zero_screens,
        ideal_eval,
        ideal_screens,
        payload,
        device_ns,
        budget_ns,
        weekly_bps,
        weekly,
    } = parts;
    let timing_device = device_ns <= budget_ns;
    let timing_probe = p.probe_ns <= u128::from(budget_ns);
    let shape = serde_json::to_value(input.shape)?;
    let factor_num = pl.factor_num()?;
    Ok(json!({
        "shape": shape,
        "pb": num(pb)?,
        "placement": {
            "kind": pl.kind_name(),
            "n": num(pl.n)?,
            "k": num(pl.k)?,
            "shards": num(pl.shards())?,
            "withholding": pl.withholding(),
            "slow_pct": num(model::SLOW_PCT)?,
            "coded_page_factor": {
                "numerator": num(factor_num)?,
                "denominator": num(pl.n)?,
            },
        },
        "point": {
            "payload_bytes": payload,
            "q_per_s": num(point.q)?,
            "hits": input.hits,
            "pages": input.pages,
            "actual_bps": num(point.actual)?,
            "zero_cost_map_root_bps": num(point.zero_map_root)?,
            "ideal_one_body_page_free_routes_bps": num(point.ideal_one_body)?,
        },
        "timing": {
            "device_ns": device_ns,
            "probe_ns": num(p.probe_ns)?,
            "budget_ns": budget_ns,
            "device_fits": timing_device,
            "probe_fits": timing_probe,
        },
        "rates": {
            "b_bps": num(base.b)?,
            "d_bps": num(base.d)?,
            "borrow_bps": num(base.borrow)?,
            "root_copy_bps": num(base.root_copy)?,
            "hot_write_4d_bps": num(base.hot_write)?,
            "hot_verify_2d_bps": num(base.hot_verify)?,
            "conversion_d_bps": num(base.conversion)?,
            "subscriber_4b_bps": num(base.subscriber)?,
            "abandoned_each_bps": num(base.abandoned)?,
            "relocation_erasure_rate_bps": num(base.rewrite)?,
            "range_guarded_bps": num(cb.range)?,
            "ranked_borrow_bps": num(cb.ranked)?,
        },
        "storage": {
            "total_seconds": num(base.total_seconds)?,
            "cold_seconds": num(base.cold_seconds)?,
            "hot_one_copy_bytes": num(base.hot_one_copy)?,
            "hot_four_copies_bytes": num(base.hot_four_copies)?,
            "fragment_bytes_per_archive": num(base.fragment_bytes)?,
            "fragment_rate_bps": num(base.fragment_rate)?,
            "borrow_share_bps": num(base.borrow_share)?,
            "cold_share_rate_bps": num(base.cold_share_rate)?,
            "cold_data_rate_bps": num(base.cold_data_rate)?,
            "cold_root_rate_bps": num(base.cold_root_rate)?,
            "cold_total_rate_bps": num(base.cold_total_rate)?,
            "cold_data_inventory_bytes": num(base.cold_data_inventory)?,
            "cold_root_inventory_bytes": num(base.cold_root_inventory)?,
            "per_site_data_inventory_bytes": num(base.per_site_data_inventory)?,
            "per_site_root_inventory_bytes": num(base.per_site_root_inventory)?,
            "per_site_cold_inventory_bytes": num(base.per_site_cold_inventory)?,
            "total_stored_inventory_bytes": num(base.total_stored_inventory)?,
            "audit_full_storage_bps": num(base.audit)?,
            "hot_audit_own_bps": num(base.hot_audit_own)?,
            "cold_audit_own_bps": num(base.cold_audit_own)?,
            "hot_repair_bps": num(base.hot_repair)?,
            "c_data_bps": num(base.c_data)?,
            "c_root_bps": num(base.c_root)?,
        },
        "repair": {
            "weekly_only_bps":num(weekly_bps)?,
            "first_unit_bps":num(model::FIRST_UNIT_BPS)?,
            "reserved_restore_bps":num(plan::add(base.hot_repair,rep.writes)?)?,
            "scheme": rep.scheme,
            "donors_available": num(pl.donors())?,
            "fast_available": pl.fast_available().map(num).transpose()?,
            "slow_pct": num(model::SLOW_PCT)?,
            "slow_data_probability_ppm": num(rep.slow_data_ppm)?,
            "slow_root_probability_ppm": num(rep.slow_root_ppm)?,
            "probability_denominator": num(rep.probability_den)?,
            "slow_data_bps": num(rep.slow_data)?,
            "slow_root_bps": num(rep.slow_root)?,
            "fast_data_each_bps": num(rep.fast_data_each)?,
            "fast_root_each_bps": num(rep.fast_root_each)?,
            "hot_each_bps": num(rep.hot_each)?,
            "equal_link_each_bps": num(rep.equal_link)?,
            "fast_link_bps": num(rep.fast_link)?,
            "slow_link_bps": num(rep.slow_link)?,
            "ingress_bps": num(rep.ingress)?,
            "restore_reads_bps": num(rep.reads)?,
            "restore_writes_bps": num(rep.writes)?,
            "restore_readback_bps": num(rep.readback)?,
            "target_repair_io_bps": num(rep.target_repair_io)?,
            "per_site_archive_write_bps": num(rep.per_site_archive_write)?,
            "target_bps": num(rep.target)?,
        },
        "costs": {
            "archive_write_bps": num(cb.archive_write)?,
            "archive_verify_bps": num(cb.archive_verify)?,
            "shared_read_base_bps": num(cb.shared_read)?,
            "abandoned_pool_total_bps": num(plan::mul(4, base.abandoned)?)?,
            "relocation_daily_bytes": num(base.relocation_daily)?,
            "erasure_daily_bytes": num(base.erasure_daily)?,
            "relocation_rate_bps": num(base.relocation_rate)?,
            "erasure_rate_bps": num(base.erasure_rate)?,
            "relocation_erasure_pool_total_bps": num(plan::mul(2, base.rewrite)?)?,
            "repair_ingress_bps": num(rep.ingress)?,
            "repair_target_io_bps": num(rep.target_repair_io)?,
            "queries_actual_bps": num(eval.queries)?,
            "point_actual_bps": num(eval.point_bps)?,
            "point_zero_cost_map_root_bps": num(zero_eval.point_bps)?,
            "point_ideal_one_body_page_bps": num(ideal_eval.point_bps)?,
            "pool_base_bps": num(cb.pool_base)?,
            "source_base_bps": num(cb.source_base)?,
        },
        "screens": screen_value(screens)?,
        "resource_fit": screens.resource_fit,
        "bottleneck": screens.bottleneck,
        "failed_screens": screens.failed,
        "min_common_provision_ppm": num(screens.min_ppm)?,
        "sensitivities": {
            "weekly_only":{
                "resource_fit":weekly.resource_fit,
                "min_common_provision_ppm":num(weekly.min_ppm)?,
                "pool_demand_bps":num(weekly.resources[0].demand)?,
                "source_demand_bps":num(weekly.resources[1].demand)?
            },
            "zero_cost_map_root_leaving_data": sensitivity_value(
                zero_eval,
                zero_screens,
                timing_device,
                timing_probe,
            )?,
            "ideal_one_body_page_free_routes": sensitivity_value(
                ideal_eval,
                ideal_screens,
                timing_device,
                timing_probe,
            )?,
        },
        "joint_fit_device_ns": screens.resource_fit && timing_device,
        "joint_fit_probe_32000_ns": screens.resource_fit && timing_probe,
    }))
}

fn aggregate_update(
    agg: &mut Aggregate,
    screens: &screens::Screens,
    timing_device: bool,
    timing_probe: bool,
    pl: model::Placement,
) -> Result<()> {
    agg.rows += 1;
    agg.resource_fits += usize::from(screens.resource_fit);
    agg.joint_device += usize::from(screens.resource_fit && timing_device);
    agg.joint_probe += usize::from(screens.resource_fit && timing_probe);
    if screens.min_ppm > agg.max_min_ppm {
        agg.max_min_ppm = screens.min_ppm;
    }
    *agg.bottlenecks.entry(screens.bottleneck).or_insert(0) += 1;
    let entry = agg.kinds.entry(pl.kind_name()).or_insert([0usize; 2]);
    entry[0] += usize::from(screens.resource_fit);
    entry[1] += 1;
    Ok(())
}

struct Aggregate {
    rows: usize,
    resource_fits: usize,
    joint_device: usize,
    joint_probe: usize,
    max_min_ppm: u128,
    bottlenecks: BTreeMap<&'static str, usize>,
    kinds: BTreeMap<&'static str, [usize; 2]>,
}

pub(super) fn grid(inputs: &[Input], device_ns: u64) -> Result<serde_json::Value> {
    let p = plan::load(FRONTIER_PLAN)?;
    require(
        inputs.len() == SHAPES.len(),
        "expected one input per D048 shape",
    )?;
    let mut ordered = Vec::with_capacity(SHAPES.len());
    for shape in SHAPES {
        require(
            inputs.iter().filter(|i| i.shape == shape).count() == 1,
            "duplicate or missing D048 shape input",
        )?;
        let input = inputs
            .iter()
            .find(|i| i.shape == shape)
            .ok_or_else(|| bad("missing D048 shape input"))?;
        require(
            input.useful > 0
                && input.bytes > 0
                && input.bytes.is_multiple_of(4096)
                && input.hits > 0
                && input.pages >= input.hits,
            "invalid D048 archive input",
        )?;
        ordered.push(*input);
    }
    let placements = model::Placement::all();
    let mut rows = Vec::new();
    let mut agg = Aggregate {
        rows: 0,
        resource_fits: 0,
        joint_device: 0,
        joint_probe: 0,
        max_min_ppm: 0,
        bottlenecks: BTreeMap::new(),
        kinds: BTreeMap::new(),
    };
    for input in &ordered {
        let budget_ns = screens::shape_budget(input.shape);
        let timing_device = device_ns <= budget_ns;
        let timing_probe = p.probe_ns <= u128::from(budget_ns);
        for pb in plan::SIZES {
            for &pl in &placements {
                let mut base = model::Base::compute(input, &p, pl, pb)?;
                let weekly_rep = routing::repair(&base, pl)?;
                let weekly_bps = plan::add(base.hot_repair, weekly_rep.writes)?;
                let weekly_cost = routing::cost_base(&base, &weekly_rep, &p, pl)?;
                base.reserve_first_unit()?;
                let rep = routing::repair(&base, pl)?;
                let cb = routing::cost_base(&base, &rep, &p, pl)?;
                for payload in model::POINT_PAYLOADS {
                    let point = routing::point_rates(input, &p, pl, payload)?;
                    let weekly_eval =
                        routing::evaluate(&weekly_cost, &weekly_rep, pl, point.actual)?;
                    let weekly = screens::screens(&weekly_eval, &p, pb)?;
                    let eval = routing::evaluate(&cb, &rep, pl, point.actual)?;
                    let actual_screens = screens::screens(&eval, &p, pb)?;
                    let zero_eval = routing::evaluate(&cb, &rep, pl, point.zero_map_root)?;
                    let zero_screens = screens::screens(&zero_eval, &p, pb)?;
                    let ideal_eval = routing::evaluate(&cb, &rep, pl, point.ideal_one_body)?;
                    let ideal_screens = screens::screens(&ideal_eval, &p, pb)?;
                    aggregate_update(&mut agg, &actual_screens, timing_device, timing_probe, pl)?;
                    rows.push(row_value(RowParts {
                        input,
                        p: &p,
                        pb,
                        pl,
                        base: &base,
                        rep: &rep,
                        cb: &cb,
                        point: &point,
                        eval: &eval,
                        screens: &actual_screens,
                        zero_eval: &zero_eval,
                        zero_screens: &zero_screens,
                        ideal_eval: &ideal_eval,
                        ideal_screens: &ideal_screens,
                        payload,
                        device_ns,
                        budget_ns,
                        weekly_bps,
                        weekly: &weekly,
                    })?);
                }
            }
        }
    }
    let mut bottlenecks = Map::new();
    for (name, count) in agg.bottlenecks {
        bottlenecks.insert(name.to_string(), json!(count));
    }
    let mut kinds = Map::new();
    for (name, [fits, total]) in agg.kinds {
        kinds.insert(
            name.to_string(),
            json!({"resource_fits": fits, "rows": total}),
        );
    }
    let mut input_rows = Vec::new();
    for input in &ordered {
        input_rows.push(screens::json_input(input)?);
    }
    Ok(json!({
        "schema": "qoredb-goals/d049-price/v1",
        "qualification": "offline price model only; no hardware qualification",
        "hardware_qualified": false,
        "device_ns": device_ns,
        "probe_ns": num(p.probe_ns)?,
        "frozen_plan_bytes": FRONTIER_PLAN.len(),
        "frozen_plan_sha256":plan::PIN,
        "pbs":plan::SIZES,
        "inputs": input_rows,
        "assumptions": [
            "Pinned Frontier plan. 2 and 10 PB, 20% reserve, 100 MB/s useful, 32000 ns hypothetical decision. No hardware or service qualification.",
            "All demands use checked u128 integer ceilings and all capacities use Frontier's floored reserve formula; min_common_provision_ppm is the smallest common multiplier scaling all six capacities together under the fixed balanced assignment, including a floored 25% slow link.",
            "Per archive: B=ceil(U*bytes/useful), Borrow=ceil(U*(12*9214+16*1839)/724992), and D=ceil(U*(bytes+4096)/useful)+Borrow.",
            "Cold data holders store ceil((bytes/4096)/k)*4096 bytes of body per archive plus ceil(Borrow/k), then apply Frontier's cold guard (ceil(16*x/4096) then *4160/4096). There are k+2 coded shares. Root storage is three copies at 4096+66 bytes per archive, unguarded, including Private.",
            "Private is three full local copies (k=1, n=3, no withholding) with three roots. One cold copy is lost with the hot site, the other surviving helper is 25% slow, and hot plus all cold repair is split equally across both survivors even when the slow link fails.",
            "Shared placements balance k+2 distinct cold sites over n slots. One cold site is lost with the hot site, one further cold site is withheld and one helper runs at 25%. Cold repair uses slow-probability k*(k+1)/((n-1)*(n-2)), charges p*C_data to slow, and divides remaining donor send evenly over n-3 fast sites; root uses the same rule with k=1, p=2/((n-1)*(n-2)).",
            "Four hot copies cover one day. Audit all bytes in 30 days. Replace one hot and one balanced cold site in seven days. If this restores less than 450 GB in 900 s, raise the cold rates proportionally by inventory, rounding each up. Weekly-only is a sensitivity.",
            "Hot repair h is split as ceil(h/2) over two fast hot donors for shared placements; Private combines h with all cold donor reads and halves. Cold restore target reads k*C_data+C_root and writes plus readback C_data+C_root. Target screen is D + per-site new cold archive write + h + cold restore write + readback; ingress is the sum of actual donor link sends.",
            "Pool charges 4D hot write, 2D verification, D conversion, cold archive writes and verification, repair ingress and target I/O, audit, subscriber 4B, abandonment, relocation, erasure and queries. Source charges busiest repair link, D, local audits, its archive verification, and equal shares of reads and queries.",
            "Point workloads use q=ceil(200 MB/s/payload) for payload 4096 and 472, all cold. Each point reads one root page and three ancestor pages at 4160 unguarded bytes, plus pages/hits body pages at 4160 times coded factor 1+(k-1)*2/n; the coded factor is applied only to body pages, while the already-replicated root and outer-tree ancestor pages cost one read each. Zero-cost map+root leaves only body pages; ideal sensitivity charges one body page at the coded factor with free routes. Sequential range is guarded 64 MB/s; 100 Borrow searches/s charge guarded 16*65536 statistics bytes plus 266 pages at the coded factor.",
            "D048 timing budgets are 120832 ns except Guarded at 75520 ns. Joint fit means every resource screen fits nominal capacities and the timing value (measured device_ns or frozen probe_ns=32000) fits that shape's budget. This is an offline planning ledger, not measured hardware or a deployment qualification.",
            "Follow-on assumption: the planning ledger does not price an external key-to-archive route beyond the three ancestor reads and archive root, does not grant contention or cache credit, and treats fragment assignment as uniform and fixed over the modeled history.",
        ],
        "aggregate": {
            "rows": agg.rows,
            "resource_fits": agg.resource_fits,
            "joint_fits_device_ns": agg.joint_device,
            "joint_fits_probe_32000_ns": agg.joint_probe,
            "max_min_common_provision_ppm": num(agg.max_min_ppm)?,
            "bottlenecks": Value::Object(bottlenecks),
            "by_kind": Value::Object(kinds),
        },
        "rows": rows,
    }))
}
