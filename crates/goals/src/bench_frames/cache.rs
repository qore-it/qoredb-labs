//! Pay for the first verified read and compare repeated lookups under churn.
mod model;
use super::*;
use crate::bench_server::protocol::MAX_TIER_CACHE_BYTES;
use crate::check_store::tier_cache::Status as CacheStatus;
use model::Trace;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "work",
    "tier-work",
    "operations",
    "payload-bytes",
    "partition-rows",
    "repetitions",
    "tier-cache-bytes",
];
const MODES: [&str; 3] = ["whole", "auto", "frame"];

#[derive(Serialize)]
struct Observation {
    trace: &'static str,
    #[serde(flatten)]
    sample: Sample,
    cache: CacheStatus,
    first_pass_bytes: u64,
}

impl Study<'_> {
    fn cache_run(
        &self,
        repeat: usize,
        mode: &'static str,
        inv: &Inventory,
        trace: &Trace,
        budget: usize,
    ) -> Result<Observation> {
        let durable = mode == "frame";
        let automatic = mode == "auto";
        let pass = Pass {
            name: format!("{}-{repeat}-{mode}", trace.name),
            repetition: repeat,
            mode,
            compare_budget: Some(budget),
            points: trace
                .positions
                .iter()
                .zip(&trace.hit)
                .map(|(&pos, &hit)| (pos, durable || (automatic && hit)))
                .collect(),
            expected_bytes: match mode {
                "auto" => trace.auto.read_bytes,
                "frame" => trace.frame_bytes,
                _ => trace.whole_bytes,
            },
        };
        let (sample, cache) = self.point_pass(inv, pass)?;
        let cache = cache.expect("cache comparison requested");
        if automatic {
            trace.auto.check(&cache)?;
        }
        Ok(Observation {
            trace: trace.name,
            first_pass_bytes: sample.read_bytes + if durable { inv.object_bytes } else { 0 },
            sample,
            cache,
        })
    }
}

fn compare(cli: &Cli, requested: Option<usize>) -> Result<ExitCode> {
    let (case, objects, repetitions) = configure(cli)?;
    let mut samples = Vec::new();
    let mut setup = None;
    let mut profiles = Vec::new();
    let mut effective = None;
    let result = (|| -> Result<()> {
        let (id, _) = case.seed()?;
        let study = Study {
            case: &case,
            id,
            objects: objects.clone(),
        };
        let inv = &setup.insert(study.setup()?).inventory;
        let (budget, traces) = model::traces(inv, requested);
        effective = Some(budget);
        profiles = traces;
        for i in 1..=repetitions {
            for (j, trace) in profiles.iter().enumerate() {
                let mut order = MODES;
                order.rotate_left((i + j - 1) % MODES.len());
                for mode in order {
                    samples.push(study.cache_run(i, mode, inv, trace, budget)?);
                }
            }
        }
        ensure(
            inventory::inspect(&objects, id, case.plan.operations)? == *inv,
            "range files changed during cache comparison",
        )
    })();
    case.bin.verify()?;
    let status = if result.is_ok() { "passed" } else { "failed" };
    let aggregates = result.is_ok().then(|| {
        let mut grouped = json!({});
        for profile in &profiles {
            let subset: Vec<_> = samples
                .iter()
                .filter(|s| s.trace == profile.name)
                .map(|s| &s.sample)
                .collect();
            for mode in MODES {
                grouped[profile.name][mode] = summarize_mode(&subset, mode);
            }
        }
        grouped
    });
    let report = json!({"schema":"qoredb-goals/bench-cache/v1","status":status,"qualification":"none",
        "binary":case.bin.artifact(),"workload":case.plan.row(),"partition":case.policy,"objects":objects,
        "budget_bytes":effective,"repetitions":repetitions,"setup":setup,"profiles":profiles,"samples":samples,
        "medians":aggregates,"failure":result.as_ref().err().map(ToString::to_string)});
    let path = case.dir.join("report.json");
    fs::write(&path, serde_json::to_vec_pretty(&report)?)?;
    if cli.json {
        print_json(&report)?;
    } else {
        if let (Some(budget), Some(aggregates)) = (effective, aggregates) {
            println!("Auto cache · {budget} encoded bytes · {repetitions} runs per mode");
            for p in &profiles {
                let med = &aggregates[p.name];
                println!(
                    "{} · {} points · whole {} B / auto {} B / durable {} B ({} B including backfill) · {} hits · p95 {} / {} / {} us",
                    p.name,
                    p.positions.len(),
                    p.whole_bytes,
                    p.auto.read_bytes,
                    p.frame_bytes,
                    p.frame_with_backfill_bytes,
                    p.auto.hits,
                    med["whole"]["point_p95_us"],
                    med["auto"]["point_p95_us"],
                    med["frame"]["point_p95_us"]
                );
                println!(
                    "  modeled · LRU {} B / fixed protection {} B / unlimited {} B",
                    p.lru.read_bytes, p.segmented.read_bytes, p.unlimited_bytes
                );
            }
        }
        if let Err(e) = &result {
            eprintln!("benchmark failure: {e}");
        }
        println!("{status} · generated local history · {}", path.display());
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    let requested = if cli.flags.contains_key("tier-cache-bytes") {
        let n = number(cli, "tier-cache-bytes", 0)?;
        ensure(
            (1..=MAX_TIER_CACHE_BYTES).contains(&n),
            "--tier-cache-bytes must be 1..=16777216",
        )?;
        Some(n)
    } else {
        None
    };
    compare(cli, requested)
}
