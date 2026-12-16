//! Matched growth with demand before sealing and held-out reads after placement.
use super::*;
mod live;
mod oracle;
pub(super) mod placement;
pub(super) mod proofs;
mod trace;
pub(super) use live::{Observed, drive};
pub(super) use trace::Trace;

#[derive(Clone, Copy)]
pub(super) struct Stream<'a> {
    pub trace: &'a Trace,
    pub shared: Option<bool>,
    pub layout: Option<&'static str>,
}

const WIDTH: usize = 6;
const MODES: [&str; 5] = ["off", "independent", "temporal", "planned", "adaptive"];
pub(super) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "budget",
    "trace",
    "profile",
    "payload-bytes",
    "rounds",
    "ranges",
    "order",
];

fn workload(trace: &Trace) -> Result<Workload> {
    let groups = trace.rounds.len() + 1;
    let plan = Workload {
        seed: SEED,
        clients: if groups <= 64 { groups } else { WIDTH },
        operations: if groups <= 64 { WIDTH } else { groups },
        payload_bytes: trace.payload_bytes,
    };
    plan.validate()?;
    Ok(plan)
}

fn setup(cli: &Cli, trace: &Trace) -> Result<(Case<Partition>, PathBuf)> {
    let plan = workload(trace)?;
    let external = cli.flags.get("tier-work");
    if let Some(path) = external {
        TierPlan::validate(required(cli, "work")?, path)?;
    }
    let case = Case::new(
        cli,
        plan,
        Partition {
            rows: WIDTH,
            hot_rows: WIDTH as u64,
            interval_ms: 1,
        },
    )?;
    let path = external.map_or_else(|| case.dir.join("objects"), PathBuf::from);
    Ok((case, fresh_work(&path)?))
}

fn crossover(control: (u64, u64), adaptive: (u64, u64), payload: u64) -> Value {
    let (base, reads) = control;
    let (other, new) = adaptive;
    if base == other && reads == new {
        return json!({"preference":"equal"});
    }
    if other <= base && new <= reads {
        return json!({"preference":"adaptive"});
    }
    if base <= other && reads <= new {
        return json!({"preference":"control"});
    }
    let threshold = (u128::from(base.abs_diff(other)) * u128::from(payload))
        .div_ceil(reads.abs_diff(new).into());
    json!({"preference":"depends_on_point_rate","high_rate_favors":if new<reads{"adaptive"}else{"control"},
        "crossover_payload_bps":u64::try_from(threshold).ok(),"above_u64":threshold>u128::from(u64::MAX)})
}

fn compare(arms: &[Arm], evidence: &[oracle::Evidence], payload_bytes: usize) -> Result<Value> {
    let [control, independent, greedy, planned, adaptive] = arms else {
        return Err(GoalError::Invalid("incomplete demand comparison".into()));
    };
    for arm in &arms[1..] {
        ensure(
            charge(arm)? == charge(control)?
                && arm.seal.decoded_bytes == control.seal.decoded_bytes
                && arm.seal.stored_frame_bytes - arm.inventory.frame_bytes
                    == control.seal.stored_frame_bytes - control.inventory.frame_bytes,
            "input, logical charge or hot suffix changed between policies",
        )?;
    }
    let best = independent
        .inventory
        .frame_bytes
        .checked_sub(planned.inventory.frame_bytes)
        .ok_or_else(|| GoalError::Invalid("planned representation grew".into()))?;
    let actual = independent
        .inventory
        .frame_bytes
        .checked_sub(adaptive.inventory.frame_bytes)
        .ok_or_else(|| GoalError::Invalid("adaptive representation grew".into()))?;
    ensure(
        planned.inventory.frame_bytes <= greedy.inventory.frame_bytes
            && actual <= best
            && 8 * actual >= 7 * best,
        "verified physical lengths violate the planner bound",
    )?;
    let reads =
        |index: usize| evidence[index].held_out_tier_bytes + evidence[index].held_out_proof_bytes;
    let extra = |i: usize| {
        evidence[i].held_out_frames - arms[i].demand.as_ref().expect("live").held_out.count
    };
    let costs = |i: usize| {
        let a = &arms[i].assessment;
        (
            a["required_shared_bps"].as_u64().expect("measured cost")
                - a["point_bps"].as_u64().expect("point cost"),
            reads(i),
        )
    };
    let payload = payload_bytes as u64 * adaptive.demand.as_ref().expect("live").held_out.count;
    let overlap = arms.iter().all(|a| {
        a.demand
            .as_ref()
            .is_some_and(|d| d.overlapping_held_out > 0 && d.overlapping_tail > 0)
    });
    let contrast = |i: usize| {
        json!({"control":MODES[i],
        "shared_channel_only":crossover(costs(i),costs(4),payload),
        "adaptive_minus_control_stored_bytes":adaptive.inventory.frame_bytes as i64-arms[i].inventory.frame_bytes as i64,
        "adaptive_minus_control_point_bytes":reads(4) as i64-reads(i) as i64,
        "adaptive_minus_control_anchor_reads":extra(4) as i64-extra(i) as i64})
    };
    Ok(
        json!({"all_arms_observed_overlap":overlap,"independent_bytes":independent.inventory.frame_bytes,"maximum_saving":best,"adaptive_saving":actual,
        "minimum_guaranteed_saving":(7*best).div_ceil(8),"comparisons":(0..4).map(contrast).collect::<Vec<_>>() }),
    )
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    let (trace, profile, trace_sha256) = Trace::load(cli)?;
    let budget = limits::Budget::load(cli.flags.get("budget"))?;
    let page = number(cli, "ranges", 16)?;
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    let mut order = MODES;
    match cli.flags.get("order").map(String::as_str) {
        None | Some("forward") => {}
        Some("reverse") => order.reverse(),
        _ => {
            return Err(GoalError::Invalid(
                "--order must be forward or reverse".into(),
            ));
        }
    }
    let (case, root) = setup(cli, &trace)?;
    let history = trace.history(case.plan)?;
    let mut arms = Vec::new();
    let mut evidence = Vec::new();
    let result = (|| -> Result<Value> {
        let (id, package) = case.seed_by(|i| history.writes[i].clone())?;
        for mode in order {
            let catalog = case.restore(mode, &package)?;
            let pool = fresh_work(&root.join(mode))?;
            arms.push(place(
                &case,
                &history,
                id,
                &catalog,
                &pool,
                mode,
                Some(Stream {
                    trace: &trace,
                    shared: None,
                    layout: None,
                }),
            )?);
        }
        arms.sort_by_key(|a| MODES.iter().position(|m| *m == a.mode));
        for arm in &arms {
            evidence.push(oracle::verify(
                &trace,
                id,
                &history,
                arm,
                &arms[0].inventory,
                &arms[1].inventory,
            )?);
        }
        for (arm, checked) in arms.iter_mut().zip(&evidence) {
            let input = charge(arm)?;
            let items = model::objects(&arm.inventory)?;
            let trial = Trial {
                case: &case,
                id,
                catalog: &case.dir.join(arm.mode),
                pool: &root.join(arm.mode),
                inv: &arm.inventory,
                items: &items,
            };
            (arm.passes, arm.repairs) = measure::exercise(&trial, &history, page, None)?;
            let mix = (
                checked.held_out_tier_bytes + checked.held_out_proof_bytes,
                arm.demand.as_ref().expect("live").held_out.count * trace.payload_bytes as u64,
            );
            (arm.prices, arm.assessment) =
                measure::price(&trial, input, &arm.passes, &arm.repairs, &budget, Some(mix))?;
        }
        compare(&arms, &evidence, trace.payload_bytes)
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-demand/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"profile":profile,"order":order,"trace":trace,"trace_sha256":trace_sha256,
        "fingerprint":qoredb_goals::canonical::digest_of(&history.writes)?,"partition":case.policy,
        "ranges":page,"tier_work":root,"budget":budget,"arms":arms,"evidence":evidence,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for (arm, checked) in arms.iter().zip(&evidence) {
            let live = arm.demand.as_ref().expect("live");
            println!(
                "{} · {} coded B · {} held-out points, {} extra spans, {} B incl. proofs · p95 {} µs · commit p95 {} µs",
                arm.mode,
                arm.placement["written_bytes"],
                live.held_out.count,
                checked.held_out_frames - live.held_out.count,
                checked.held_out_tier_bytes + checked.held_out_proof_bytes,
                live.held_out.p95_us,
                arm.commit.p95_us
            );
        }
        if let Err(error) = &result {
            eprintln!("benchmark failure: {error}");
        }
        println!("{status} · local generated history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn charge_extra_storage_against_the_held_out_point_mix() {
        let split = crossover((10, 350), (15, 200), 1000);
        assert_eq!(split["crossover_payload_bps"], 34);
        assert_eq!(split["high_rate_favors"], "adaptive");
        assert_eq!(
            crossover((15, 200), (10, 350), 1000)["high_rate_favors"],
            "control"
        );
        assert_eq!(crossover((10, 300), (10, 300), 1000)["preference"], "equal");
        assert_eq!(
            crossover((20, 300), (21, 300), 1000)["preference"],
            "control"
        );
        assert_eq!(
            crossover((20, 300), (20, 290), 1000)["preference"],
            "adaptive"
        );
        let huge = crossover((0, 2), (u64::MAX, 1), 2000);
        assert!(huge["crossover_payload_bps"].is_null());
        assert_eq!(huge["above_u64"], true);
    }
}
