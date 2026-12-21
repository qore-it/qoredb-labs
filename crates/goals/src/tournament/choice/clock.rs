use super::{channels::width, *};
use crate::convergence::causal::portfolio::inventory::{self, Row};
use std::collections::BTreeMap;

pub(super) const CONTROLS: [Code; 2] = [[0, 0, 0, 1, 2, 2, 4, 4], [1, 0, 0, 1, 2, 2, 4, 4]];
pub(super) const SERVICE: [u64; 7] = [500, 500, 32, 500, 16_000, 1_000, 100];

#[derive(Clone, Copy, Serialize)]
struct Route {
    name: &'static str,
    stage_bits: u64,
    vote_bits: u64,
    selector: bool,
    prestaged: bool,
    ready: usize,
}

fn split(name: &'static str, layout: Layout, ready: usize, loss: Loss) -> Result<Route> {
    let mut vote_bits = 0;
    for mask in (0u8..8).filter(|m| m.count_ones() as usize == ready) {
        let e = synthesize(layout, mask, loss)?;
        for w in e.bits {
            vote_bits = vote_bits.max(u64::from(w));
        }
    }
    let stage_bits = u64::from(*layout.map(width).iter().max().unwrap());
    Ok(Route {
        name,
        stage_bits,
        vote_bits,
        selector: false,
        prestaged: false,
        ready,
    })
}

fn routes(stripe: Layout) -> Result<[Route; 8]> {
    let menu = Route {
        name: "menu_hit",
        stage_bits: 4,
        vote_bits: 0,
        selector: true,
        prestaged: true,
        ready: 2,
    };
    Ok([
        split("direct", [[0; 4]; 3], 0, Loss::Independent)?,
        menu,
        Route {
            name: "menu_miss",
            vote_bits: 2,
            selector: false,
            ..menu
        },
        split("stripe_all", stripe, 3, Loss::Independent)?,
        split("stripe_pair", stripe, 2, Loss::Independent)?,
        split("stripe_one", stripe, 1, Loss::Independent)?,
        split("replica_pair", [[0, 1, 2, 3]; 3], 2, Loss::Independent)?,
        split("stripe_blackout", stripe, 2, Loss::Blackout)?,
    ])
}

#[derive(Clone, Copy, Serialize)]
struct Bytes {
    useful: u64,
    prior_offer: u64,
    staged_payload: u64,
    stage: u64,
    residual: u64,
    vote: u64,
    visits: u64,
    additional_wire: u64,
    unselected_per_site: u64,
}

impl Route {
    fn bytes(self, h: u64) -> Bytes {
        let useful = if h == 16_384 { 9_440 } else { 15_104 };
        let prior_offer = h + 4_096;
        let staged_payload = useful * self.stage_bits / 2;
        let binding = 256 * u64::from(staged_payload != 0);
        let stage = staged_payload + binding;
        let residual = useful * self.vote_bits / 2 + u64::from(self.selector);
        let vote = prior_offer - useful + residual + binding;
        let visits = 6 * staged_payload + 2 * useful * u64::from(residual < useful);
        let additional_wire = 2 * (vote + stage).saturating_sub(prior_offer);
        let unselected_per_site = if self.prestaged {
            staged_payload - useful * u64::from(self.selector)
        } else {
            0
        };
        Bytes {
            useful,
            prior_offer,
            staged_payload,
            stage,
            residual,
            vote,
            visits,
            additional_wire,
            unselected_per_site,
        }
    }
}

struct Common {
    time: u64,
    cpu: u64,
    non_body_wire: u64,
}

fn number(v: &Value) -> Result<u64> {
    v.as_u64()
        .ok_or_else(|| GoalError::Invalid("missing D075 operation charge".into()))
}

fn wire(bytes: u64, g: u64) -> u64 {
    (16 * bytes).div_ceil(g)
}

fn common(r: &Row, code: Code) -> Result<Common> {
    let base = obligations::explain(obligations::FRESH[0], code, r, SERVICE, 2, true)?;
    let nodes = base["graph"]["nodes"]
        .as_array()
        .ok_or_else(|| GoalError::Invalid("missing graph".into()))?;
    let mut found = [0; 3];
    let mut time = number(&base["elapsed_ns"])?;
    let mut cpu = number(&base["cpu_ns"])?;
    for (i, node) in nodes.iter().enumerate() {
        let tag = &node["op"];
        let slot = if tag == "transport" {
            0
        } else if tag == "wire" {
            1
        } else if tag.get("vote").is_some() {
            2
        } else {
            continue;
        };
        let t = &base["trace"][i];
        let duration = number(&t["end"])? - number(&t["start"])?;
        let expected = [
            (8 + 2 * u64::from(r.late)) * (r.h + 4096) / 32,
            r.wire_ns,
            16_000,
        ];
        ensure(
            duration == r.count * expected[slot] && found[slot] == 0,
            "unexpected replacement",
        )?;
        found[slot] += 1;
        time -= duration;
        cpu -= number(&t["cpu"])?;
    }
    ensure(found == [1; 3], "missing body or vote")?;
    let non_body_wire = r
        .wire_ns
        .checked_sub(wire(104 + r.h + 4096, r.g))
        .ok_or_else(|| GoalError::Invalid("no paid body transfer".into()))?;
    Ok(Common {
        time,
        cpu,
        non_body_wire,
    })
}

#[derive(Serialize)]
struct Limit {
    label: String,
    late: bool,
    pending: bool,
    link: u64,
    count: u64,
    budget_ns: u64,
    non_device_ns: u64,
    cpu_ns: u64,
    allowance_ns: i64,
    before_choice_ns: u64,
    post_choice_limit_ns: i64,
}

fn reprice(r: &Row, base: &Common, route: Route) -> Limit {
    let b = route.bytes(r.h);
    let active = u64::from(b.stage > 0);
    let transfer = base.non_body_wire + wire(104 + b.vote, r.g) + wire(b.stage, r.g);
    let factor = 8 + 2 * u64::from(r.late);
    let pass =
        (factor * b.vote).div_ceil(32) + (factor * b.stage).div_ceil(32) + b.visits.div_ceil(32);
    let time = base.time + r.count * (pass + transfer + active * 1500);
    let cpu = base.cpu + r.count * (pass + active * 2000);
    let allowance = (r.budget as i64 - time as i64).div_euclid(r.count as i64);
    let prior = if route.prestaged {
        1_500 + wire(b.stage, r.g) + (factor * b.stage).div_ceil(32) + b.staged_payload.div_ceil(32)
    } else {
        0
    };
    Limit {
        label: r.label.clone(),
        late: r.late,
        pending: r.pending,
        link: r.g,
        count: r.count,
        budget_ns: r.budget,
        non_device_ns: time,
        cpu_ns: cpu,
        allowance_ns: allowance,
        before_choice_ns: prior,
        post_choice_limit_ns: allowance + prior as i64,
    }
}

struct Market<'a> {
    rows: Vec<Row>,
    base: [Vec<Common>; 2],
    cold: BTreeMap<u64, Value>,
    priced: &'a [u8],
}

impl Market<'_> {
    fn quote(&mut self, route: Route, seal: usize) -> Result<Value> {
        let high = route.bytes(20_480);
        let evidence = 1024 + 256 * seal as u64;
        let extra_wire = evidence + high.additional_wire;
        let hot_bytes = 61_440 + evidence + high.stage + 256 * u64::from(high.stage > 0);
        if let std::collections::btree_map::Entry::Vacant(slot) = self.cold.entry(extra_wire) {
            slot.insert(inventory::calendars(self.priced, extra_wire)?);
        }
        let cold = &self.cold[&extra_wire];
        ensure(
            cold["links"][0]["fits"] == false,
            "reopen slower-link pricing",
        )?;
        let rows = self
            .rows
            .iter()
            .zip(&self.base[seal])
            .map(|(r, c)| reprice(r, c, route))
            .collect::<Vec<_>>();
        let best = rows
            .iter()
            .min_by_key(|r| r.allowance_ns)
            .ok_or_else(|| GoalError::Invalid("no charge".into()))?;
        let reply = rows
            .iter()
            .filter(|r| matches!(r.label.as_str(), "Reply:1" | "Reply:2"))
            .min_by_key(|r| r.allowance_ns)
            .ok_or_else(|| GoalError::Invalid("no dependent caller".into()))?;
        let limit = best.allowance_ns;
        let cpu = rows.iter().all(|r| r.cpu_ns <= 4 * r.budget_ns);
        let fits_time = |cost: i64| {
            rows.iter().all(|r| {
                i128::from(r.non_device_ns) + i128::from(r.count) * i128::from(cost)
                    <= i128::from(r.budget_ns)
            })
        };
        ensure(
            fits_time(limit) && !fits_time(limit + 1),
            "non-adjacent time limit",
        )?;
        let serial = 1 + i64::from(high.stage > 0);
        let margin = limit - 16_000 * serial;
        let cold_fits = cold["links"][1]["fits"] == true;
        let fits = cpu && cold_fits && hot_bytes <= 65_536 && margin >= 0;
        let min_vote = 800 * seal as i64;
        Ok(
            json!({"seal":seal,"stage_max_bytes":high.stage,"hot_bytes":hot_bytes,"extra_wire":extra_wire,
            "cold":cold,"cold_fits":cold_fits,"cpu_fits":cpu,"hot_deficit":hot_bytes.saturating_sub(65_536),
            "limit_ns":limit,"next_ns":limit+1,"reply_ns":reply.allowance_ns,"margin_ns":margin,
            "reply_after_prestaging_ns":reply.post_choice_limit_ns,
            "binding":best,"reply_binding":reply,"rows_sha256":digest_of(&rows)?,"rows":rows,
            "new_forces":if route.prestaged{1}else{serial},"paid_forces":serial,
            "minimum_effective_vote_ns":min_vote,"all_responders_needed":route.ready==3,
            "stage_allowance_at_16us_vote_ns":if serial==2{Some(limit-16_000)}else{None},
            "fits":fits}),
        )
    }
}

/// One recovered voter and at most one confirmed content site must cover an arbitrary input.
pub(super) fn cut_bound() -> Result<Value> {
    let mut cases = vec![];
    for seal in 0..2u64 {
        let room = 65_536 - 61_440 - (1024 + seal * 256) - 2 * 256;
        for useful in [9440u64, 15104] {
            let minimum = useful - room;
            ensure(
                minimum > useful / 2 && room + minimum == useful && room + minimum - 1 < useful,
                "wrong partial-transfer cut",
            )?;
            cases.push(
                json!({"seal":seal,"useful":useful,"maximum_stage_payload":room,
                "minimum_vote_payload":minimum,"missing_bits_at_one_byte_less":8}),
            );
        }
    }
    // An accepted pair intersects the survivors in one voter. Two confirmed sites can leave one.
    let mut cuts = 0;
    for votes in [3u8, 5, 6] {
        for ready in [3u8, 5, 6] {
            for survivors in [3u8, 5, 6] {
                for stores in [3u8, 5, 6] {
                    if (votes & survivors).count_ones() == 1 && (ready & stores).count_ones() == 1 {
                        cuts += 1;
                    }
                }
            }
        }
    }
    ensure(cuts == 36, "missing independent singleton cut")?;
    Ok(json!({"independent_singleton_cuts":cuts,"bounds":cases,
        "minimum_extra_bytes_per_maximum_sized_path":512,"minimum_serial_completions":2}))
}

pub(super) fn compare(layout: &Value, priced: &[u8], stripe: Layout) -> Result<Value> {
    let rows = inventory::rows(layout, priced)?
        .into_iter()
        .filter(|r| r.g == 100)
        .collect::<Vec<_>>();
    ensure(rows.len() == 56, "incomplete 100 Gbit/s inventory")?;
    let base = |code| {
        rows.iter()
            .map(|r| common(r, code))
            .collect::<Result<Vec<_>>>()
    };
    let base = [base(CONTROLS[0])?, base(CONTROLS[1])?];
    let mut market = Market {
        rows,
        base,
        cold: BTreeMap::new(),
        priced,
    };
    let mut out = vec![];
    for route in routes(stripe)? {
        let outcomes = market.quote(route, 0)?;
        let inputs = market.quote(route, 1)?;
        if route.name == "direct" {
            ensure(
                outcomes["limit_ns"] == 18_894
                    && inputs["limit_ns"] == 17_817
                    && outcomes["reply_ns"] == 32_520,
                "changed D075 calibration",
            )?;
        }
        out.push(json!({"name":route.name,"route":route,"sizes":[route.bytes(16_384),route.bytes(20_480)],
            "stage_max_bytes":outcomes["stage_max_bytes"],"extra_wire":outcomes["extra_wire"],
            "hot_bytes":outcomes["hot_bytes"],"cold":outcomes["cold"],"ceilings":[outcomes,inputs]}));
    }
    Ok(Value::Array(out))
}

/// Conditional requirements only; a transfer that is not yet durable cannot shrink the vote.
pub fn prices(layout: &Value, priced: &[u8]) -> Result<Value> {
    let (_, stripe) = frontier::solve()?;
    compare(layout, priced, stripe)
}
