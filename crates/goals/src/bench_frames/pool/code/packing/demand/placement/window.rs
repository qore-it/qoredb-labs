//! Change only the slot policy. Backlog is a controlled intervention, not operator waiting.
use super::*;
use schedule::Schedule;
mod drive;
pub(in crate::bench_frames::pool::code::packing) mod extents;
mod schedule;
pub(in crate::bench_frames::pool::code::packing) mod scrub;

pub(in crate::bench_frames::pool::code::packing) const FLAGS: &[&str] = &[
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
    "backlog",
    "protection-ms",
];
const POLICIES: [&str; 3] = ["balanced", "online", "window"];

#[derive(Serialize)]
struct Observation {
    #[serde(skip_serializing_if = "Option::is_none")]
    extent: Option<extents::Shape>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    separate_scrubs: Vec<Value>,
    schedule: Schedule,
    growth: drive::Growth,
    inventory: Inventory,
    passes: Vec<measure::Pass>,
    repairs: Vec<measure::Loss>,
    prices: Vec<Value>,
    metadata: Value,
    assessment: Value,
    row: Value,
}

struct Experiment<'a> {
    study: Study<'a>,
    backlog: usize,
    protection_ms: usize,
    order: [&'static str; 3],
    scrub: Option<scrub::Config>,
    extent: Option<extents::Options>,
}

impl Experiment<'_> {
    fn trial(
        &self,
        id: StoreId,
        package: &Value,
        reference: &Arm,
        work: &oracle::Evidence,
        mode: &'static str,
        width: Option<usize>,
    ) -> Result<Observation> {
        let study = &self.study;
        let case = study.case;
        let control = &reference.inventory;
        let schedule = Schedule::new(mode, id, control, self.backlog)?;
        let name = if width.is_some() { "grouped" } else { mode };
        let extent = width
            .map(|n| extents::Shape::new(control, &schedule, n))
            .transpose()?;
        let catalog = case.restore(name, package)?;
        let pool = fresh_work(&study.root.join(name))?;
        for slot in 0..8 {
            fs::create_dir(pool.join(format!("slot-{slot}")))?;
        }
        let growth = drive::run(study, id, &schedule, &pool, &catalog, extent.as_ref())?;
        let head = case.plan.total_commits();
        let inventory = if let Some(e) = &extent {
            let inv = inventory::inspect_extents(
                &pool,
                id,
                head,
                mode,
                &schedule.widths,
                &e.counts,
                &inventory::extents::originals(control),
            )?;
            let actual = case.cli(
                "status",
                &[
                    &catalog,
                    Path::new("--extent-layout"),
                    Path::new("--tier-code"),
                    &pool,
                ],
            )?;
            ensure(
                actual == e.layout(id, head, schedule.lengths.len(), &schedule),
                "offline extent census mismatch",
            )?;
            inv
        } else {
            inventory::inspect_window(&pool, id, head, mode, &schedule.widths)?
        };
        ensure(
            inventory.manifest_sha256 == control.manifest_sha256
                && inventory.frames == control.frames
                && inventory.objects == control.objects
                && inventory.sizes == control.sizes
                && inventory.object_bytes == control.object_bytes,
            "placement changed the reference range bytes",
        )?;
        let status = || {
            case.cli(
                "status",
                &[
                    &catalog,
                    Path::new("--code-layout"),
                    Path::new("--tier-code"),
                    &pool,
                ],
            )
        };
        let expected = schedule.layout(schedule.lengths.len(), head);
        ensure(status()? == expected, "offline slot census changed")?;
        let items = model::objects(&inventory)?;
        let t = Trial {
            case,
            id,
            catalog: &catalog,
            pool: &pool,
            inv: &inventory,
            items: &items,
        };
        let mut separate_scrubs = Vec::new();
        let (passes, repairs) =
            measure::with_control(&t, study.history, study.page, Some(true), |g, w| {
                if self.scrub.is_some() {
                    separate_scrubs.push(scrub::control(&t, study.page, g, w)?);
                }
                Ok(())
            })?;
        measure::check_flows(&repairs, &schedule.loads.links)?;
        let reference_bytes = if extent.is_some() { 76 } else { 0 };
        ensure(
            status()? == expected
                && passes[0].read_bytes * 4 == work.held_out_tier_bytes
                && passes[0].proof_touch_bytes * 4
                    == work.held_out_proof_bytes + 4 * reference_bytes * inventory.transactions,
            "replacement changed placement or point work",
        )?;
        let logical = study.sizes.logical();
        let marker = schedule.marker + if extent.is_some() { 64 } else { 0 };
        let visits = inventory.transactions * marker;
        let walk = marker * inventory::extents::boundaries(&inventory, study.page)?.len() as u64;
        let publications = extent
            .as_ref()
            .map_or(inventory.ranges, |e| e.counts.len() as u64);
        let growth_markers = 3 * (inventory.ranges + publications) * marker;
        let rebind = schedule::Rebind::price(&schedule, marker, reference_bytes);
        ensure(
            rebind.starts
                == if self.backlog == 1 {
                    0
                } else {
                    2 * growth.epochs.len() as u64 - 1
                },
            "restart schedule changed",
        )?;
        let cross_cut = u64::from(schedule.widths.iter().copied().max().unwrap_or(1) - 1)
            * (oracle::PROOF + reference_bytes);
        let route_pages = (268 + marker) * growth.replay.len() as u64;
        let audit_extra = growth.replay_bytes + route_pages + cross_cut;
        let metadata = json!({"retained_bytes":marker,"per_walk_bytes":walk,"point_bytes":visits,
            "growth_marker_bytes":growth_markers,"rebind":rebind,
            "preview_bytes":schedule.preview_bytes,"audit_replay_bytes":audit_extra,
            "independent_record_bytes":growth.replay_bytes,"independent_route_bytes":route_pages,
            "partial_cut_reserve":cross_cut,"unshared_preview_control_bytes":schedule.repeated_preview_bytes,
            "relocation_bytes":0,"modeled":true});
        let volume = measure::Volume {
            logical,
            weighted: Some((
                passes[0].read_bytes + passes[0].proof_touch_bytes + visits,
                logical,
            )),
            marker_walk: walk,
            marker_updates: growth_markers + rebind.bytes() + schedule.preview_bytes,
            audit_extra,
        };
        let (prices, assessment) = measure::assess(
            &t,
            charge(reference)?,
            &passes,
            &repairs,
            study.budget,
            volume,
        )?;
        let peak = peak(&schedule.loads);
        ensure(
            assessment["required_link_bps"] == study.budget.link_rate(peak, logical)?,
            "link projection differs from the observed repair peak",
        )?;
        let protection = *growth
            .protection_us
            .iter()
            .max()
            .expect("measured every interval");
        let fit = protection <= self.protection_ms as u64 * 1000;
        let row = json!({"policy":mode,"coded_bytes":4*share(&items),
            "peak_link_bytes":peak,"required_link_bps":assessment["required_link_bps"],
            "required_shared_bps":assessment["required_shared_bps"],"fits_model_only":assessment["fits_model_only"],
            "protection_within_screen":fit,"fits_both_and_delay":fit && assessment["fits_model_only"]==true,
            "max_protection_us":protection,"backlog_ranges":self.backlog,"max_local_bytes":growth.max_local_bytes,
            "max_visible":schedule.widths.iter().max().copied().unwrap_or(0),
            "preview_bytes":schedule.preview_bytes,"planning_us":growth.planning_us,
            "replay_us":growth.replay_us,"replay_bytes":growth.replay_bytes,
            "commit_p95_us":summarize("commit",&growth.commit_us).p95_us,
            "point_p95_us":summarize("point",&growth.point_us).p95_us,
            "overlap":growth.overlaps,"restart_us":growth.restart_us,"reload_us":growth.reload_us,"prepare_us":growth.prepare_us,
            "writer_us":growth.writer_us,"process_ticks":growth.process_ticks,
            "catalog_bytes":catalog.join("store.qdb").metadata()?.len()});
        Ok(Observation {
            extent,
            separate_scrubs,
            schedule,
            growth,
            inventory,
            passes,
            repairs,
            prices,
            metadata,
            assessment,
            row,
        })
    }

    fn exercise(
        &self,
        seed: &mut seed::Seed,
        controls: &mut Vec<Arm>,
        runs: &mut Vec<Observation>,
    ) -> Result<Value> {
        let s = &self.study;
        let (id, package) = seed.prepare(s.case, s.history)?;
        for mode in ["off", "independent", "planned"] {
            let arm = s.load(id, &package, mode, None)?;
            if mode != "planned" {
                let compact = controls.first().map_or(&arm.inventory, |a| &a.inventory);
                s.history.inspect(id, &arm, compact)?;
            }
            charge(&arm)?;
            controls.push(arm);
        }
        let reference = &controls[2];
        let work = oracle::verify(
            s.trace,
            id,
            s.history,
            reference,
            &controls[0].inventory,
            &controls[1].inventory,
        )?;
        let model = theory::compare(reference, s.sizes, s.budget)?;
        if let Some(options) = &self.extent {
            let mut widths = [None, Some(options.width)];
            if options.scrub.reverse {
                widths.reverse();
            }
            for width in widths {
                runs.push(self.trial(
                    id,
                    &package,
                    reference,
                    &work,
                    options.scrub.policy,
                    width,
                )?);
            }
            runs.sort_by_key(|r| r.extent.is_some());
            let comparison = extents::compare(options, s, id, &runs[0], &runs[1])?;
            return Ok(
                json!({"manifest_sha256":reference.inventory.manifest_sha256,"logical_bytes":s.sizes.logical(),
                "model":model,"packing":work,"policies":[&runs[0].row,&runs[1].row],"extents":comparison}),
            );
        }
        if let Some(config) = &self.scrub {
            runs.push(self.trial(id, &package, reference, &work, config.policy, None)?);
            let comparison = scrub::compare(config, s, id, &runs[0])?;
            return Ok(
                json!({"manifest_sha256":reference.inventory.manifest_sha256,"logical_bytes":s.sizes.logical(),
                "model":model,"packing":work,"policies":[&runs[0].row],"scrub":comparison}),
            );
        }
        for policy in self.order {
            runs.push(self.trial(id, &package, reference, &work, policy, None)?);
        }
        runs.sort_by_key(|r| POLICIES.iter().position(|&p| p == r.schedule.mode));
        let online = &runs[1].schedule;
        let window = &runs[2].schedule;
        let greedy = online.plan.as_ref().expect("online plan");
        ensure(
            model["sixteen_way_model_only"]["peak_bytes"] == greedy.peak
                && model["sixteen_way_model_only"]["loads"] == json!(greedy.loads)
                && (self.backlog != 1
                    || (online.plan == window.plan
                        && runs[1].inventory.code_slots == runs[2].inventory.code_slots)),
            "one-decision control or width-one equivalence failed",
        )?;
        let logical = s.sizes.logical();
        let mut sweep = Vec::new();
        for limit in 1..=inventory::window::LIMIT_RANGES {
            let widths = schedule::widths(window.lengths.len(), self.backlog, limit);
            let plan = inventory::window::replay("window", &window.lengths, &widths)?;
            sweep.push(json!({"width":limit,"peak_bytes":plan.peak,"link_bps":s.budget.link_rate(plan.peak,logical)?}));
        }
        let mut epochs = Vec::new();
        let n = window.lengths.len();
        for backlog in 1..=n.min(32) {
            let widths = schedule::widths(n, backlog, inventory::window::LIMIT_RANGES);
            let plan = inventory::window::replay("window", &window.lengths, &widths)?;
            let local = window
                .lengths
                .chunks(backlog)
                .map(|group| group.iter().sum::<u64>())
                .max();
            epochs.push(
                json!({"backlog":backlog,"local_bytes":local,"peak_bytes":plan.peak,
                "link_bps":s.budget.link_rate(plan.peak,logical)?}),
            );
        }
        Ok(
            json!({"manifest_sha256":reference.inventory.manifest_sha256,"logical_bytes":logical,
            "model":model,"width_sweep_model_only":sweep,"backlog_sweep_model_only":epochs,"packing":work,
            "policies":runs.iter().map(|r|&r.row).collect::<Vec<_>>() }),
        )
    }
}

pub(in crate::bench_frames::pool::code::packing) fn run(cli: &Cli) -> Result<ExitCode> {
    let (sizes, profile, sizes_sha256) = Sizes::load(cli)?;
    let trace = sizes.trace(profile == "revisions")?;
    let budget = limits::Budget::load(cli.flags.get("budget"))?;
    let mut seed = seed::Seed::load(cli)?;
    let extent = if cli.command == "bench-extent" {
        Some(extents::Options::parse(cli, &budget, trace.rounds.len())?)
    } else {
        None
    };
    let page = number(
        cli,
        "ranges",
        extent.as_ref().map_or(32, |e| e.width.max(32)),
    )?;
    let backlog = number(cli, "backlog", trace.rounds.len())?;
    let protection_ms = number(cli, "protection-ms", 5000)?;
    if let Some(e) = &extent {
        ensure(
            page >= e.width.min(backlog),
            "--ranges must cover a complete coded extent",
        )?;
    }
    ensure((1..=256).contains(&page), "--ranges must be 1..=256")?;
    ensure(
        (1..=trace.rounds.len()).contains(&backlog),
        "--backlog must be 1..=rounds",
    )?;
    ensure(
        (1..=900000).contains(&protection_ms),
        "--protection-ms must be 1..=900000",
    )?;
    let mut order = POLICIES;
    match cli.flags.get("order").map(String::as_str) {
        None | Some("forward") => {}
        Some("reverse") => order.reverse(),
        _ => {
            return Err(GoalError::Invalid(
                "--order must be forward or reverse".into(),
            ));
        }
    }
    let scrub = if cli.command == "bench-scrub" {
        Some(scrub::Config::load(cli, &budget, trace.rounds.len())?)
    } else {
        None
    };
    let (case, root) = setup(cli, &trace)?;
    let history = sizes.history(&trace, case.plan)?;
    let study = Study {
        case: &case,
        root: &root,
        trace: &trace,
        sizes: &sizes,
        history: &history,
        budget: &budget,
        page,
    };
    let mut controls = Vec::new();
    let mut runs = Vec::new();
    let experiment = Experiment {
        study,
        backlog,
        protection_ms,
        order,
        scrub,
        extent,
    };
    let result = experiment.exercise(&mut seed, &mut controls, &mut runs);
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let mut report = json!({"schema":"qoredb-goals/bench-window/v1","qualification":"none","status":status,
        "audit_strategy":"paged_prefix_replay",
        "binary":case.bin.artifact(),"profile":profile,"sizes":sizes,"sizes_sha256":sizes_sha256,"seed":seed,
        "fingerprint":qoredb_goals::canonical::digest_of(&history.writes)?,"partition":case.policy,
        "ranges":page,"tier_work":root,"budget":budget,"order":order,"backlog":backlog,
        "protection_ms":protection_ms,"staged":backlog>1,"controls":controls,"runs":runs,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    if let Some(options) = &experiment.extent {
        report["schema"] = json!("qoredb-goals/bench-extent/v1");
        report["extent"] = json!(options);
        report["order"] = json!(if options.scrub.reverse {
            "reverse"
        } else {
            "forward"
        });
    }
    if let Some(config) = &experiment.scrub {
        report["schema"] = json!("qoredb-goals/bench-scrub/v1");
        report["scrub"] = json!(config);
        report["order"] = json!(if config.reverse { "reverse" } else { "forward" });
    }
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        for run in &runs {
            let r = &run.row;
            println!(
                "{} · peak {} B/s · shared {} B/s · protection ≤ {} µs · fits screens {}",
                run.schedule.mode,
                r["required_link_bps"],
                r["required_shared_bps"],
                r["max_protection_us"],
                r["fits_both_and_delay"]
            );
        }
        if let Ok(row) = &result
            && experiment.scrub.is_some()
        {
            scrub::print(&row["scrub"]);
        }
        if let Ok(row) = &result
            && experiment.extent.is_some()
        {
            extents::print(&row["extents"]);
        }
        if let Err(e) = &result {
            eprintln!("{} comparison failed: {e}", cli.command);
        }
        println!("{status} · generated history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
