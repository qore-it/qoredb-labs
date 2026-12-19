use super::*;
use evidence::Window;

mod audit;

const B: u64 = 800_000_000;

#[derive(Serialize)]
pub(super) struct Profile {
    pub serving: Serving,
    pub terms: Terms,
    pub ingress_bps: u64,
    pub links: Vec<Link>,
}

#[derive(Serialize)]
pub(super) struct Link {
    pub gbps: u64,
    charges: Vec<Charge>,
    pub recorded: Boundary,
    pub coalesced: Boundary,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
struct Charge {
    label: String,
    budget_ns: u64,
    count: u64,
    fixed_ns: u64,
    saved_ns: u64,
    wire_bytes: u64,
    wire_ns: u64,
    index_bytes: u64,
    caller_ns: u64,
}

#[derive(Serialize)]
pub(super) struct Boundary {
    pub ceiling_ns: Option<u64>,
    pub binding: String,
    pub next_ns: u64,
    pub budget_ns: u64,
    pub used_ns: Option<u64>,
    pub next_used_ns: u64,
    pub probe_fits: bool,
    pub second_force_ceiling_ns: Option<u64>,
}

fn boundary(charges: &[Charge], probe: u64, combine: bool) -> Result<Boundary> {
    check(
        charges
            .iter()
            .all(|c| c.count > 0 && c.fixed_ns >= c.saved_ns),
        "invalid causal charge",
    )?;
    let fixed = |c: &Charge| c.fixed_ns - if combine { c.saved_ns } else { 0 };
    let limit = |c: &Charge| c.budget_ns.checked_sub(fixed(c)).map(|x| x / c.count);
    let c = charges
        .iter()
        .min_by_key(|c| limit(c))
        .ok_or_else(|| invalid("empty decision path"))?;
    let ceiling = limit(c);
    let next = ceiling.map_or(0, |v| v + 1);
    let used = |c: &Charge, p: u64| fixed(c) + c.count * p;
    check(
        ceiling.is_none_or(|v| charges.iter().all(|x| used(x, v) <= x.budget_ns))
            && used(c, next) > c.budget_ns,
        "incorrect persistence boundary",
    )?;
    Ok(Boundary {
        ceiling_ns: ceiling,
        binding: c.label.clone(),
        next_ns: next,
        budget_ns: c.budget_ns,
        used_ns: ceiling.map(|v| used(c, v)),
        next_used_ns: used(c, next),
        probe_fits: ceiling.is_some_and(|max| probe <= max),
        second_force_ceiling_ns: ceiling.map(|v| v / 2),
    })
}

fn posting_bytes(t: Terms, n: &rank::Counts) -> u64 {
    match t {
        Terms::None => 0,
        Terms::Borrow => 12 * n.postings + 16 * n.vocabulary,
        Terms::Literal => 12 * n.postings + 16 * n.vocabulary + n.literals,
    }
}

fn wire(bytes: u64, gbps: u64) -> u64 {
    (8 * bytes).div_ceil(gbps)
}

fn window(plan: &Plan, prices: &Prices, w: &Window, index: u64, gbps: u64) -> Charge {
    let mut bytes = 0;
    let mut transfer = 0;
    let mut reads = 0;
    let mut repeated = 0;
    let mut prior_view = false;
    let mut before_offer = true;
    for h in &w.steps {
        let mut sent = h.request;
        if h.kind == "Offer" {
            // The indexed record covers the transcript; do not bill that body twice.
            sent = sent.max(w.record_bytes) + index;
            before_offer = false;
        }
        if matches!(h.kind.as_str(), "View" | "Observe" | "Follow") {
            reads += 1;
        }
        let view = before_offer && h.kind == "View";
        repeated += u64::from(view && prior_view);
        prior_view = view;
        bytes += sent + h.withheld + h.response;
        transfer += wire(sent + h.withheld, gbps) + wire(h.response, gbps);
    }
    let turns = if w.shape == "Reply" && w.ordinal > 0 {
        prices.client_turn_ns
    } else {
        0
    };
    let rt = 2 * plan.window.flight_ns;
    let cpu = 2000
        + plan.window.apply_ns
        + (8 + w.probes) * plan.window.validation_ns
        + reads * prices.read_ns
        + index.div_ceil(8);
    Charge {
        label: format!("{}:{}", w.shape, w.ordinal),
        budget_ns: w.useful_bytes * 8,
        count: 1,
        fixed_ns: cpu + turns + rt * w.steps.len() as u64 + transfer,
        saved_ns: rt * repeated,
        wire_bytes: bytes,
        wire_ns: transfer,
        index_bytes: index,
        caller_ns: turns,
    }
}

fn steady(
    plan: &Plan,
    work: &frontier_space::Plan,
    d: Design,
    small: u64,
    gbps: u64,
    cal: usize,
) -> Charge {
    let scenario = frontier_space::Scenario {
        small: small.into(),
        private: true,
        pb: 2,
        placement: frontier_space::Placement::Array8,
        helper_pct: 100,
    };
    let card = work.price(scenario, d.frontier()).card;
    let count = (work
        .payload_bps
        .div_ceil(9440)
        .max(card.flow.positions.div_ceil(8))) as u64;
    let terms = if d.serving == Serving::Run {
        (card.full_terms as u64).div_ceil(count)
    } else {
        0
    };
    let transfer = wire(plan.window.voter_bytes, gbps) + wire(terms, gbps);
    let serial = 4 * plan.window.flight_ns
        + transfer
        + plan.window.apply_ns
        + work.decision_cpu_ns as u64
        + terms.div_ceil(work.index_bytes_ns as u64);
    Charge {
        label: format!("steady:{cal}:{small}"),
        budget_ns: B,
        count,
        fixed_ns: serial * count + card.flow.positions as u64 * plan.window.validation_ns,
        saved_ns: 0,
        wire_bytes: (plan.window.voter_bytes + terms) * count,
        wire_ns: transfer * count,
        index_bytes: terms * count,
        caller_ns: 0,
    }
}

pub(super) fn profile(
    plan: &Plan,
    prices: &Prices,
    inputs: &Inputs,
    counts: &[rank::Counts],
    workloads: &[frontier_space::Plan],
    d: Design,
) -> Result<Profile> {
    let mut links = vec![];
    let mut ingress = 0;
    let small = plan
        .scenarios
        .iter()
        .map(|s| s.small)
        .collect::<std::collections::BTreeSet<_>>();
    for &gbps in &prices.links_gbps {
        let mut charges = vec![];
        for (w, t) in inputs.windows.iter().zip(counts) {
            let index = if d.serving == Serving::Run {
                posting_bytes(d.terms, t)
            } else {
                0
            };
            let c = window(plan, prices, w, index, gbps);
            ingress = ingress.max((100_000_000 * c.wire_bytes).div_ceil(w.useful_bytes));
            charges.push(c);
        }
        for (cal, work) in workloads.iter().enumerate() {
            for &mix in &small {
                let c = steady(plan, work, d, mix, gbps, cal);
                ingress = ingress.max(c.wire_bytes);
                charges.push(c);
            }
        }
        let recorded = boundary(&charges, prices.probe_device_ns, false)?;
        let coalesced = boundary(&charges, prices.probe_device_ns, true)?;
        links.push(Link {
            gbps,
            charges,
            recorded,
            coalesced,
        });
    }
    let result = Profile {
        serving: d.serving,
        terms: d.terms,
        links,
        ingress_bps: ingress,
    };
    audit::verify(&result, prices, inputs, counts, workloads)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use evidence::Hop;

    fn recorded() -> Window {
        let kinds = [
            "View", "Observe", "View", "View", "View", "View", "View", "View", "View", "Offer",
            "Publish", "LearnRun", "View", "Follow",
        ];
        Window {
            shape: "Reply".into(),
            ordinal: 1,
            record_sha256: "0".repeat(64),
            record_bytes: 24576,
            useful_bytes: 15104,
            committed: 8,
            probes: 1,
            steps: kinds
                .into_iter()
                .map(|kind| Hop {
                    kind: kind.into(),
                    request: 9,
                    response: 12,
                    withheld: 1,
                    local: 7,
                })
                .collect(),
        }
    }

    #[test]
    fn coalescing_only_saves_round_trips_after_the_observation() {
        let (p, _, _) = Plan::parse(PREVIOUS, SOURCES).unwrap();
        let x = window(&p, &super::super::tests::menu(), &recorded(), 256, 10);
        assert_eq!(x.saved_ns, 6 * 4000);
        assert_eq!(x.caller_ns, 16000);
        assert_eq!(x.wire_bytes, 13 * 22 + 24576 + 256 + 13);
        assert_eq!(x.wire_ns, 13 * 18 + 19867 + 10);
        assert_eq!(
            x.fixed_ns,
            x.wire_ns + 14 * 4000 + 16000 + 7000 + 1800 + 11000 + 32
        );
        let literal = boundary(std::slice::from_ref(&x), 32000, false).unwrap();
        let lower = boundary(&[x], 32000, true).unwrap();
        assert_eq!(
            lower.ceiling_ns.unwrap() - literal.ceiling_ns.unwrap(),
            24000
        );
        assert!(!literal.probe_fits);
        assert!(lower.probe_fits);
    }

    #[test]
    fn uses_the_tightest_integer_step_including_impossible_and_zero() {
        let mut x = Charge {
            label: "guard".into(),
            budget_ns: 75520,
            count: 1,
            fixed_ns: 45520,
            saved_ns: 0,
            wire_bytes: 0,
            wire_ns: 0,
            index_bytes: 0,
            caller_ns: 0,
        };
        let mut y = x.clone();
        y.count = 12563;
        y.label = "drift".into();
        y.budget_ns = B;
        y.fixed_ns = B - 29_271 * 12563 - 1523;
        let b = boundary(&[x.clone(), y], 29271, false).unwrap();
        assert_eq!(b.ceiling_ns, Some(29271));
        assert_eq!(b.binding, "drift");
        assert_eq!(b.used_ns, Some(799_998_477));
        assert_eq!(b.next_used_ns, 800_011_040);
        assert_eq!(b.second_force_ceiling_ns, Some(14635));
        x.fixed_ns = x.budget_ns;
        assert_eq!(
            boundary(std::slice::from_ref(&x), 1, false)
                .unwrap()
                .ceiling_ns,
            Some(0)
        );
        x.fixed_ns += 1;
        let none = boundary(&[x], 1, false).unwrap();
        assert_eq!(none.ceiling_ns, None);
        assert_eq!(none.next_ns, 0);
        assert!(!none.probe_fits);
    }
}
