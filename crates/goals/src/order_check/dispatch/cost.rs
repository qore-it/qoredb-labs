use super::*;
use audit::Window;

#[derive(Serialize)]
pub(super) struct Row {
    ordinal: usize,
    useful: u64,
    pub budget_ns: u64,
    framed_bytes: u64,
    peak_frame: u64,
    late_inputs_ns: u64,
    preparation_ns: u64,
    acceptance_and_apply_ns: u64,
    through_ack_ns: u64,
    through_read_ns: u64,
    drain_ns: u64,
    complete_ns: u64,
    rounds: u64,
    live_scatter_ns: u64,
    outside_peers_ns: u64,
    phases: audit::Phases,
    replay_ns: u64,
    replay_cpu_ns: u64,
    replay_lanes_at_target: u64,
    prices: [Charge; 2],
}

#[derive(Serialize)]
struct Charge {
    gbps: u64,
    wire_and_caller_ns: u64,
    free_service_ns: u64,
    original_ns: u64,
    shorter_flight_ns: u64,
    remaining_device_ns: Option<u64>,
}

fn bill(base: &Value, w: Window, label: &str, pending: bool) -> Result<Charge> {
    let gbps = number(base, "gbps")?;
    let work = base["scan"]["rows"]
        .as_array()
        .and_then(|rows| rows.iter().find(|v| v["label"] == label))
        .ok_or_else(|| bad("no prior price for measured history"))?;
    let turns = number(
        work,
        if pending {
            "grouped_rounds"
        } else {
            "rounds_before_grouping"
        },
    )?;
    let budget = number(work, "budget_ns")?;
    require(
        budget == w.useful * 8 && w.rounds == turns && matches!(gbps, 50 | 100),
        "live caller count or payload differs from price",
    )?;
    let wire_and_caller_ns = number(work, "wire_ns")? + number(work, "caller_ns")?;
    let free_service_ns = w.replay_ns + wire_and_caller_ns;
    let fixed = free_service_ns + number(work, "base_local_ns")?;
    let original_ns = fixed + 4000 * turns + 32000;
    Ok(Charge {
        gbps,
        wire_and_caller_ns,
        free_service_ns,
        original_ns,
        shorter_flight_ns: fixed + 2000 * turns + 32000,
        remaining_device_ns: budget.checked_sub(fixed + 4000 * turns),
    })
}

pub(super) fn row(
    space: &Value,
    case: Case,
    ordinal: usize,
    w: Window,
    s: &order::wave::Step,
    from: u64,
) -> Result<Row> {
    let budget_ns = w.useful * 8;
    let label = format!("{:?}:{ordinal}", case.shape);
    let price = |k: usize| bill(&space["clocks"]["scenarios"][k], w, &label, case.pending);
    let prices = [price(0)?, price(1)?];
    let through_read_ns = s.read_ns - from;
    require(
        prices[0].gbps == 50
            && prices[1].gbps == 100
            && w.outside_ns <= w.live_ns
            && w.live_ns <= through_read_ns
            && w.peak_frame <= voter::FRAME,
        "dispatch charges overlap",
    )?;
    Ok(Row {
        ordinal,
        useful: w.useful,
        budget_ns,
        framed_bytes: w.bytes,
        peak_frame: w.peak_frame,
        late_inputs_ns: s.inputs_ns - from,
        preparation_ns: s.launched_ns - s.inputs_ns,
        acceptance_and_apply_ns: s.ack_ns - s.release_ns,
        through_ack_ns: s.ack_ns - from,
        through_read_ns,
        drain_ns: s.flushed_ns - s.read_ns,
        complete_ns: s.end_ns - from,
        rounds: w.rounds,
        live_scatter_ns: w.live_ns,
        outside_peers_ns: w.outside_ns,
        phases: w.phases,
        replay_ns: w.replay_ns,
        replay_cpu_ns: w.replay_cpu_ns,
        replay_lanes_at_target: w.replay_cpu_ns.div_ceil(budget_ns),
        prices,
    })
}

fn stats(rows: &[&Row]) -> Value {
    let med = |read: fn(&Row) -> u64| median(&mut rows.iter().map(|r| read(r)).collect::<Vec<_>>());
    let fits = |test: fn(&Row) -> bool| rows.iter().filter(|r| test(r)).count();
    let links = [0, 1].map(|k| {
        let fits = |read: fn(&Charge) -> u64| {
            rows.iter()
                .filter(|w| read(&w.prices[k]) <= w.budget_ns)
                .count()
        };
        json!({"gbps":rows[0].prices[k].gbps,"free_service":fits(|p|p.free_service_ns),
            "original":fits(|p|p.original_ns),"one_us_flight":fits(|p|p.shorter_flight_ns)})
    });
    json!({"windows":rows.len(),"rounds":rows[0].rounds,"budget_ns":rows[0].budget_ns,
        "min_replay_ns":rows.iter().map(|w|w.replay_ns).min(),
        "median_replay_ns":med(|w|w.replay_ns),"max_replay_ns":rows.iter().map(|w|w.replay_ns).max(),
        "median_replay_cpu_ns":med(|w|w.replay_cpu_ns),"median_outside_peers_ns":med(|w|w.outside_peers_ns),
        "median_live_publish_ns":med(|w|w.phases.publish_ns),"median_live_apply_ns":med(|w|w.phases.apply_ns),
        "median_ledger_ns":med(|w|w.phases.longest_ledger_ns),
        "median_replay_entry_ns":med(|w|w.phases.replay_entry_ns),"median_replay_exit_ns":med(|w|w.phases.replay_exit_ns),
        "median_late_inputs_ns":med(|w|w.late_inputs_ns),"median_preparation_ns":med(|w|w.preparation_ns),
        "median_accept_and_apply_ns":med(|w|w.acceptance_and_apply_ns),"median_ack_ns":med(|w|w.through_ack_ns),
        "median_read_ns":med(|w|w.through_read_ns),"median_complete_ns":med(|w|w.complete_ns),
        "live_read_fits":fits(|w|w.through_read_ns<=w.budget_ns),
        "through_drain_fits":fits(|w|w.complete_ns<=w.budget_ns),
        "replay_alone_fits":fits(|w|w.replay_ns<=w.budget_ns),
        "replay_cpu_fits":fits(|w|w.replay_lanes_at_target<=voter::LANES),"links":links})
}

pub(super) fn compare(samples: &[Trial]) -> Result<Value> {
    let mut families = vec![];
    for name in ["guarded", "reply", "pending"] {
        let mut arms = vec![];
        for arm in [Arm::Scoped, Arm::Resident] {
            let trials = samples
                .iter()
                .filter(|s| s.mode == name && s.arm == arm)
                .collect::<Vec<_>>();
            let n = evidence::REPEATS as usize;
            require(
                trials.len() == n && trials.iter().all(|t| t.windows.len() == 3),
                "missing paired history",
            )?;
            let later = trials
                .iter()
                .flat_map(|s| &s.windows[1..])
                .collect::<Vec<_>>();
            let med = |read: fn(&Trial) -> u64| {
                median(&mut trials.iter().map(|t| read(t)).collect::<Vec<_>>())
            };
            arms.push(json!({"arm":arm,"later":stats(&later),
                "median_worker_setup_ns":med(|t|t.setup_ns),"median_early_input_ns":med(|t|t.early_inputs_ns),
                "median_history_ns":med(|t|t.through_drain_ns),"median_live_cpu_ns":med(|t|t.process_cpu_ns),
                "median_live_cpu_lanes":med(|t|t.live_cpu_lanes_at_target)}));
        }
        let mut wins = [0; 4];
        let mut order = [0; 2];
        for pair in samples
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|p| p[0].mode == name)
        {
            let i = usize::from(pair[0].arm != Arm::Scoped);
            order[i] += 1;
            let (before, after) = (&pair[i], &pair[1 - i]);
            for (a, b) in before.windows[1..].iter().zip(&after.windows[1..]) {
                require(
                    a.useful == b.useful
                        && a.framed_bytes == b.framed_bytes
                        && a.rounds == b.rounds,
                    "different paired work",
                )?;
                wins[0] += usize::from(b.replay_ns < a.replay_ns);
                wins[1] += usize::from(b.outside_peers_ns < a.outside_peers_ns);
                wins[2] += usize::from(b.through_read_ns < a.through_read_ns);
                wins[3] += usize::from(b.complete_ns < a.complete_ns);
            }
        }
        require(order == [3, 3], "unbalanced pairs")?;
        families.push(json!({"mode":name,"arms":arms,"resident_faster_later":wins,"first":order}));
    }
    let all = || samples.iter().flat_map(|t| &t.windows);
    Ok(
        json!({"histories":samples.len(),"windows":all().count(),"rounds":all().map(|w|w.rounds).sum::<u64>(),
        "bytes":all().map(|w|w.framed_bytes).sum::<u64>(),"peak_frame":all().map(|w|w.peak_frame).max(),
        "useful":all().map(|w|w.useful).sum::<u64>(),"live_fits":all().filter(|w|w.complete_ns<=w.budget_ns).count(),
        "paired_order":["replay","outside_peers","through_read","complete"],"families":families}),
    )
}

#[test]
fn free_service_cannot_drop_the_caller_or_an_unavailable_voter() {
    let mut sample = Window {
        phases: audit::Phases::default(),
        useful: 15104,
        rounds: 14,
        live_ns: 1,
        outside_ns: 0,
        replay_ns: 24392,
        replay_cpu_ns: 1,
        bytes: 100,
        peak_frame: 10,
    };
    let price = json!({"gbps":100,"scan":{"rows":[{"label":"Reply:2","budget_ns":120832,
        "rounds_before_grouping":14,"grouped_rounds":8,"wire_ns":4640,"caller_ns":16000,"base_local_ns":19800}]}});
    let charged = bill(&price, sample, "Reply:2", false).unwrap();
    assert_eq!(charged.free_service_ns, 45032);
    assert_eq!(charged.remaining_device_ns, Some(0));
    sample.replay_ns += 1;
    assert_eq!(
        bill(&price, sample, "Reply:2", false)
            .unwrap()
            .remaining_device_ns,
        None
    );
    assert!(bill(&price, sample, "Reply:2", true).is_err());
    sample.rounds = 8;
    assert_eq!(
        bill(&price, sample, "Reply:2", true)
            .unwrap()
            .remaining_device_ns,
        Some(23999)
    );
}
