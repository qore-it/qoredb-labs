//! D066: bounded funding recheck of D064 cold frontiers with owner buffers and a new order fee.
use super::super::finite::reprice;
use super::super::plan::{Device, Priority};
use super::*;

const PRIOR_ORDER: u64 = 442_266_950;
const MASK_STOCK: u8 = 32;

fn need<T>(value: Option<T>, message: &str) -> Result<T> {
    value.ok_or_else(|| invalid(message))
}

fn bandwidth(gbps: u64) -> u128 {
    u128::from(gbps) * 100_000_000
}

fn check_order(p: &Plan64, order: u64) -> Result<()> {
    let slow = *need(p.links_gbps.iter().min(), "missing shared link")?;
    let cap = bandwidth(slow).min(bandwidth(p.fabric_gbps));
    check(
        order > 0 && u128::from(order) <= cap,
        "order rate exceeds shared port or fabric",
    )
}

fn row<'a>(previous: &'a Value, name: &str) -> Result<&'a Value> {
    let rows = need(previous["prices"].as_array(), "missing D064 prices")?;
    let mut found = rows
        .iter()
        .filter(|e| e["route"] == name && e["priority"] == "foreground");
    let entry = need(found.next(), "missing D064 foreground row")?;
    check(found.next().is_none(), "duplicate D064 foreground row")?;
    Ok(entry)
}

fn band(entry: &Value, k: usize, count: usize) -> Result<&Value> {
    let bands = need(
        entry["bands"].as_array().filter(|b| b.len() == count),
        "changed D064 bands",
    )?;
    check(bands[k]["service"] == json!(k), "changed D064 band service")?;
    Ok(&bands[k])
}

fn minima(bnd: &Value) -> Result<Vec<[u64; 3]>> {
    serde_json::from_value(bnd["minima"].clone()).map_err(|_| invalid("malformed D064 minima"))
}

fn cells<'a>(bnd: &'a Value, count: usize, message: &str) -> Result<&'a Vec<Value>> {
    need(
        bnd["cells"].as_array().filter(|c| c.len() == count),
        message,
    )
}

fn failure(value: &Value) -> Result<(usize, u8, String)> {
    serde_json::from_value(value.clone()).map_err(|_| invalid("malformed D064 failure"))
}

#[derive(Clone, Copy)]
struct Basis<'a> {
    p: &'a Plan64,
    plan: &'a Plan,
    b: &'a frontier_space::Plan,
    design: Design,
    services: &'a [ports::Service],
    order: u64,
    extra: u64,
}

struct Context<'a> {
    base: &'a Basis<'a>,
    graph: &'a traffic::Graph,
    traffic: &'a [traffic::Traffic],
}

fn route_context<'a>(
    routes: &'a [(traffic::Route, traffic::Graph, Vec<traffic::Traffic>)],
    base: &'a Basis<'a>,
    name: &str,
) -> Result<Context<'a>> {
    let route = need(
        traffic::Route::ALL.into_iter().find(|r| r.key() == name),
        "missing upstream route",
    )?;
    let (_, graph, traffic) = need(
        routes.iter().find(|(r, _, _)| *r == route),
        "missing D064 route data",
    )?;
    Ok(Context {
        base,
        graph,
        traffic: traffic.as_slice(),
    })
}

struct Detail {
    json: Value,
    failures: Vec<usize>,
    first: Option<(usize, u8, String)>,
}

fn audit_point(ctx: &Context, service_index: usize, point: [u64; 3]) -> Result<Detail> {
    let base = ctx.base;
    let service = *need(base.services.get(service_index), "missing upstream service")?;
    let [pct, owners, lanes] = point;
    check(
        (100..=base.p.max_capacity_pct).contains(&pct)
            && (1..=base.p.max_owners_per_2pb).contains(&owners)
            && base.p.lanes.contains(&lanes)
            && ctx.traffic.len() == base.plan.scenarios.len(),
        "owner point outside D064 menu",
    )?;
    let mut observations = Vec::with_capacity(base.plan.scenarios.len());
    let mut failures = Vec::new();
    let mut first = None;
    let mut memory_fits = true;
    let mut worst_memory = 0u128;
    let mut cpu = [0u128; 7];
    for (i, scenario) in base.plan.scenarios.iter().enumerate() {
        let mut s = scenario.clone();
        s.device = Device::Protected;
        s.capacity_pct = pct;
        s.owners = need(owners.checked_mul(s.pb), "owner count overflow")? / 2;
        s.lanes = lanes;
        let t = &ctx.traffic[i];
        let mut m = simulation::Model::build(base.plan, base.b, &s, base.design)?;
        let reservations = [0, 3].map(|n| {
            ports::Reservation::new(base.p, t, service, base.order, &m.phases[n].capacity_per_s)
        });
        conservation::endpoints(&s, service, t, base.order, &reservations)?;
        ports::prepare(&mut m, base.plan, ctx.graph, t, s.owners, s.lanes)?;
        let extra = u128::from(base.extra);
        m.memory_bytes = need(m.memory_bytes.checked_add(extra), "owner memory overflow")?;
        let fits_memory = m.memory_bytes <= m.memory_limit;
        memory_fits &= fits_memory;
        let observation = ports::run(&mut m, t, &reservations)?;
        check(
            reprice::outcome_mask(&m)? == observation.mask
                && observation.memory_bytes == m.memory_bytes,
            "independent funding decision differs",
        )?;
        if !fits_memory && observation.mask & MASK_STOCK == 0 {
            return Err(invalid("unreported memory overflow"));
        }
        worst_memory = worst_memory.max(m.memory_bytes);
        for (slot, work) in cpu.iter_mut().zip(t.cpu) {
            *slot = (*slot).max(work);
        }
        if observation.mask != 0 {
            failures.push(i);
            if first.is_none() {
                first = Some((i, observation.mask, observation.reason.to_string()));
            }
        }
        observations.push(json!({
            "scenario":scenario.id,"resource":observation.mask,"reason":observation.reason,
            "memory_bytes":observation.memory_bytes,"memory_fits":fits_memory,
            "queue_ms":observation.queue_ms,"urgent":observation.urgent,
            "week":observation.week,"month":observation.month,
            "per_endpoint_cpu_work":t.cpu,
        }));
    }
    let (reason, resource) = first
        .as_ref()
        .map_or(("none", 0), |(_, mask, name)| (name.as_str(), *mask));
    let max_cpu = cpu.iter().copied().max().unwrap_or(0);
    let json = json!({
        "point":point,"fits":failures.is_empty(),"memory_fits":memory_fits,
        "worst_case_memory_bytes":worst_memory,"memory_limit_bytes":base.b.resident_bytes,
        "scratch_bytes":ctx.graph.scratch_bytes,"per_endpoint_cpu_work":cpu,
        "max_endpoint_work_per_rate_block":max_cpu,"order_bps":base.order,
        "extra_bytes":base.extra,"reason":reason,"resource":resource,
        "observations":observations,
    });
    Ok(Detail {
        json,
        failures,
        first,
    })
}

fn scenario_index(plan: &Plan, index: usize) -> Result<&str> {
    Ok(need(plan.scenarios.get(index), "unknown D064 scenario")?
        .id
        .as_str())
}

fn failure_view(plan: &Plan, item: &(usize, u8, String)) -> Result<Value> {
    Ok(json!({
        "scenario_index":item.0,"scenario":scenario_index(plan,item.0)?,
        "resource":item.1,"reason":item.2.as_str(),
    }))
}

fn failed_view(plan: &Plan, detail: &Detail) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    for &i in &detail.failures {
        out.push(json!(scenario_index(plan, i)?));
    }
    Ok(out)
}

fn classify(
    plan: &Plan,
    old: &(usize, u8, String),
    detail: &Detail,
) -> Result<(&'static str, Value, Value, Vec<Value>)> {
    check(!detail.failures.is_empty(), "failed workload now passes")?;
    let first = need(detail.first.as_ref(), "missing current failure")?;
    let retained = first.0 == old.0 && first.1 == old.1 && first.2 == old.2;
    let name = if retained {
        "retained_no_fit"
    } else {
        "changed_failure"
    };
    Ok((
        name,
        failure_view(plan, old)?,
        failure_view(plan, first)?,
        failed_view(plan, detail)?,
    ))
}

fn price_base(name: &str, k: usize, service: ports::Service, order: u64, accepted: bool) -> Value {
    json!({
        "route":name,"priority":"foreground","service":k,"case":service.case,
        "shared_gbps":service.shared_gbps,"fabric_gbps":service.fabric_gbps,
        "cpu_bps":service.cpu_bps,"order_bps":order,"accepted_control":accepted,
    })
}

pub(crate) fn reprice(previous: &Value, order_bps: u64, extra_bytes: u64) -> Result<Value> {
    let p: Plan64 = serde_json::from_slice(FROZEN)?;
    let flags = [
        "qualification_evidence",
        "hardware_verified",
        "representative",
        "deployment_authorized",
    ];
    check(
        previous["schema"] == "qoredb-goals/upstream-study/v1"
            && flags.iter().all(|key| previous[*key] == false)
            && previous["plan_sha256"] == json!(sha256_hex(FROZEN))
            && previous["plan"] == serde_json::to_value(&p)?
            && previous["ordering_bps"] == json!(PRIOR_ORDER),
        "not the frozen D064 upstream study",
    )?;
    check_order(&p, order_bps)?;
    let (plan, b, mut designs) = base()?;
    designs.retain(|d| {
        d.placement == Placement::Array8
            && d.authority == Authority::Indexed
            && d.repair == Repair::Unit
            && d.serving == Serving::Scan
    });
    check(
        designs.len() == 2 && plan.scenarios.len() == 7,
        "changed D064 control designs",
    )?;
    let design = need(
        designs
            .iter()
            .copied()
            .find(|d| d.priority == Priority::Foreground),
        "missing foreground scan design",
    )?;
    check(
        design.id() == "indexed-array8-scan-none-0-unit-foreground",
        "changed D064 scan design",
    )?;
    let services = ports::services(&p);
    check(
        services.len() == 10
            && serde_json::to_value(&services)? == previous["services"]
            && services[0].case == "separate"
            && services[6].case == "shared"
            && services[6].shared_gbps == Some(50)
            && services[7].case == "shared"
            && services[7].shared_gbps == Some(100)
            && services[8].case == "common-cut",
        "changed D064 services",
    )?;
    check(
        previous["terms"].as_array().is_some_and(|v| v.len() == 2),
        "changed D064 term calibrations",
    )?;
    let prior =
        json!({"calibrations":previous["terms"].clone(),"scenarios":previous["scenarios"].clone()});
    let cards = super::workloads(&plan, &b, design, &prior)?;
    let listed = need(
        previous["routes"]
            .as_array()
            .filter(|r| r.len() == traffic::Route::ALL.len()),
        "changed D064 routes",
    )?;
    let mut routes = Vec::new();
    for route in traffic::Route::ALL {
        let graph = route.graph();
        let listed_row = need(
            listed.iter().find(|r| r["route"] == route.key()),
            "missing D064 route",
        )?;
        check(
            serde_json::to_value(&graph)? == listed_row["cycle"],
            "changed D064 cycle",
        )?;
        let listed_bills = need(
            listed_row["traffic"]
                .as_array()
                .filter(|t| t.len() == cards.len()),
            "changed D064 traffic",
        )?;
        let mut bills = Vec::with_capacity(cards.len());
        for (i, card) in cards.iter().enumerate() {
            let t = graph.traffic(card, &p)?;
            conservation::check_traffic(&graph, card, &p, &t)?;
            check(
                serde_json::to_value(&t)? == listed_bills[i],
                "changed D064 traffic bill",
            )?;
            bills.push(t);
        }
        routes.push((route, graph, bills));
    }
    let basis = Basis {
        p: &p,
        plan: &plan,
        b: &b,
        design,
        services: &services,
        order: order_bps,
        extra: extra_bytes,
    };
    let count = p.max_owners_per_2pb as usize * p.lanes.len();
    let mut prices = Vec::new();
    let mut summary = Summary::default();
    for (name, k) in [("one-cycle", 6), ("two-fixed", 7), ("direct", 0)] {
        let bnd = band(row(previous, name)?, k, services.len())?;
        let mut points = minima(bnd)?;
        points.sort_unstable();
        points.dedup();
        check(!points.is_empty(), "missing D064 frontier")?;
        let cells = cells(bnd, count, "changed D064 cells")?;
        let ctx = route_context(&routes, &basis, name)?;
        let mut audited = Vec::new();
        for point in points {
            let [pct, owners, lanes] = point;
            check(
                pct > 100
                    && (1..=p.max_owners_per_2pb).contains(&owners)
                    && p.lanes.contains(&lanes),
                "frontier point outside D064 menu",
            )?;
            let lane = need(
                p.lanes.iter().position(|&w| w == lanes),
                "frontier lane outside menu",
            )?;
            let index = (owners as usize - 1) * p.lanes.len() + lane;
            let cell = need(
                cells
                    .get(index)
                    .and_then(Value::as_array)
                    .filter(|c| c.len() == 2),
                "missing D064 frontier cell",
            )?;
            check(
                cell[0].as_u64() == Some(pct),
                "stored frontier pass disagrees",
            )?;
            let old = failure(&cell[1])?;
            scenario_index(&plan, old.0)?;
            let detail = audit_point(&ctx, k, point)?;
            summary.0[0] += 1;
            let status = if detail.failures.is_empty() {
                summary.0[1] += 1;
                "retained_fit"
            } else {
                summary.0[2] += 1;
                "changed_failure"
            };
            let prior_detail = audit_point(&ctx, k, [pct - 1, owners, lanes])?;
            let (classification, old_view, current_view, failed) =
                classify(&plan, &old, &prior_detail)?;
            summary.prior(classification);
            audited.push(json!({
                "frontier_status":status,"audit":detail.json,
                "previous_pct":{
                    "pct":pct-1,"classification":classification,"previous":old_view,
                    "current":current_view,"failed_scenarios":failed,
                },
            }));
        }
        let mut price = price_base(name, k, services[k], order_bps, true);
        price["points"] = json!(audited);
        prices.push(price);
    }
    for (name, k) in [("direct", 7), ("one-cycle", 8)] {
        let bnd = band(row(previous, name)?, k, services.len())?;
        check(
            minima(bnd)?.is_empty(),
            "rejected control has a D064 frontier",
        )?;
        check(
            cells(bnd, count, "changed D064 rejected cells")?
                .iter()
                .all(|c| {
                    c.as_array()
                        .is_some_and(|p| p.len() == 2 && p[0].is_null() && p[1].is_array())
                }),
            "rejected control cell disagrees",
        )?;
        let witnesses = need(
            bnd["witnesses"].as_array().filter(|w| w.len() == 1),
            "changed D064 rejected witness",
        )?;
        let w = &witnesses[0];
        let max_cap = p.max_capacity_pct;
        let point = [
            max_cap,
            p.max_owners_per_2pb,
            *need(p.lanes.last(), "missing widths")?,
        ];
        check(
            w["passed"].is_null() && w["failed_at"] == json!(point) && w["point"] == json!(point),
            "rejected control not at max cap",
        )?;
        let scenario_id = need(w["scenario"].as_str(), "missing rejected scenario")?;
        let old_index = need(
            plan.scenarios.iter().position(|s| s.id == scenario_id),
            "unknown rejected scenario",
        )?;
        let mask = need(w["failed"]["mask"].as_u64(), "missing rejected resource")?;
        let old_mask = u8::try_from(mask).map_err(|_| invalid("bad rejected resource"))?;
        let old_reason =
            need(w["failed"]["reason"].as_str(), "missing rejected reason")?.to_string();
        check(old_mask != 0, "rejected witness did not fail")?;
        let ctx = route_context(&routes, &basis, name)?;
        let detail = audit_point(&ctx, k, point)?;
        let old = (old_index, old_mask, old_reason);
        let (classification, old_view, current_view, failed) = classify(&plan, &old, &detail)?;
        summary.prior(classification);
        let mut price = price_base(name, k, services[k], order_bps, false);
        price["larger_menu_proved"] = json!(false);
        price["point"] = json!(point);
        price["audit"] = detail.json;
        price["classification"] = json!(classification);
        price["previous"] = old_view;
        price["current"] = current_view;
        price["failed_scenarios"] = json!(failed);
        prices.push(price);
    }
    let out = json!({
        "schema":"qoredb-goals/upstream-owner-reprice/v1","qualification_evidence":false,
        "hardware_verified":false,"representative":false,"deployment_authorized":false,
        "plan_sha256":sha256_hex(FROZEN),"previous_ordering_bps":PRIOR_ORDER,
        "order_bps":order_bps,"extra_bytes":extra_bytes,"design":design.id(),
        "terms_equivalent":true,"prices":prices,"summary":summary.json(),
        "limits":[
            "Only the listed D064 foreground frontiers and rejected max-cap controls are rechecked; the D064 search is not repeated.",
            "A failed maximum only establishes failure at that point; no monotonicity or larger-menu conclusion.",
            "Owner extra bytes are charged to peak resident demand; supplied order is reserved on shared ingress and fabric, not separate ingress.",
            "Projected integer checks are not hardware, representative workload or deployment authority."
        ]
    });
    check(
        serde_json::to_vec(&out)?.len() <= 256 << 10,
        "owner funding report exceeds 256 KiB",
    )?;
    Ok(out)
}

#[derive(Default)]
struct Summary([u64; 6]);

impl Summary {
    fn prior(&mut self, classification: &str) {
        self.0[3] += 1;
        self.0[4] += u64::from(classification == "retained_no_fit");
        self.0[5] += u64::from(classification != "retained_no_fit");
    }
    fn json(&self) -> Value {
        json!({
            "accepted_controls":3,"rejected_controls":2,
            "frontier_points":self.0[0],"retained_fits":self.0[1],
            "changed_frontier_failures":self.0[2],"prior_or_cap_audited":self.0[3],
            "retained_no_fit":self.0[4],"changed_failures":self.0[5],
        })
    }
}

#[cfg(test)]
mod tests;
