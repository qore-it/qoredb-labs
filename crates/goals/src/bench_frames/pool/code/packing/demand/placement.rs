//! Matched coded roles and shard payloads. Only slot membership changes.
use super::*;
use crate::bench_server::frame_inventory::placed::Loads;
use input::Sizes;
mod input;
mod seed;
mod theory;
pub(in super::super) mod window;

pub(in super::super) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "budget",
    "sizes",
    "seed-package",
    "profile",
    "payload-bytes",
    "small-bytes",
    "rounds",
    "ranges",
    "order",
];

const MODES: [&str; 3] = ["digest", "cycle", "balanced"];
const MARKER: u64 = 108;

pub(crate) fn domain_history(
    sizes: &Value,
    revisions: bool,
) -> Result<Vec<crate::bench_server::protocol::CommitRequest>> {
    let sizes: Sizes = serde_json::from_value(sizes.clone())?;
    sizes.validate()?;
    let trace = sizes.trace(revisions)?;
    Ok(sizes.history(&trace, super::workload(&trace)?)?.writes)
}

fn peak(loads: &Loads) -> u64 {
    loads.links.iter().flatten().copied().max().unwrap_or(0)
}

fn status(mode: &str, id: StoreId, through: u64, bytes: u64, loads: &Loads) -> Value {
    let installed = mode != "digest" && through > 0;
    let zero = Loads::default();
    let charged = if installed { loads } else { &zero };
    json!({"store_id":id,"head":through+WIDTH as u64,"external_through":through,
        "external_ranges":loads.ranges,"external_bytes":bytes,"enabled":true,"mode":mode,
        "durable":installed,"marker_bytes":if installed {MARKER}else{0},
        "odd_ranges":charged.odd,"bucket_bytes":charged.buckets,"slot_bytes":charged.slots,
        "peak_link_bytes":peak(charged)})
}

pub(in super::super) fn initial(reply: &Value, mode: &str, id: StoreId) -> Result<()> {
    ensure(
        *reply == status(mode, id, 0, 0, &Loads::default()),
        "placement was not empty at first bind",
    )
}

fn verify_layout(arm: &Arm, mode: &str, id: StoreId) -> Result<Loads> {
    let inv = &arm.inventory;
    let snapshots = &arm
        .demand
        .as_ref()
        .expect("placement load")
        .placement_prefixes;
    ensure(
        snapshots.len() == inv.objects.len() && inv.code_slots.len() == inv.objects.len(),
        "missing placement prefixes",
    )?;
    let mut loads = Loads::default();
    let mut bytes = 0u64;
    for (i, (name, end)) in inv.objects.iter().enumerate() {
        let n = inv.sizes[*end as usize - 1].1;
        bytes += n;
        let slots = loads.place(mode, name, n)?;
        ensure(
            slots == inv.code_slots[i] && snapshots[i] == status(mode, id, *end, bytes, &loads),
            "publication counters or assigned slots disagree with the range order",
        )?;
    }
    ensure(
        arm.code_layout.as_ref() == snapshots.last()
            && Some(loads.slots.iter().sum::<u64>()) == arm.placement["written_bytes"].as_u64(),
        "final placement does not match physical slot loads",
    )?;
    Ok(loads)
}

#[derive(Serialize)]
struct Run {
    policy: &'static str,
    measured: Arm,
    work: oracle::Evidence,
    loads: Loads,
    metadata: Value,
}

struct Study<'a> {
    case: &'a Case<Partition>,
    root: &'a Path,
    trace: &'a Trace,
    sizes: &'a Sizes,
    history: &'a History,
    budget: &'a limits::Budget,
    page: usize,
}

impl Study<'_> {
    fn load(
        &self,
        id: StoreId,
        package: &Value,
        mode: &'static str,
        policy: Option<&'static str>,
    ) -> Result<Arm> {
        let name = policy.unwrap_or(mode);
        let catalog = self.case.restore(name, package)?;
        let pool = fresh_work(&self.root.join(name))?;
        let stream = Stream {
            trace: self.trace,
            shared: Some(true),
            layout: policy,
        };
        place(
            self.case,
            self.history,
            id,
            &catalog,
            &pool,
            mode,
            Some(stream),
        )
    }

    fn verify(&self, run: &mut Run, id: StoreId) -> Result<()> {
        let arm = &mut run.measured;
        let input = charge(arm)?;
        let inv = &arm.inventory;
        let items = model::objects(inv)?;
        let t = Trial {
            case: self.case,
            id,
            catalog: &self.case.dir.join(run.policy),
            pool: &self.root.join(run.policy),
            inv,
            items: &items,
        };
        let status = || {
            self.case.cli(
                "status",
                &[
                    t.catalog,
                    Path::new("--code-layout"),
                    Path::new("--tier-code"),
                    t.pool,
                ],
            )
        };
        ensure(
            Some(status()?) == arm.code_layout,
            "offline placement differs at rebind",
        )?;
        (arm.passes, arm.repairs) = measure::exercise(&t, self.history, self.page, Some(true))?;
        measure::check_flows(&arm.repairs, &run.loads.links)?;
        ensure(
            Some(status()?) == arm.code_layout,
            "repair changed the placement marker",
        )?;
        let logical = self.sizes.logical();
        let marker = if run.policy == "digest" { 0 } else { MARKER };
        let walk = marker * inv.ranges.div_ceil(self.page as u64);
        let updates = marker * 6 * inv.ranges;
        let points = arm.demand.as_ref().expect("live").held_out.count;
        let visits = points * marker;
        run.metadata = json!({"retained_bytes":marker,"per_scan_bytes":walk,"per_repair_bytes":walk,
            "growth_bytes":updates,"point_bytes":visits,"modeled":true});
        let traffic = measure::Volume {
            logical,
            weighted: Some((
                run.work.held_out_tier_bytes + run.work.held_out_proof_bytes + visits,
                4 * logical,
            )),
            marker_walk: walk,
            marker_updates: updates,
            audit_extra: 0,
        };
        (arm.prices, arm.assessment) =
            measure::assess(&t, input, &arm.passes, &arm.repairs, self.budget, traffic)?;
        ensure(
            arm.assessment["required_link_bps"]
                == self.budget.link_rate(peak(&run.loads), logical)?,
            "measured replacement peak differs from the physical link table",
        )
    }

    fn exercise(
        &self,
        seed: &mut seed::Seed,
        order: [&'static str; 3],
        controls: &mut Vec<Arm>,
        runs: &mut Vec<Run>,
    ) -> Result<Value> {
        let (id, package) = seed.prepare(self.case, self.history)?;
        for mode in ["off", "independent"] {
            let arm = self.load(id, &package, mode, None)?;
            let compact = controls.first().map_or(&arm.inventory, |a| &a.inventory);
            self.history.inspect(id, &arm, compact)?;
            charge(&arm)?;
            controls.push(arm);
        }
        for policy in order {
            let measured = self.load(id, &package, "planned", Some(policy))?;
            let work = oracle::verify(
                self.trace,
                id,
                self.history,
                &measured,
                &controls[0].inventory,
                &controls[1].inventory,
            )?;
            let loads = verify_layout(&measured, policy, id)?;
            runs.push(Run {
                policy,
                measured,
                work,
                loads,
                metadata: Value::Null,
            });
        }
        let reference = &runs[0];
        for run in &runs[1..] {
            let (a, b) = (&reference.measured, &run.measured);
            ensure(
                a.seal.same_layout(&b.seal)
                    && a.packing == b.packing
                    && a.compaction == b.compaction
                    && a.inventory.objects == b.inventory.objects
                    && a.inventory.sizes == b.inventory.sizes
                    && a.inventory.frames == b.inventory.frames
                    && a.inventory.manifest_sha256 == b.inventory.manifest_sha256
                    && reference.work.decisions == run.work.decisions
                    && reference.work.held_out_tier_bytes == run.work.held_out_tier_bytes
                    && reference.work.held_out_proof_bytes == run.work.held_out_proof_bytes,
                "slot placement changed the history, representation or read lengths",
            )?;
        }
        for run in runs.iter_mut() {
            self.verify(run, id)?;
        }
        runs.sort_by_key(|r| MODES.iter().position(|&m| m == r.policy));
        let theory = theory::compare(&runs[0].measured, self.sizes, self.budget)?;
        let overlap = runs.iter().all(|r| {
            r.measured
                .demand
                .as_ref()
                .is_some_and(|d| d.overlapping_held_out > 0 && d.overlapping_tail > 0)
        });
        let rows=runs.iter().map(|r|{
            let a=&r.measured;
            let v=&a.assessment;
            let d=a.demand.as_ref().expect("live");
            json!({"policy":r.policy,"coded_bytes":a.placement["written_bytes"],
                "peak_link_bytes":peak(&r.loads),"required_link_bps":v["required_link_bps"],
                "required_shared_bps":v["required_shared_bps"],"fits_model_only":v["fits_model_only"],
                "max_slot_bytes":r.loads.slots.iter().max(),"commit_p95_us":a.commit.p95_us,
                "held_out_p95_us":d.held_out.p95_us,"cpu_ticks":d.cpu_ticks,"drain_us":d.drain_us})
        }).collect::<Vec<_>>();
        Ok(
            json!({"all_arms_observed_overlap":overlap,"logical_bytes":self.sizes.logical(),
            "manifest_sha256":runs[0].measured.inventory.manifest_sha256,"policies":rows,"model":theory}),
        )
    }
}

pub(in super::super) fn run(cli: &Cli) -> Result<ExitCode> {
    let (sizes, profile, sizes_sha256) = Sizes::load(cli)?;
    let trace = sizes.trace(profile == "revisions")?;
    let budget = limits::Budget::load(cli.flags.get("budget"))?;
    let mut seed = seed::Seed::load(cli)?;
    let page = number(cli, "ranges", 32)?;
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
    let history = sizes.history(&trace, case.plan)?;
    let mut controls = Vec::new();
    let mut runs = Vec::new();
    let study = Study {
        case: &case,
        trace: &trace,
        root: &root,
        sizes: &sizes,
        history: &history,
        budget: &budget,
        page,
    };
    let result = study.exercise(&mut seed, order, &mut controls, &mut runs);
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-placement/v1","qualification":"none","status":status,
        "binary":case.bin.artifact(),"profile":profile,"sizes":sizes,"sizes_sha256":sizes_sha256,"seed":seed,
        "fingerprint":qoredb_goals::canonical::digest_of(&history.writes)?,"partition":case.policy,
        "ranges":page,"tier_work":root,"budget":budget,"order":order,"controls":controls,
        "runs":runs,"comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for r in &runs {
            let a = &r.measured;
            println!(
                "{} · {} coded B · peak link {} B/s · shared {} B/s · model fit {} · commit p95 {} µs",
                r.policy,
                a.placement["written_bytes"],
                a.assessment["required_link_bps"],
                a.assessment["required_shared_bps"],
                a.assessment["fits_model_only"],
                a.commit.p95_us
            );
        }
        if let Err(e) = &result {
            eprintln!("placement comparison failed: {e}");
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
    fn digest_is_unmarked_and_bucket_loads_use_padded_lengths() {
        let id = StoreId([23; 16]);
        let mut loads = Loads::default();
        initial(&status("cycle", id, 0, 0, &loads), "cycle", id).unwrap();
        loads.place("cycle", "34fe", 103).unwrap();
        let row = status("cycle", id, 6, 103, &loads);
        assert_eq!(row["slot_bytes"], json!([52, 0, 52, 0, 52, 0, 52, 0]));
        assert_eq!(row["marker_bytes"], 108);
        assert_eq!(row["odd_ranges"], 1);
        assert_eq!(row["peak_link_bytes"], 52);
        let original = status("digest", id, 6, 103, &loads);
        assert_eq!(original["durable"], false);
        assert_eq!(original["peak_link_bytes"], 0);
        assert!(initial(&original, "digest", id).is_err());
    }
}
