//! D070: price the complete projection and proof lifecycle on the D064 controls.
use super::super::finite::reprice;
use super::super::plan::{Device, Priority};
use super::*;
use simulation::Model;

pub mod custody;

const FULL: u64 = 196_608;
const FRONTIER: u64 = 81_920;
const LEDGER_CAP: u128 = 49_152;
const DECISIONS_PER_S: u128 = 12_563;
const DAY: u128 = 86_400;
const WEEK: u128 = 604_800;
const MONTH: u128 = 2_592_000;
const PRIOR_ORDER: u64 = 573_287_379;
const SEARCH_FRONTIER: u128 = 835_584_000;
const EXTRA_MEMORY: u128 = 9_854_976 + 16_777_216;
const USEFUL_BYTES: u128 = 9_440;
const SPACE_MULTIPLE: u128 = 16;
const MASK_STOCK: u8 = 32;
const POINTS: [(u64, u64); 3] = [(2, 11), (3, 8), (6, 4)];
const LINKS: [(u64, &str, usize); 2] = [(50, "one-cycle", 6), (100, "two-fixed", 7)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rates {
    projection: u64,
    per: u128,
    hot: u128,
    stock: u128,
    space: u128,
    audit: u128,
    repair: u128,
    order: u64,
    search: u128,
}

fn check_u64(value: u128, message: &str) -> Result<u64> {
    u64::try_from(value).map_err(|_| invalid(message))
}

fn rates(projection: u64) -> Result<Rates> {
    rates_with_order(projection, 0)
}

fn rates_with_order(projection: u64, extra_order_bps: u64) -> Result<Rates> {
    check(
        matches!(projection, FULL | FRONTIER),
        "unknown lifecycle projection",
    )?;
    let f = u128::from(projection);
    let per = (f + LEDGER_CAP).div_ceil(2) * DECISIONS_PER_S;
    let hot = 3 * per;
    let stock = hot * DAY;
    let space = (stock * 2 * 100).div_ceil(80);
    let audit = stock.div_ceil(MONTH);
    let repair = (per * DAY).div_ceil(WEEK);
    let order = u128::from(PRIOR_ORDER) + repair + u128::from(extra_order_bps);
    let order = check_u64(order, "lifecycle order overflow")?;
    let search = if projection == FRONTIER {
        SEARCH_FRONTIER
    } else {
        0
    };
    check(
        per > 0 && hot == 3 * per && order > PRIOR_ORDER && search <= SEARCH_FRONTIER,
        "invalid lifecycle rate",
    )?;
    Ok(Rates {
        projection,
        per,
        hot,
        stock,
        space,
        audit,
        repair,
        order,
        search,
    })
}

fn no_retirement(projection: u64) -> Result<Value> {
    let bytes = (u128::from(projection) + LEDGER_CAP).div_ceil(2) * 3;
    let limit = USEFUL_BYTES * SPACE_MULTIPLE;
    Ok(json!({
        "bytes_per_decision": bytes,
        "useful_bytes": USEFUL_BYTES,
        "ratio_floor": bytes / USEFUL_BYTES,
        "ratio_ceil": bytes.div_ceil(USEFUL_BYTES),
        "ratio_ppm": (bytes * 1_000_000).div_ceil(USEFUL_BYTES),
        "limit_multiple": SPACE_MULTIPLE,
        "limit_bytes_per_decision": limit,
        "within_16x_limit": bytes <= limit,
    }))
}

fn cost_pool(model: &Model) -> Result<u128> {
    let mut last = 0u128;
    let mut total = 0u128;
    for phase in &model.phases {
        let added = phase
            .due_bytes
            .checked_sub(last)
            .ok_or_else(|| invalid("lifecycle due bytes not monotone"))?;
        last = phase.due_bytes;
        let span = phase
            .to_s
            .checked_sub(phase.from_s)
            .ok_or_else(|| invalid("invalid lifecycle phase"))?;
        let foreground = phase.foreground_per_s[1]
            .checked_mul(span)
            .ok_or_else(|| invalid("lifecycle pool overflow"))?;
        let repair = phase.repair_charge[1]
            .checked_mul(added)
            .ok_or_else(|| invalid("lifecycle repair overflow"))?
            .div_ceil(phase.repair_unit_bytes);
        total = total
            .checked_add(foreground)
            .and_then(|value| value.checked_add(repair))
            .ok_or_else(|| invalid("lifecycle cost overflow"))?;
    }
    Ok(total)
}

fn apply_lifecycle(model: &mut Model, rates: &Rates, burst_pct: u64) -> Result<()> {
    check(model.phases.len() == 4, "changed lifecycle phase count")?;
    model.memory_bytes = model
        .memory_bytes
        .checked_add(EXTRA_MEMORY)
        .ok_or_else(|| invalid("lifecycle memory overflow"))?;
    model.growing_space_bytes = model
        .growing_space_bytes
        .checked_add(rates.space)
        .ok_or_else(|| invalid("lifecycle space overflow"))?;
    for phase in &mut model.phases {
        let search = if phase.from_s == 0 {
            rates
                .search
                .checked_mul(u128::from(burst_pct))
                .ok_or_else(|| invalid("lifecycle burst overflow"))?
                .div_ceil(100)
        } else {
            rates.search
        };
        let pool = 3 * rates.hot + rates.audit + 2 * rates.repair + search;
        let source = (2 * rates.hot + rates.audit + search).div_ceil(6) + rates.repair;
        let target = 2 * rates.per + rates.repair;
        phase.foreground_per_s[1] = phase.foreground_per_s[1]
            .checked_add(pool)
            .ok_or_else(|| invalid("lifecycle pool overflow"))?;
        phase.foreground_per_s[2] = phase.foreground_per_s[2]
            .checked_add(source)
            .ok_or_else(|| invalid("lifecycle source overflow"))?;
        phase.foreground_per_s[6] = phase.foreground_per_s[6]
            .checked_add(target)
            .ok_or_else(|| invalid("lifecycle target overflow"))?;
    }
    model.cost_pool_bytes = cost_pool(model)?;
    Ok(())
}

struct Context<'a> {
    p: &'a Plan64,
    plan: &'a Plan,
    base: &'a frontier_space::Plan,
    design: Design,
    graph: &'a traffic::Graph,
    traffic: &'a [traffic::Traffic],
    service: ports::Service,
    rates: Rates,
}

struct Evaluation {
    fits: bool,
    first: Option<(usize, u8, String)>,
    observations: Vec<Value>,
}

#[cfg(test)]
fn audit_point(ctx: &Context, point: [u64; 3]) -> Result<Evaluation> {
    audit_point_extra(ctx, point, custody::Load::default())
}

fn audit_point_extra(
    ctx: &Context,
    [pct, owners, lanes]: [u64; 3],
    extra: custody::Load,
) -> Result<Evaluation> {
    check(
        (100..=ctx.p.max_capacity_pct).contains(&pct)
            && (1..=ctx.p.max_owners_per_2pb).contains(&owners)
            && ctx.p.lanes.contains(&lanes)
            && ctx.traffic.len() == ctx.plan.scenarios.len(),
        "lifecycle point outside D064 menu",
    )?;
    let mut observations = Vec::with_capacity(ctx.plan.scenarios.len());
    let mut first = None;
    let mut fits = true;
    for (i, scenario) in ctx.plan.scenarios.iter().enumerate() {
        let mut s = scenario.clone();
        s.device = Device::Protected;
        s.capacity_pct = pct;
        s.owners = owners
            .checked_mul(s.pb)
            .ok_or_else(|| invalid("lifecycle owner overflow"))?
            / 2;
        s.lanes = lanes;
        let t = &ctx.traffic[i];
        let mut m = Model::build(ctx.plan, ctx.base, &s, ctx.design)?;
        let reservations = [0, 3].map(|n| {
            ports::Reservation::new(
                ctx.p,
                t,
                ctx.service,
                ctx.rates.order,
                &m.phases[n].capacity_per_s,
            )
        });
        conservation::endpoints(&s, ctx.service, t, ctx.rates.order, &reservations)?;
        ports::prepare(&mut m, ctx.plan, ctx.graph, t, s.owners, s.lanes)?;
        apply_lifecycle(&mut m, &ctx.rates, s.burst_pct)?;
        custody::apply_extra(&mut m, extra)?;
        let observation = ports::run(&mut m, t, &reservations)?;
        check(
            reprice::outcome_mask(&m)? == observation.mask
                && observation.memory_bytes == m.memory_bytes,
            "independent funding decision differs",
        )?;
        let memory_fits = m.memory_bytes <= m.memory_limit;
        let space_fits = m.growing_space_bytes <= m.available_bytes;
        check(
            memory_fits || observation.mask & MASK_STOCK != 0,
            "unreported memory overflow",
        )?;
        check(
            space_fits || observation.mask & MASK_STOCK != 0,
            "unreported space overflow",
        )?;
        let passed = observation.mask == 0 && memory_fits && space_fits;
        if !passed {
            fits = false;
            if first.is_none() {
                first = Some((i, observation.mask, observation.reason.to_string()));
            }
        }
        observations.push(json!({
            "scenario": scenario.id,
            "mask": observation.mask,
            "reason": observation.reason,
            "space": m.growing_space_bytes,
            "available": m.available_bytes,
            "space_fits": space_fits,
            "memory": m.memory_bytes,
            "memory_limit": m.memory_limit,
            "memory_fits": memory_fits,
            "queue_ms": observation.queue_ms,
            "urgent": observation.urgent,
            "week": observation.week,
            "month": observation.month,
        }));
    }
    Ok(Evaluation {
        fits,
        first,
        observations,
    })
}

fn first_fit_view(pct: u64, evaluation: Evaluation) -> Value {
    json!({
        "pct": pct,
        "fits": true,
        "observations": evaluation.observations,
    })
}

fn witness_view(plan: &Plan, kind: &str, pct: u64, evaluation: Evaluation) -> Result<Value> {
    let (index, mask, reason) = evaluation
        .first
        .ok_or_else(|| invalid("missing lifecycle failure witness"))?;
    let failed: Vec<Value> = evaluation
        .observations
        .iter()
        .filter(|o| o["mask"] != json!(0) || o["memory_fits"] == false || o["space_fits"] == false)
        .filter_map(|o| o["scenario"].as_str())
        .map(|name| json!(name))
        .collect();
    Ok(json!({
        "kind": kind,
        "pct": pct,
        "fits": false,
        "scenario": plan.scenarios[index].id,
        "scenario_index": index,
        "mask": mask,
        "reason": reason,
        "failed_scenarios": failed,
        "observations": evaluation.observations,
    }))
}

fn sweep_point(ctx: &Context, owners: u64, lanes: u64) -> Result<(Value, bool)> {
    sweep_point_extra(ctx, owners, lanes, custody::Load::default())
}

fn sweep_point_extra(
    ctx: &Context,
    owners: u64,
    lanes: u64,
    extra: custody::Load,
) -> Result<(Value, bool)> {
    let mut previous: Option<(u64, Evaluation)> = None;
    let mut found = None;
    for pct in 100..=ctx.p.max_capacity_pct {
        let evaluation = audit_point_extra(ctx, [pct, owners, lanes], extra)?;
        if evaluation.fits {
            found = Some((pct, evaluation, previous.take()));
            break;
        }
        previous = Some((pct, evaluation));
    }
    let (first_pct, first_fit, witness) = match found {
        Some((pct, evaluation, prior)) => {
            let prior = prior
                .map(|(prior_pct, prior_eval)| {
                    witness_view(ctx.plan, "preceding_failure", prior_pct, prior_eval)
                })
                .transpose()?;
            (Some(pct), Some(first_fit_view(pct, evaluation)), prior)
        }
        None => {
            let (pct, evaluation) =
                previous.ok_or_else(|| invalid("lifecycle sweep produced no capacity point"))?;
            check(pct == ctx.p.max_capacity_pct, "lifecycle sweep ended early")?;
            let witness = witness_view(ctx.plan, "max_cap_failure", pct, evaluation)?;
            (None, None, Some(witness))
        }
    };
    let fits = first_pct.is_some();
    Ok((
        json!({
            "owners": owners,
            "lanes": lanes,
            "first_pct": first_pct,
            "fits": fits,
            "first_fit": first_fit,
            "witness": witness,
        }),
        fits,
    ))
}

pub(crate) fn price(prices: &[u8], projection: u64) -> Result<Value> {
    price_with_order(prices, projection, 0)
}

pub(crate) fn price_with_order(
    prices: &[u8],
    projection: u64,
    extra_order_bps: u64,
) -> Result<Value> {
    let rates = if extra_order_bps == 0 {
        rates(projection)?
    } else {
        rates_with_order(projection, extra_order_bps)?
    };
    let (p, prior) = inputs(FROZEN, prices)?;
    check(
        p.max_capacity_pct == 300
            && POINTS
                .iter()
                .all(|&(owners, lanes)| owners <= p.max_owners_per_2pb && p.lanes.contains(&lanes))
            && p.lanes.contains(&11)
            && p.lanes.contains(&8)
            && p.lanes.contains(&4),
        "changed D064 lifecycle menu",
    )?;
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
    let design = designs
        .iter()
        .copied()
        .find(|d| d.priority == Priority::Foreground)
        .ok_or_else(|| invalid("missing foreground scan design"))?;
    check(
        design.id() == "indexed-array8-scan-none-0-unit-foreground",
        "changed D064 scan design",
    )?;
    let services = ports::services(&p);
    check(
        services.len() == 10
            && LINKS.iter().all(|&(gbps, _, k)| {
                services[k].case == "shared" && services[k].shared_gbps == Some(gbps)
            }),
        "changed D064 services",
    )?;
    let cards = workloads(&plan, &b, design, &prior)?;
    let mut links = Vec::new();
    let mut any_fits = false;
    for (gbps, route_name, service_index) in LINKS {
        let route = traffic::Route::ALL
            .into_iter()
            .find(|r| r.key() == route_name)
            .ok_or_else(|| invalid("missing lifecycle route"))?;
        let graph = route.graph();
        let traffic = cards
            .iter()
            .map(|card| {
                let t = graph.traffic(card, &p)?;
                conservation::check_traffic(&graph, card, &p, &t)?;
                Ok(t)
            })
            .collect::<Result<Vec<_>>>()?;
        let context = Context {
            p: &p,
            plan: &plan,
            base: &b,
            design,
            graph: &graph,
            traffic: &traffic,
            service: services[service_index],
            rates,
        };
        let mut points = Vec::with_capacity(POINTS.len());
        let mut link_fits = false;
        for (owners, lanes) in POINTS {
            let (point, fits) = sweep_point(&context, owners, lanes)?;
            link_fits |= fits;
            points.push(point);
        }
        any_fits |= link_fits;
        links.push(json!({
            "g": gbps,
            "route": route_name,
            "service": service_index,
            "fits": link_fits,
            "points": points,
        }));
    }
    let out = json!({
        "schema": "qoredb-goals/upstream-lifecycle/v1",
        "plan_sha256": sha256_hex(FROZEN),
        "prices_sha256": sha256_hex(prices),
        "projection": projection,
        "projection_kind": if projection == FULL { "full" } else { "frontier" },
        "per": rates.per,
        "hot": rates.hot,
        "stock": rates.stock,
        "space": rates.space,
        "audit": rates.audit,
        "repair": rates.repair,
        "order": rates.order,
        "search": rates.search,
        "no_retirement": no_retirement(projection)?,
        "fits": any_fits,
        "links": links,
        "qualification_evidence": false,
        "representative": false,
        "hardware_verified": false,
        "deployment_authorized": false,
        "limits": [
            "Projected deterministic lifecycle charges on the single D064 foreground Array8 unit scan control, not measured hardware or deployment authority.",
            "One first fit and its adjacent preceding failure or the maximum-capacity failure are retained; no monotonicity or larger-menu conclusion follows.",
            "Transient hot projection and ledger growth is charged as extra space, never as retained logical payload.",
            "The no-retirement ratio is a conservative amplification sensitivity against the 16x space limit, not a claimed storage policy."
        ],
    });
    check(
        serde_json::to_vec(&out)?.len() <= 512 << 10,
        "lifecycle report exceeds 512 KiB",
    )?;
    Ok(out)
}

#[cfg(test)]
mod tests;
