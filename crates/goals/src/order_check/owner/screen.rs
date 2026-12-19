use super::*;
use audit::Totals;
use data::Path as Arm;
use qoredb_goals::convergence::{
    owner::{Budget, Funding, Link},
    voter::LANES,
};

const MODES: [&str; 3] = ["guarded", "reply", "pending"];
const ARMS: [Arm; 4] = [Arm::Resident, Arm::Polled, Arm::Serial, Arm::Ready];

fn median_of(rows: &[&Totals], f: fn(&Totals) -> u64) -> u64 {
    median(&mut rows.iter().map(|r| f(r)).collect::<Vec<_>>())
}

fn charged_cpu(arm: Arm, w: &Totals, b: &Budget) -> u64 {
    let idle = if arm == Arm::Polled {
        3 * (b.budget_ns * 10 / 8)
    } else {
        0
    };
    w.cpu_ns.max(w.caller_cpu_ns + idle) + b.local_ns
}

fn at<'a>(link: &'a Link, r: &Row, g: usize) -> Result<&'a Budget> {
    let i = if r.mode == "guarded" { 3 } else { 6 };
    let b = link
        .rows
        .get(i + g)
        .ok_or_else(|| bad("missing D065 charge"))?;
    require(
        b.turns == r.windows[g].rounds && b.count == 1,
        "wrong charged round count",
    )?;
    Ok(b)
}

fn stats(rows: &[&Row], link: &Link) -> Result<Value> {
    let mut later = vec![];
    let mut cpu_pass = 0;
    let mut service_free = 0;
    let mut max_cpu = 0;
    let mut worst_credit = 0;
    let mut fits = [0; 3];
    let mut relief = [0; 3];
    for &r in rows {
        for g in 1..3 {
            let b = at(link, r, g)?;
            let w = &r.windows[g];
            later.push(w);
            let cpu = charged_cpu(r.arm, w, b);
            max_cpu = max_cpu.max(cpu.div_ceil(b.budget_ns));
            cpu_pass += usize::from(cpu <= LANES * b.budget_ns);
            service_free += usize::from(w.paid_ns + b.wire_and_caller_ns + b.tag_ns <= b.budget_ns);
            let allowance = b
                .allowance(1000, 32000)
                .ok_or_else(|| bad("no reference allowance"))?;
            worst_credit = worst_credit.max(w.paid_ns.saturating_sub(allowance));
            for (i, cost) in [
                w.paid_ns - w.register_ns,
                w.paid_ns - w.copy_ns,
                w.paid_ns - w.dispatch_ns,
            ]
            .into_iter()
            .enumerate()
            {
                relief[i] += usize::from(cost <= allowance);
            }
            for (i, cost) in [w.dispatch_ns, w.dispatch_ns + w.copy_ns, w.paid_ns]
                .into_iter()
                .enumerate()
            {
                fits[i] += usize::from(cost <= allowance);
            }
        }
    }
    let med = |f: fn(&Totals) -> u64| median_of(&later, f);
    Ok(json!({
        "gbps":link.gbps,"windows":later.len(),"median_dispatch_ns":med(|w|w.dispatch_ns),
        "median_copy_ns":med(|w|w.copy_ns),"median_register_ns":med(|w|w.register_ns),
        "median_register_plus_copy_ns":med(|w|w.register_ns+w.copy_ns),
        "median_outer_gaps_ns":med(|w|w.entry_ns+w.exit_ns),
        "median_paid_ns":med(|w|w.paid_ns),"min_paid_ns":later.iter().map(|w|w.paid_ns).min(),
        "max_paid_ns":later.iter().map(|w|w.paid_ns).max(),
        "median_caller_cpu_ns":med(|w|w.caller_cpu_ns),"median_process_cpu_ns":med(|w|w.cpu_ns),
        "continuous_cpu_fits":cpu_pass,"peak_required_contexts":max_cpu,
        "free_service_fits":service_free,"at_1us_32us":fits,"worst_deficit_ns":worst_credit,
        "ideal_single_removal_fits":relief
    }))
}

fn modes(rows: &[Row], space: &Funding) -> Result<Vec<Value>> {
    let mut result = vec![];
    for mode in MODES {
        let mut arms = vec![];
        let mut wins = [0; 3];
        let mut first = [0; 2];
        for arm in ARMS {
            let chosen = rows
                .iter()
                .filter(|r| r.mode == mode && r.arm == arm)
                .collect::<Vec<_>>();
            require(chosen.len() == 6, "unbalanced owner comparison")?;
            let costs = space
                .links
                .iter()
                .filter(|l| l.pending == (mode == "pending"))
                .map(|link| stats(&chosen, link))
                .collect::<Result<Vec<_>>>()?;
            let med =
                |f: fn(&Row) -> u64| median(&mut chosen.iter().map(|r| f(r)).collect::<Vec<_>>());
            arms.push(json!({"arm":arm,"prices":costs,"median_setup_ns":med(|r|r.startup_ns),
                "median_shutdown_ns":med(|r|r.shutdown_ns),"median_all_cpu_ns":med(|r|r.process_cpu_ns),
                "median_empty_polls":med(|r|r.empty_polls.unwrap_or_default())}));
        }
        for block in rows.as_chunks::<4>().0.iter().filter(|c| c[0].mode == mode) {
            let index = |arm| {
                block
                    .iter()
                    .position(|r| r.arm == arm)
                    .ok_or_else(|| bad("no matching arm"))
            };
            let (base, next) = (index(Arm::Resident)?, index(Arm::Polled)?);
            first[usize::from(next < base)] += 1;
            for g in 1..3 {
                let (a, b) = (block[base].windows[g], block[next].windows[g]);
                require(
                    a.jobs == b.jobs && a.rounds == b.rounds,
                    "unequal paired fan-out",
                )?;
                wins[0] += usize::from(b.dispatch_ns < a.dispatch_ns);
                wins[1] += usize::from(b.paid_ns < a.paid_ns);
                wins[2] += usize::from(b.cpu_ns < a.cpu_ns);
            }
        }
        require(first == [3, 3], "unbalanced owner order")?;
        result.push(json!({"mode":mode,"arms":arms,"first":first,"polled_wins":wins}));
    }
    Ok(result)
}

fn funded(link: &Link, space: &Funding) -> Result<bool> {
    let expected = if link.gbps == 50 {
        "one-cycle"
    } else {
        "two-fixed"
    };
    let route = space.report["cold"]["prices"]
        .as_array()
        .and_then(|rs| {
            rs.iter().find(|r| {
                r["route"] == expected && r["case"] == "shared" && r["shared_gbps"] == link.gbps
            })
        })
        .ok_or_else(|| bad("missing owner cold route"))?;
    let points = route["points"]
        .as_array()
        .ok_or_else(|| bad("missing funded points"))?;
    Ok(points.iter().any(|q| q["audit"]["fits"] == true))
}

fn screen(link: &Link, arm: Arm, rows: &[Row], cold: bool) -> Result<Value> {
    let selected = rows
        .iter()
        .filter(|r| r.arm == arm && (r.mode == "guarded" || (r.mode == "pending") == link.pending))
        .collect::<Vec<_>>();
    require(selected.len() == 12, "incomplete paired workloads")?;
    let mut prices = vec![];
    let mut cpu = 0;
    let independent = matches!(arm, Arm::Resident | Arm::Polled);
    for r in &selected {
        for (g, w) in r.windows.iter().enumerate() {
            let b = at(link, r, g)?;
            cpu += usize::from(charged_cpu(arm, w, b) <= LANES * b.budget_ns);
        }
    }
    for f in [0, 500, 1000, 1500, 2000] {
        let budget_at_zero = link
            .rows
            .iter()
            .map(|b| b.allowance(f, 0).map(|v| v / b.count))
            .min()
            .flatten();
        let mut limit = budget_at_zero;
        let mut witness = None;
        let mut at_probe = [0; 3];
        for row in &selected {
            for (g, w) in row.windows.iter().enumerate() {
                let b = at(link, row, g)?;
                let left = b.allowance(f, 0).and_then(|v| v.checked_sub(w.paid_ns));
                if left < limit {
                    limit = left;
                    witness = Some(json!([row.source, g]));
                }
                for (k, cost) in [w.dispatch_ns, w.dispatch_ns + w.copy_ns, w.paid_ns]
                    .iter()
                    .enumerate()
                {
                    at_probe[k] +=
                        usize::from(b.allowance(f, 32000).is_some_and(|max| *cost <= max));
                }
            }
        }
        let pass = |step| {
            link.rows.iter().all(|b| b.allowance(f, step).is_some())
                && selected.iter().all(|r| {
                    r.windows.iter().enumerate().all(|(i, w)| {
                        at(link, r, i)
                            .is_ok_and(|b| b.allowance(f, step).is_some_and(|n| n >= w.paid_ns))
                    })
                })
        };
        let next = limit.map_or(0, |n| n + 1);
        require(
            !pass(next) && limit.is_none_or(pass),
            "paid boundary mismatch",
        )?;
        let counts = [0, 16000, 32000, 646641].map(pass);
        let finite_step_screen =
            [16000, 32000, 646641].map(|p| independent && f > 0 && cold && cpu == 36 && pass(p));
        prices.push(
            json!({"flight_ns":f,"max_step_ns":limit,"next_ns":next,"binding_source_window":witness,
            "all_time_fit":counts,"at_32us":at_probe,"finite_step_screen":finite_step_screen}),
        );
    }
    Ok(
        json!({"arm":arm,"gbps":link.gbps,"pending":link.pending,"cold_funded":cold,
        "independent":independent,"windows":36,"cpu_fits":cpu,
        "prices":prices}),
    )
}

pub(super) fn evaluate(rows: &[Row], space: &Funding) -> Result<(Value, Vec<Value>)> {
    let mut grid = vec![];
    for link in &space.links {
        let cold = funded(link, space)?;
        for arm in ARMS {
            grid.push(screen(link, arm, rows, cold)?);
        }
    }
    let windows = || rows.iter().flat_map(|s| &s.windows);
    let summary = json!({
        "samples":rows.len(),"windows":windows().count(),"rounds":windows().map(|w|w.rounds).sum::<u64>(),
        "jobs":windows().map(|w|w.jobs).sum::<u64>(),"modes":modes(rows,space)?,
        "first_order":["resident","polled"],"win_order":["dispatch","paid","process_cpu"],
        "fit_order":["dispatch","plus_copy","plus_registration"],"step_order_ns":[0,16000,32000,646641],
        "removal_order":["registration","packet_copy","dispatch"],
        "finite_step_order_ns":[16000,32000,646641]
    });
    Ok((summary, grid))
}

#[test]
fn continuously_polling_peers_consume_the_interarrival_gap() {
    let b = Budget {
        label: "Reply:2".into(),
        count: 1,
        turns: 14,
        budget_ns: 120832,
        tag_bytes: 640,
        tag_ns: 80,
        wire_and_caller_ns: 20640,
        local_ns: 19800,
        order_bps: 0,
    };
    let mut t = Totals {
        cpu_ns: 20000,
        caller_cpu_ns: 10408,
        ..Totals::default()
    };
    assert_eq!(charged_cpu(Arm::Polled, &t, &b), 4 * b.budget_ns);
    t.caller_cpu_ns += 1;
    assert!(charged_cpu(Arm::Polled, &t, &b) > 4 * b.budget_ns);
    assert_eq!(charged_cpu(Arm::Resident, &t, &b), 39800);
}
