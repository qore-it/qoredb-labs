//! Compare physical cold layouts without calling the engine from the verifier.
mod answers;
mod faults;
mod input;
mod losses;
mod oracle;
mod pricing;
mod renew;
mod replay;
mod seal;
mod verify;

use super::{Cli, print_json, required};
use crate::bench_server::{
    self,
    frame_inventory::Inventory,
    matched::{Result, ensure},
    process::Binary,
};
use crate::check_store::process;
use input::Subject;
use qoredb_goals::GoalError;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::{Duration, Instant},
};

fn invalid(why: &str) -> GoalError {
    GoalError::Invalid(why.into())
}
fn number(item: &Value, key: &str) -> Result<u64> {
    item[key]
        .as_u64()
        .ok_or_else(|| invalid(&format!("expected unsigned {key}")))
}

struct Run<'a> {
    subject: &'a Subject,
    bin: &'a Binary,
    deadline: Instant,
    reverse: bool,
    work: PathBuf,
}

struct Arm<'a> {
    run: &'a Run<'a>,
    groups: usize,
    plan: oracle::Plan,
    root: PathBuf,
    db: PathBuf,
    tier: PathBuf,
    layout: Value,
    map_bytes: u64,
}

impl Arm<'_> {
    fn exec(&self, db: &Path, op: &str, args: &[String], refusal: Option<&str>) -> Result<Value> {
        self.exec_on(db, &self.tier, op, args, refusal)
    }

    fn exec_on(
        &self,
        db: &Path,
        media: &Path,
        op: &str,
        args: &[String],
        refusal: Option<&str>,
    ) -> Result<Value> {
        let mut argv = vec![
            op.to_string(),
            db.display().to_string(),
            media.display().to_string(),
            self.groups.to_string(),
        ];
        argv.extend_from_slice(args);
        let timeout = self
            .run
            .deadline
            .saturating_duration_since(Instant::now())
            .min(Duration::from_secs(120));
        ensure(!timeout.is_zero(), "domain benchmark deadline")?;
        let raw = process::run(
            self.run.bin.path(),
            &argv,
            timeout,
            i32::from(refusal.is_some()),
        )?;
        if let Some(reason) = refusal {
            ensure(
                raw.stdout.is_empty() && raw.stderr.contains(reason),
                "wrong refusal or leaked output",
            )?;
            return Ok(Value::Null);
        }
        let v: Value = serde_json::from_str(&raw.stdout)?;
        Self::envelope(&v, op)?;
        Ok(v)
    }

    fn envelope(v: &Value, op: &str) -> Result<()> {
        ensure(
            v["schema"] == "qoredb/domain-experiment/v1"
                && v["command"] == op
                && number(v, "peak_kib")? > 0
                && number(v, "elapsed_us")? > 0,
            "invalid domain experiment envelope",
        )?;
        number(v, "cpu_ticks")?;
        Ok(())
    }

    fn call(&self, op: &str, args: &[usize], missing: u8) -> Result<Value> {
        let args: Vec<_> = args.iter().map(usize::to_string).collect();
        let v = self.exec(&self.db, op, &args, None)?;
        self.bound(&v, missing)?;
        Ok(v)
    }

    fn bound(&self, v: &Value, missing: u8) -> Result<()> {
        let expected = &self.run.subject.inventory;
        ensure(
            v["layout"] == self.layout
                && v["head"] == expected.transactions + 6
                && v["missing"] == missing
                && v["map_bytes"] == self.map_bytes
                && number(v, "open_us")? <= number(v, "elapsed_us")?,
            "cold binding, missing groups or catalog changed",
        )
    }

    fn complete(&self) -> Result<u64> {
        let marker = self.tier.join("domain.json");
        ensure(
            marker.symlink_metadata()?.is_file()
                && marker.metadata()?.len() <= 2048
                && serde_json::from_slice::<Value>(&fs::read(marker)?)? == self.layout,
            "media seal changed",
        )?;
        self.plan.verify(&self.tier)
    }

    fn probe(&self, missing: u8) -> Result<Value> {
        let v = self.call("probe", &[], missing)?;
        verify::cold(self, &v, missing)?;
        answers::verify(self.run.subject, &self.plan, &v["probe"], false)?;
        verify::slots(self, &v["probe"]["point_io"], missing)?;
        Ok(v)
    }
}

impl Run<'_> {
    fn measure(&self, groups: usize, plan: oracle::Plan) -> Result<Value> {
        let root = self.work.join(format!("groups-{groups}"));
        fs::create_dir(&root)?;
        let db = root.join("catalog");
        self.subject.copy(&db)?;
        let tier = root.join("media");
        let mut arm = Arm {
            run: self,
            root,
            db,
            tier,
            groups,
            plan,
            layout: Value::Null,
            map_bytes: 0,
        };
        let source = self.work.join("source").display().to_string();
        let build = arm.exec(&arm.db, "build", &[source], None)?;
        let b = &build["build"];
        arm.layout = b["layout"].clone();
        arm.map_bytes = number(b, "map_bytes")?;
        let allocated = arm.complete()?;
        verify::build(&arm, b)?;
        let healthy = arm.probe(0)?;
        let damage = faults::damage(&arm)?;
        let discarded = faults::restart(&arm)?;
        let outage = losses::exercise(&arm)?;
        let final_probe = arm.probe(0)?;
        arm.complete()?;
        let price = pricing::assess(
            &self.subject.report,
            &pricing::Input {
                groups,
                group_bytes: arm.plan.group_bytes,
                peak_bytes: arm
                    .plan
                    .links
                    .iter()
                    .flatten()
                    .copied()
                    .max()
                    .ok_or_else(|| invalid("no links"))?,
                point_bytes: arm.plan.point_bytes,
                point_reads: arm.plan.point_reads,
                cold_record_bytes: number(&arm.layout, "record_bytes")?,
                seal_bytes: number(b, "seal_bytes")?,
                cold_read_bytes: number(&healthy["cold"], "read_bytes")?,
                repair_record_bytes: outage.record_bytes,
                repair_us: outage.worst_us,
                restart_us: outage.worst_open_us.max(number(&healthy, "open_us")?),
                partial_repair_bytes: number(&discarded, "extra_bytes")?,
                allocated_bytes: allocated,
                map_bytes: arm.map_bytes,
            },
        )?;
        Ok(
            json!({"groups":groups,"build":build,"allocated_bytes":allocated,"healthy":healthy,
            "damaged":damage,"restart":discarded,"degraded":outage.degraded,"repairs":outage.ordered,
            "mixed":outage.mixed,"final":final_probe,"pricing":price}),
        )
    }

    fn compare(&self, runs: &mut Vec<Value>) -> Result<Value> {
        let make = |n| {
            oracle::build(
                &self.subject.inventory,
                &self.subject.individual,
                &self.subject.counts,
                n,
            )
        };
        let mut base = Some(make(4)?);
        self.subject
            .stage(&self.work, base.as_ref().expect("four-group control"))?;
        let order = if self.reverse { [6, 5, 4] } else { [4, 5, 6] };
        for groups in order {
            let plan = if groups == 4 {
                base.take().expect("one control")
            } else {
                make(groups)?
            };
            runs.push(self.measure(groups, plan)?);
        }
        self.subject.check()?;
        self.bin.verify()?;
        runs.sort_by_key(|r| r["groups"].as_u64());
        Ok(self.summary(runs))
    }

    fn summary(&self, runs: &[Value]) -> Value {
        let rows=runs.iter().map(|run|{
            let build=&run["build"]["build"];
            let layout=&build["layout"];
            let probe=&run["healthy"]["probe"];
            let price=&run["pricing"];
            json!({"groups":run["groups"],"files":layout["files"],"coded_bytes":layout["coded_bytes"],
                "allocated_bytes":run["allocated_bytes"],"group_bytes":layout["group_bytes"],
                "shard_reads":probe["point_io"]["reads"],"point_bytes":probe["point_io"]["read_bytes"],
                "point_p95_us":probe["point_p95_us"],"open_us":run["healthy"]["open_us"],
                "shared_bps":price["shared_bps"],"link_bps":price["link_bps"],
                "fits_with_headroom":price["fits_with_headroom"],"fits_quarter_link":price["fits_quarter_link"],
                "equal_price_control":price["control_fits_at_equal_cost"]})
        }).collect::<Vec<_>>();
        json!({"rows":rows,"paired_outages":31,"ordered_repairs":62,
            "degraded_points":31*self.subject.inventory.transactions,
            "qualification":"none","resource_rates":"planning_only"})
    }
}

pub(super) fn flags(command: &str) -> Option<&'static [&'static str]> {
    Some(match command {
        "bench-domains" => &["bin", "trial", "work", "tier-input", "order"],
        "verify-domains" => &["bin", "trial", "work", "tier-input"],
        "bench-renew" | "verify-renew" => renew::FLAGS,
        "bench-flow" | "verify-flow" => renew::flow::FLAGS,
        "bench-cells" | "verify-cells" => renew::cells::FLAGS,
        "bench-containers" | "verify-containers" => renew::cells::containers::FLAGS,
        _ => return None,
    })
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    if !matches!(cli.command.as_str(), "bench-domains" | "verify-domains") {
        return renew::run(cli);
    }
    let reverse = match cli.flags.get("order").map(String::as_str) {
        None | Some("forward") => false,
        Some("reverse") => true,
        _ => return Err(invalid("expected --order forward or reverse")),
    };
    let deadline = Instant::now() + bench_server::RUN_DEADLINE;
    let bin = Binary::trust(required(cli, "bin")?)?;
    let subject = Subject::load(cli)?;
    let path = Path::new(required(cli, "work")?);
    if cli.command == "verify-domains" {
        let view = replay::check(&subject, &bin, path, deadline)?;
        if cli.json {
            print_json(&view)?;
        } else {
            println!(
                "Verified 3 layouts, 31 paired outages and 62 ordered repairs · {}",
                view["report_sha256"]
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    ensure(
        !parent.starts_with(&subject.trial) && !parent.starts_with(&subject.tier),
        "benchmark work must be separate from the original inputs",
    )?;
    let run = Run {
        bin: &bin,
        subject: &subject,
        deadline,
        reverse,
        work: bench_server::fresh_work(path)?,
    };
    let mut runs = Vec::new();
    let result = run.compare(&mut runs);
    let status = if result.is_ok() { "passed" } else { "failed" };
    let report = json!({"schema":"qoredb-goals/bench-domains/v1","status":status,"qualification":"none",
        "binary":bin.artifact(),"trial_sha256":subject.digest,"catalog_sha256":subject.catalog_hash,
        "manifest_sha256":subject.inventory.manifest_sha256,"request_sha256":subject.report["fingerprint"],
        "store_id":subject.id,"budget":subject.report["budget"],"order":if reverse{"reverse"}else{"forward"},
        "ranges":subject.inventory.ranges,"logical_bytes":subject.report["comparison"]["logical_bytes"],
        "runs":runs,"comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    fs::write(
        run.work.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if cli.json {
        print_json(&report)?;
    } else if let Ok(value) = &result {
        for row in value["rows"].as_array().expect("comparison rows") {
            println!(
                "{} groups: {} B coded, {} shard reads, {} B/s shared, {} B/s direct (planning only)",
                row["groups"],
                row["coded_bytes"],
                row["shard_reads"],
                row["shared_bps"],
                row["link_bps"]
            );
        }
    } else if let Err(error) = &result {
        eprintln!("domain comparison: {error}");
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
