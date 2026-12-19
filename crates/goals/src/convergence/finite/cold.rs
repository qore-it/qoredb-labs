use super::super::{audit, plan::Device};
use super::*;
use simulation::{Market, Model};

// For each owner/width pair, keep the first pass and the preceding failure.
#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(super) struct Crossing(pub(super) Option<u64>, pub(super) Option<[u8; 3]>);

#[derive(Serialize)]
pub(super) struct Band {
    pub(super) shared_gbps: Option<u64>,
    pub(super) crossings: Vec<Crossing>,
    pub(super) minimal: Vec<[u64; 3]>,
}

#[derive(Serialize)]
pub(super) struct Candidate {
    pub(super) id: String,
    pub(super) clock: usize,
    pub(super) bands: Vec<Band>,
    pub(super) audited_phases: u64,
}

fn allocation(p: &Prices, i: usize) -> (u64, u64) {
    (1 + (i / p.lanes.len()) as u64, p.lanes[i % p.lanes.len()])
}

fn pareto<const N: usize>(values: &mut Vec<[u64; N]>) {
    values.sort_unstable();
    values.dedup();
    let mut kept = vec![];
    for &v in values.iter() {
        if !kept
            .iter()
            .any(|prior: &[u64; N]| prior.iter().zip(v).all(|(a, b)| *a <= b))
        {
            kept.push(v);
        }
    }
    *values = kept;
}

fn charge_ingress(m: &mut Model, gbps: u64, rate: u64) {
    for phase in &mut m.phases {
        phase.capacity_per_s[5] = phase.capacity_per_s[5].min(u128::from(gbps) * 100_000_000);
        phase.foreground_per_s[5] += u128::from(rate);
        m.cost_link_bytes += u128::from(rate) * (phase.to_s - phase.from_s);
    }
}

fn test(m: &Model) -> Result<u8> {
    let out = m.run(0, true)?;
    audit::verify(m, &out)?;
    // The unshared decision lane is evaluated separately at every link price.
    check(
        m.phases.iter().all(|p| p.repair_charge[0] == 0),
        "coupled decision resource",
    )?;
    Ok(out.failed & !1)
}

pub(super) fn solve(
    plan: &Plan,
    prices: &Prices,
    workloads: &[frontier_space::Plan],
    profile: &hot::Profile,
    idx: usize,
    d: Design,
) -> Result<Candidate> {
    let count = prices.lanes.len() * prices.max_owners_per_2pb as usize;
    let mut bands = std::iter::once(None)
        .chain(prices.links_gbps.iter().copied().map(Some))
        .map(|shared_gbps| Band {
            shared_gbps,
            crossings: vec![Crossing::default(); count],
            minimal: vec![],
        })
        .collect::<Vec<_>>();
    let mut audited_phases = 0;
    for pct in 100..=prices.max_capacity_pct {
        let mut active = bands
            .iter()
            .map(|b| {
                b.crossings
                    .iter()
                    .map(|v| v.0.is_none())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        if active.iter().flatten().all(|v| !*v) {
            break;
        }
        'regimes: for (cal, work) in workloads.iter().enumerate() {
            for (i, base) in plan.scenarios.iter().enumerate() {
                if active.iter().flatten().all(|v| !*v) {
                    break 'regimes;
                }
                let mut s = base.clone();
                s.capacity_pct = pct;
                s.device = Device::Protected;
                let market = Market::new(work, &s, d);
                for j in 0..count {
                    if !active.iter().any(|v| v[j]) {
                        continue;
                    }
                    let (owners, lanes) = allocation(prices, j);
                    let mut model = market.price(plan, owners * s.pb / 2, lanes)?;
                    let capacity = model
                        .phases
                        .iter()
                        .map(|p| p.capacity_per_s[5])
                        .collect::<Vec<_>>();
                    let mut shared = false;
                    for (k, band) in bands.iter_mut().enumerate() {
                        if !active[k][j] {
                            continue;
                        }
                        if let Some(gbps) = band.shared_gbps {
                            if !shared {
                                charge_ingress(&mut model, gbps, profile.ingress_bps);
                                shared = true;
                            } else {
                                for (p, &cap) in model.phases.iter_mut().zip(&capacity) {
                                    p.capacity_per_s[5] = cap.min(u128::from(gbps) * 100_000_000);
                                }
                            }
                        }
                        let failed = test(&model)?;
                        audited_phases += 4;
                        if failed != 0 {
                            active[k][j] = false;
                            band.crossings[j].1 = Some([cal as u8, i as u8, failed]);
                        }
                    }
                }
            }
        }
        for (band, valid) in bands.iter_mut().zip(active) {
            for (cell, pass) in band.crossings.iter_mut().zip(valid) {
                if pass {
                    cell.0 = Some(pct);
                }
            }
        }
    }
    for band in &mut bands {
        for (i, cell) in band.crossings.iter().enumerate() {
            check(
                cell.1.is_some() == (cell.0 != Some(100)),
                "missing failed neighbor",
            )?;
            if let Some(cap) = cell.0 {
                let (owners, lanes) = allocation(prices, i);
                band.minimal.push([cap, owners, lanes]);
            }
        }
        pareto(&mut band.minimal);
    }
    Ok(Candidate {
        id: d.id(),
        clock: idx,
        bands,
        audited_phases,
    })
}

fn priced(
    rows: &[Candidate],
    clocks: &[hot::Profile],
    p: &Prices,
    k: usize,
    shared: bool,
    combine: bool,
) -> Value {
    let mut boundary = vec![];
    let mut at_probe = vec![];
    let mut local = 0;
    let mut second = 0;
    let mut cold = 0;
    let mut positive = 0;
    let mut designs = vec![];
    for row in rows {
        let curve = &clocks[row.clock].links[k];
        let limit = if combine {
            &curve.coalesced
        } else {
            &curve.recorded
        };
        let band = &row.bands[if shared { k + 1 } else { 0 }];
        if band.minimal.is_empty() {
            continue;
        }
        cold += 1;
        if let Some(ns) = limit.ceiling_ns.filter(|n| *n > 0) {
            positive += 1;
            for &[cap, owners, lanes] in &band.minimal {
                boundary.push([cap, owners, lanes, 1_000_000 - ns]);
            }
            local += usize::from(ns >= 646_641);
            second += usize::from(ns / 2 >= p.probe_device_ns);
            if limit.probe_fits {
                designs.push(&row.id);
                at_probe.extend_from_slice(&band.minimal);
            }
        }
    }
    pareto(&mut at_probe);
    pareto(&mut boundary);
    for point in &mut boundary {
        point[3] = 1_000_000 - point[3];
    }
    json!({"cold_designs":cold,"positive_device":positive,"probe_designs":designs,
        "probe_frontier":at_probe,"two_force_at_probe":second,"local_device":local,"frontier":boundary})
}

pub(super) fn summarize(rows: &[Candidate], clocks: &[hot::Profile], p: &Prices) -> Value {
    let bands = p
        .links_gbps
        .iter()
        .enumerate()
        .map(|(k, &gbps)| {
            json!({
                "gbps":gbps,"shared":priced(rows,clocks,p,k,true,false),
                "dedicated":priced(rows,clocks,p,k,false,false),
                "coalesced_shared":priced(rows,clocks,p,k,true,true),
                "coalesced_dedicated":priced(rows,clocks,p,k,false,true),
            })
        })
        .collect::<Vec<_>>();
    let points = rows
        .iter()
        .flat_map(|c| &c.bands)
        .flat_map(|b| &b.crossings);
    let trials = points
        .clone()
        .map(|v| v.0.unwrap_or(p.max_capacity_pct) - 99)
        .sum::<u64>();
    json!({"designs":rows.len(),"coordinates":points.count(),"capacity_trials":trials,
        "audited_phases":rows.iter().map(|r|r.audited_phases).sum::<u64>(),
        "frontier_order":["capacity_pct","owners_per_2pb","lanes_per_owner","max_device_ns"],
        "probe_frontier_order":["capacity_pct","owners_per_2pb","lanes_per_owner"],
        "crossing_order":["first_capacity_pct","prior_failure_or_cap_failure"],
        "failure_order":["calibration","scenario","resource_mask"],"prices":bands})
}

#[test]
fn dominated_points_do_not_hide_width_and_bandwidth_trades() {
    let mut points = vec![
        [154, 2, 8],
        [150, 3, 8],
        [155, 2, 8],
        [154, 2, 8],
        [150, 3, 7],
        [175, 1, 9],
        [210, 4, 1],
    ];
    pareto(&mut points);
    assert_eq!(points, [[150, 3, 7], [154, 2, 8], [175, 1, 9], [210, 4, 1]]);
}
