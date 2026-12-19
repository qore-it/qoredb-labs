use super::*;

fn frozen() -> Plan64 {
    serde_json::from_slice(super::super::FROZEN).unwrap()
}

fn sample_card() -> frontier_space::Card {
    let (_, base, designs) = super::super::base().unwrap();
    let scenario = base
        .scenarios()
        .into_iter()
        .find(|s| s.placement == frontier_space::Placement::Array8)
        .unwrap();
    base.price(scenario, designs[0].frontier()).card
}

#[test]
fn an_unpaid_endpoint_or_earlier_release_must_not_pass() {
    let p = frozen();
    let (plan, b, ds) = super::super::base().unwrap();
    let s = plan.scenarios.iter().find(|s| s.id == "link-loss").unwrap();
    let d = ds
        .into_iter()
        .find(|d| d.id() == "indexed-array8-scan-none-0-unit-foreground")
        .unwrap();
    let m = simulation::Model::build(&plan, &b, s, d).unwrap();
    let card = b
        .price(
            frontier_space::Scenario {
                small: 0,
                pb: 2,
                private: true,
                placement: frontier_space::Placement::Array8,
                helper_pct: 25,
            },
            d.frontier(),
        )
        .card;
    let t = traffic::Route::ALL[2].graph().traffic(&card, &p).unwrap();
    let service = ports::services(&p)[7];
    let order = 442_266_950;
    let valid = [0, 3]
        .map(|n| ports::Reservation::new(&p, &t, service, order, &m.phases[n].capacity_per_s));
    let verify = |q: &[ports::Reservation; 2]| endpoints(s, service, &t, order, q);
    verify(&valid).unwrap();
    assert_eq!(valid[0].port.member, 5);
    let mut bad = valid.clone();
    bad[0] = valid[1].clone();
    assert!(verify(&bad).is_err());
    let mut bad = valid.clone();
    bad[0].cpu.restored_per_s += 1;
    assert!(verify(&bad).is_err());
    let mut bad = valid.clone();
    bad[1].switched.capacity += u128::from(order);
    assert!(verify(&bad).is_err());
    let mut bad = valid.clone();
    bad[0].shared_order = 0;
    assert!(verify(&bad).is_err());
}

fn rejects(
    graph: &traffic::Graph,
    card: &frontier_space::Card,
    p: &Plan64,
    bill: &traffic::Traffic,
) -> bool {
    check_traffic(graph, card, p, bill).is_err()
}

#[test]
fn every_path_and_edge_cell_is_reconciled() {
    let p = frozen();
    let card = sample_card();
    for route in traffic::Route::ALL {
        let graph = route.graph();
        let bill = graph.traffic(&card, &p).unwrap();
        assert!(check_traffic(&graph, &card, &p, &bill).is_ok());
        for i in 0..6 {
            for j in 0..7 {
                let mut bad = route.graph();
                bad.packets[i][j] = if bad.packets[i][j] == 0 {
                    1
                } else {
                    bad.packets[i][j] - 1
                };
                assert!(rejects(&bad, &card, &p, &bill));
            }
        }
        let mut bad = route.graph();
        bad.route = traffic::Route {
            groups: route.groups,
            rotate: !route.rotate,
        };
        assert!(rejects(&bad, &card, &p, &bill));
        let mut bad = route.graph();
        bad.route = traffic::Route {
            groups: 3,
            rotate: false,
        };
        assert!(rejects(&bad, &card, &p, &bill));
    }
}

#[test]
fn compute_working_set_and_bill_mutations_are_rejected() {
    let p = frozen();
    let card = sample_card();
    for route in traffic::Route::ALL {
        let graph = route.graph();
        let bill = graph.traffic(&card, &p).unwrap();
        for delta in [
            1u128,
            8 * traffic::PACKET,
            traffic::FRAME,
            traffic::UNIT,
            16 * 8 * traffic::PACKET,
        ] {
            for node in [0usize, 6] {
                let mut bad = route.graph();
                bad.operations[node] += delta;
                assert!(rejects(&bad, &card, &p, &bill));
            }
        }
        for node in 0..7 {
            let mut bad = route.graph();
            bad.operations[node] -= 1;
            assert!(rejects(&bad, &card, &p, &bill));
        }
        for delta in [1u128, traffic::CYCLE] {
            let mut bad = route.graph();
            bad.scratch_bytes += delta;
            assert!(rejects(&bad, &card, &p, &bill));
        }
        let mut bad = route.graph();
        bad.scratch_bytes -= 1;
        assert!(rejects(&bad, &card, &p, &bill));
        let reject = |edit: &dyn Fn(&mut traffic::Traffic)| {
            let mut bad = bill.clone();
            edit(&mut bad);
            assert!(rejects(&graph, &card, &p, &bad));
        };
        reject(&|x| x.block += 1);
        reject(&|x| x.cycles += 1);
        reject(&|x| x.retry_cycles += 1);
        reject(&|x| x.extra_target += 1);
        for i in 0..6 {
            reject(&|x| x.donor[i] += 1);
            reject(&|x| x.tx[i] += 1);
            reject(&|x| x.rx[i] += 1);
        }
        for i in 0..7 {
            reject(&|x| x.cpu[i] += 1);
        }
        reject(&|x| x.ingress += 1);
        reject(&|x| x.fabric += 1);
        reject(&|x| {
            x.ingress -= 1;
            x.fabric -= 1;
        });
    }
}

#[test]
fn whole_block_retry_hot_split_and_card_checks_are_enforced() {
    let p = frozen();
    let base = sample_card();
    let graph = traffic::Route::ALL[0].graph();
    let mut card = base.clone();
    for (blocks, retries) in [(100u128, 1u128), (101, 2), (199, 2), (200, 2), (201, 3)] {
        card.cold_repair = blocks * traffic::CYCLE;
        card.repair = card.hot_repair + card.cold_repair;
        let bill = graph.traffic(&card, &p).unwrap();
        assert_eq!((bill.cycles, bill.retry_cycles), (blocks, retries));
        assert!(check_traffic(&graph, &card, &p, &bill).is_ok());
    }
    card.cold_repair = 101 * traffic::CYCLE - 1;
    card.repair = card.hot_repair + card.cold_repair;
    let bill = graph.traffic(&card, &p).unwrap();
    assert_eq!((bill.cycles, bill.retry_cycles), (101, 2));
    assert_eq!(bill.extra_target, 2 * traffic::CYCLE + 1);
    assert!(check_traffic(&graph, &card, &p, &bill).is_ok());
    let mut floor = bill.clone();
    floor.retry_cycles = 1;
    assert!(rejects(&graph, &card, &p, &floor));

    card.hot_repair = 1;
    card.cold_repair = traffic::CYCLE;
    card.repair = card.hot_repair + card.cold_repair;
    let bill = graph.traffic(&card, &p).unwrap();
    assert!(check_traffic(&graph, &card, &p, &bill).is_ok());
    assert_eq!(bill.donor[0] - bill.donor[2], 1);
    assert_eq!(bill.tx[1] - bill.tx[2], 1);
    assert_eq!(bill.cpu[0] - bill.cpu[2], 2);
    let count = bill.cycles + bill.retry_cycles;
    assert_eq!(bill.cpu[6] - graph.operations[6] * count, 4);
    let mut bad = bill.clone();
    bad.donor[0] -= 1;
    assert!(rejects(&graph, &card, &p, &bad));
    let mut bad = bill.clone();
    bad.tx[1] -= 1;
    assert!(rejects(&graph, &card, &p, &bad));
    let mut bad = bill.clone();
    bad.cpu[0] -= 2;
    assert!(rejects(&graph, &card, &p, &bad));
    let mut bad = bill.clone();
    bad.cpu[6] -= 4;
    assert!(rejects(&graph, &card, &p, &bad));

    let mut inconsistent = card.clone();
    inconsistent.repair += 1;
    let bad_bill = graph.traffic(&inconsistent, &p).unwrap();
    assert!(rejects(&graph, &inconsistent, &p, &bad_bill));

    let mut raw: serde_json::Value = serde_json::from_slice(super::super::FROZEN).unwrap();
    raw["retry_every"] = serde_json::json!(0);
    let zero: Plan64 = serde_json::from_slice(&serde_json::to_vec(&raw).unwrap()).unwrap();
    assert!(rejects(&graph, &card, &zero, &bill));
}
