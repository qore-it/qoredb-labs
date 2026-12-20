use super::*;

fn fixture() -> Result<(
    Plan64,
    Plan,
    frontier_space::Plan,
    Design,
    traffic::Graph,
    Vec<traffic::Traffic>,
)> {
    let p: Plan64 = serde_json::from_slice(FROZEN)?;
    let (plan, b, mut designs) = base()?;
    designs.retain(|d| {
        d.placement == Placement::Array8
            && d.authority == Authority::Indexed
            && d.repair == Repair::Unit
            && d.serving == Serving::Scan
    });
    let design = designs
        .into_iter()
        .find(|d| d.priority == Priority::Foreground)
        .ok_or_else(|| invalid("missing scan design"))?;
    let route = traffic::Route::ALL
        .into_iter()
        .find(|r| r.key() == "one-cycle")
        .ok_or_else(|| invalid("missing one-cycle"))?;
    let graph = route.graph();
    let traffic = plan
        .scenarios
        .iter()
        .map(|s| {
            let card = b
                .price(
                    frontier_space::Scenario {
                        small: s.small.into(),
                        pb: s.pb.into(),
                        private: true,
                        placement: frontier_space::Placement::Array8,
                        helper_pct: s.helper_pct.into(),
                    },
                    design.frontier(),
                )
                .card;
            let t = graph.traffic(&card, &p)?;
            conservation::check_traffic(&graph, &card, &p, &t)?;
            Ok(t)
        })
        .collect::<Result<Vec<_>>>()?;
    Ok((p, plan, b, design, graph, traffic))
}

#[test]
fn rates_match_the_declared_integer_contract() {
    let full = rates(FULL).unwrap();
    assert_eq!(
        (
            full.per,
            full.hot,
            full.stock,
            full.space,
            full.audit,
            full.repair
        ),
        (
            1_543_741_440,
            4_631_224_320,
            400_137_781_248_000,
            1_000_344_453_120_000,
            154_374_144,
            220_534_492,
        )
    );
    assert_eq!(full.order, 793_821_871);
    assert_eq!(full.search, 0);
    let frontier = rates(FRONTIER).unwrap();
    assert_eq!(
        (
            frontier.per,
            frontier.hot,
            frontier.stock,
            frontier.space,
            frontier.audit,
            frontier.repair
        ),
        (
            823_328_768,
            2_469_986_304,
            213_406_816_665_600,
            533_517_041_664_000,
            82_332_877,
            117_618_396,
        )
    );
    assert_eq!(frontier.order, 690_905_775);
    assert_eq!(frontier.search, 835_584_000);
    assert!(rates(0).is_err());
    assert!(rates(81_921).is_err());
    assert!(rates(196_607).is_err());
}

#[test]
fn rates_keep_ceilings_reserve_and_16x_bounds() {
    for projection in [FULL, FRONTIER] {
        let r = rates(projection).unwrap();
        let f = u128::from(projection);
        assert_eq!(r.per, (f + LEDGER_CAP).div_ceil(2) * DECISIONS_PER_S);
        assert_eq!(r.hot, 3 * r.per);
        assert_eq!(r.stock, r.hot * DAY);
        assert!(r.space * 80 >= r.stock * 200);
        assert!((r.space - 1) * 80 < r.stock * 200);
        assert!(r.audit * MONTH >= r.stock);
        assert!((r.audit - 1) * MONTH < r.stock);
        assert!(r.repair * WEEK >= r.per * DAY);
        assert!((r.repair - 1) * WEEK < r.per * DAY);
        assert_eq!(u128::from(r.order), u128::from(PRIOR_ORDER) + r.repair);
        assert!(r.order > PRIOR_ORDER);
        assert!(u128::from(r.order) < 5_000_000_000);
        let hot_decision = (f + LEDGER_CAP).div_ceil(2) * 3;
        let far = no_retirement(projection).unwrap();
        assert_eq!(far["bytes_per_decision"], json!(hot_decision));
        assert_eq!(
            far["ratio_ceil"],
            json!(hot_decision.div_ceil(USEFUL_BYTES))
        );
        assert_eq!(far["within_16x_limit"], json!(false));
    }
}

#[test]
fn lifecycle_charges_split_pool_source_and_target_without_retained_payload() {
    let (_, plan, b, design, _, _) = fixture().unwrap();
    let mut scenario = plan.scenarios[0].clone();
    scenario.device = Device::Protected;
    scenario.capacity_pct = 300;
    scenario.owners = 2;
    scenario.lanes = 11;
    let mut m = Model::build(&plan, &b, &scenario, design).unwrap();
    let stored = m.stored_bytes;
    let payload = m.payload_growth_bytes;
    let private = m.private_slots_bytes;
    let memory = m.memory_bytes;
    let space = m.growing_space_bytes;
    let before: Vec<[u128; 8]> = m.phases.iter().map(|p| p.foreground_per_s).collect();
    let r = rates(FRONTIER).unwrap();
    apply_lifecycle(&mut m, &r, scenario.burst_pct).unwrap();
    assert_eq!(m.stored_bytes, stored);
    assert_eq!(m.payload_growth_bytes, payload);
    assert_eq!(m.private_slots_bytes, private);
    assert_eq!(m.memory_bytes, memory + EXTRA_MEMORY);
    assert_eq!(m.growing_space_bytes, space + r.space);
    for (i, phase) in m.phases.iter().enumerate() {
        let search = if i == 0 {
            (r.search * u128::from(scenario.burst_pct)).div_ceil(100)
        } else {
            r.search
        };
        assert_eq!(
            phase.foreground_per_s[1] - before[i][1],
            3 * r.hot + r.audit + 2 * r.repair + search
        );
        assert_eq!(
            phase.foreground_per_s[2] - before[i][2],
            (2 * r.hot + r.audit + search).div_ceil(6) + r.repair
        );
        assert_eq!(
            phase.foreground_per_s[6] - before[i][6],
            2 * r.per + r.repair
        );
    }
    assert_eq!(m.cost_pool_bytes, cost_pool(&m).unwrap());
    assert!(m.cost_pool_bytes > 0);
    m.phases.pop();
    assert!(apply_lifecycle(&mut m, &r, scenario.burst_pct).is_err());
}

#[test]
fn pressure_is_reported_through_the_independent_outcome_mask() {
    let (p, plan, b, design, graph, traffic) = fixture().unwrap();
    let services = ports::services(&p);
    let mut pressure = rates(FRONTIER).unwrap();
    pressure.space = 1_000_000_000_000_000_000;
    let context = Context {
        p: &p,
        plan: &plan,
        base: &b,
        design,
        graph: &graph,
        traffic: &traffic,
        service: services[6],
        rates: pressure,
    };
    let evaluation = audit_point(&context, [300, 2, 11]).unwrap();
    assert!(!evaluation.fits);
    assert_eq!(evaluation.observations.len(), plan.scenarios.len());
    assert!(evaluation.observations.iter().all(|o| {
        o["mask"]
            .as_u64()
            .is_some_and(|m| m & u64::from(MASK_STOCK) != 0)
            && o["space_fits"] == false
            && o["queue_ms"].is_u64()
            && o["urgent"].is_u64()
            && o["week"].is_u64()
            && o["month"].is_u64()
    }));
    let witness = witness_view(&plan, "max_cap_failure", 300, evaluation).unwrap();
    assert_eq!(witness["kind"], "max_cap_failure");
    assert_eq!(
        witness["mask"].as_u64().unwrap() & u64::from(MASK_STOCK),
        32
    );
    assert_eq!(witness["reason"], "stock");
    assert!(
        witness["failed_scenarios"]
            .as_array()
            .is_some_and(|v| v.len() == 7)
    );
}
