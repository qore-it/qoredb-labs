//! Check the two clocks by funding their advertised endpoints, not by dividing slack.
use super::*;

fn posting_cost(profile: &Profile, pairs: u64, words: u64, text: u64) -> u64 {
    if profile.serving == Serving::Run {
        12 * pairs + 16 * words + u64::from(profile.terms == Terms::Literal) * text
    } else {
        0
    }
}

fn frame(bytes: u64, link: u64) -> u64 {
    let bits = 8 * bytes;
    bits / link + u64::from(!bits.is_multiple_of(link))
}

fn captured(w: &Window, index: u64, p: &Prices, link: u64) -> Charge {
    let dependent = w.shape == "Reply" && w.ordinal != 0;
    let offer = if dependent { 9 } else { 0 };
    let extra = w.record_bytes.saturating_sub(w.steps[offer].request) + index;
    let mut bytes = extra;
    let mut wire_ns = 0;
    for (i, hop) in w.steps.iter().enumerate() {
        let outgoing = hop.request + hop.withheld;
        bytes += outgoing + hop.response;
        wire_ns +=
            frame(outgoing + if i == offer { extra } else { 0 }, link) + frame(hop.response, link);
    }
    let caller_ns = if dependent { p.client_turn_ns } else { 0 };
    let reads = if dependent { 11 } else { 2 };
    let service =
        7000 + (8 + w.probes) * 200 + index.div_ceil(8) + reads * p.read_ns + 4000 * (reads + 3);
    Charge {
        label: format!("{}:{}", w.shape, w.ordinal),
        count: 1,
        budget_ns: w.committed * 1888 * 8,
        fixed_ns: service + caller_ns + wire_ns,
        saved_ns: if dependent { 24000 } else { 0 },
        wire_bytes: bytes,
        wire_ns,
        index_bytes: index,
        caller_ns,
    }
}

fn sustained(
    profile: &Profile,
    work: &frontier_space::Workload,
    cal: usize,
    mix: u64,
    link: u64,
) -> Charge {
    let positions = if mix == 0 {
        100_000_000u64.div_ceil(1888)
    } else {
        100_000 + 500
    };
    let count = 100_000_000u64.div_ceil(9440).max(positions.div_ceil(8));
    let size = posting_cost(
        profile,
        work.postings as u64,
        work.vocabulary as u64,
        work.literal_bytes as u64,
    );
    let index = (100_000_000 * size).div_ceil(count * work.bytes as u64);
    let wire_ns = count * (frame(20480, link) + frame(index, link));
    Charge {
        label: format!("steady:{cal}:{mix}"),
        count,
        budget_ns: 800_000_000,
        fixed_ns: wire_ns + positions * 200 + count * (15000 + index.div_ceil(8)),
        saved_ns: 0,
        wire_bytes: count * (20480 + index),
        wire_ns,
        index_bytes: index * count,
        caller_ns: 0,
    }
}

fn endpoints(charges: &[Charge], b: &Boundary, coalesced: bool, probe: u64) -> Result<()> {
    let elapsed = |c: &Charge, ns: u64| {
        u128::from(c.fixed_ns - u64::from(coalesced) * c.saved_ns)
            + u128::from(c.count) * u128::from(ns)
    };
    let fits = |ns| charges.iter().all(|c| elapsed(c, ns) <= c.budget_ns.into());
    check(
        b.next_ns <= 120833 && b.next_ns.checked_sub(1) == b.ceiling_ns,
        "non-adjacent device prices",
    )?;
    let first = charges
        .iter()
        .find(|c| elapsed(c, b.next_ns) > c.budget_ns.into())
        .ok_or_else(|| invalid("next device price is still funded"))?;
    check(
        b.binding == first.label
            && b.budget_ns == first.budget_ns
            && b.next_used_ns as u128 == elapsed(first, b.next_ns)
            && b.used_ns.map(u128::from) == b.ceiling_ns.map(|ns| elapsed(first, ns))
            && b.ceiling_ns.is_none_or(fits)
            && fits(probe) == b.probe_fits,
        "device witness does not reconcile",
    )?;
    check(
        match b.second_force_ceiling_ns {
            None => !fits(0),
            Some(ns) => ns <= 60416 && fits(2 * ns) && !fits(2 * (ns + 1)),
        },
        "two-force witness does not reconcile",
    )
}

pub(super) fn verify(
    profile: &Profile,
    p: &Prices,
    inputs: &Inputs,
    counts: &[rank::Counts],
    work: &[frontier_space::Plan],
) -> Result<()> {
    check(
        profile.links.len() == p.links_gbps.len() && counts.len() == inputs.windows.len(),
        "incomplete clock grid",
    )?;
    let mut peak = 0;
    for (l, &gbps) in profile.links.iter().zip(&p.links_gbps) {
        let mut rows = Vec::new();
        for (w, n) in inputs.windows.iter().zip(counts) {
            let cost = posting_cost(profile, n.postings, n.vocabulary, n.literals);
            let c = captured(w, cost, p, gbps);
            peak = peak.max((c.wire_bytes * 800_000_000).div_ceil(c.budget_ns));
            rows.push(c);
        }
        for (cal, base) in work.iter().enumerate() {
            for mix in [0, 1000] {
                let c = sustained(profile, &base.workload, cal, mix, gbps);
                peak = peak.max(c.wire_bytes);
                rows.push(c);
            }
        }
        check(
            l.gbps == gbps && l.charges == rows,
            "incorrect traffic or causal charge",
        )?;
        endpoints(&rows, &l.recorded, false, p.probe_device_ns)?;
        endpoints(&rows, &l.coalesced, true, p.probe_device_ns)?;
    }
    check(
        peak == profile.ingress_bps,
        "incorrect shared order traffic",
    )
}

#[test]
fn hidden_costs_and_false_witnesses_are_rejected() {
    let (plan, base, designs) = Plan::parse(PREVIOUS, SOURCES).unwrap();
    let prices = super::super::tests::menu();
    let inputs: Inputs = serde_json::from_slice(super::super::CAPTURE).unwrap();
    let costs = vec![
        rank::Counts {
            postings: 480,
            vocabulary: 192,
            literals: 2000
        };
        10
    ];
    let work = [base.clone(), base];
    let d = designs
        .into_iter()
        .find(|d| d.id() == "indexed-array8-run-literal-8-unit-foreground")
        .unwrap();
    let mut clock = profile(&plan, &prices, &inputs, &costs, &work, d).unwrap();
    let valid = |c: &Profile| verify(c, &prices, &inputs, &costs, &work).is_ok();
    assert!(valid(&clock));
    clock.links[0].charges[7].saved_ns += 4000;
    assert!(!valid(&clock));
    clock.links[0].charges[7].saved_ns -= 4000;
    clock.links[0].charges[11].index_bytes -= 1;
    assert!(!valid(&clock));
    clock.links[0].charges[11].index_bytes += 1;
    clock.links[2].coalesced.next_ns += 1;
    assert!(!valid(&clock));
    clock.links[2].coalesced.next_ns -= 1;
    clock.links[2].recorded.second_force_ceiling_ns = Some(u64::MAX);
    assert!(!valid(&clock));
}
