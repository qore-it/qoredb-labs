//! Compare fresh reconstruction with a catalog-bound target recheck.
use super::*;
use geometry::Geometry;
use qoredb_goals::canonical::sha256_hex;
use std::io::Read;
use verify::Target;

pub(super) mod cells;
mod check;
mod commitment;
mod exercise;
pub(crate) mod flow;
mod geometry;
mod native;
mod pricing;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "control",
    "trial",
    "base",
    "base-bin",
    "work",
    "tier-input",
];

struct Trial<'a> {
    arm: Arm<'a>,
    generation: String,
    geometry: Geometry,
    baseline: &'a Value,
}

fn remaining(run: &Run<'_>) -> Result<Duration> {
    let left = run.deadline.saturating_duration_since(Instant::now());
    ensure(!left.is_zero(), "renewal deadline")?;
    Ok(left.min(Duration::from_secs(120)))
}

fn load(path: &Path) -> Result<(Value, String)> {
    let path = path.join("report.json");
    let meta = path.symlink_metadata()?;
    const CAP: u64 = 32 * 1024 * 1024;
    ensure(
        meta.is_file() && (1..=CAP).contains(&meta.len()),
        "invalid renewal input",
    )?;
    let mut raw = Vec::new();
    fs::File::open(path)?.take(CAP + 1).read_to_end(&mut raw)?;
    ensure(raw.len() as u64 == meta.len(), "renewal input changed")?;
    Ok((serde_json::from_slice(&raw)?, sha256_hex(&raw)))
}

fn verify_input(
    subject: &Subject,
    bin: &Binary,
    base: &Path,
    deadline: Instant,
) -> Result<(Value, String)> {
    let proof = replay::check(subject, bin, base, deadline)?;
    let (data, digest) = load(base)?;
    ensure(
        proof["report_sha256"] == digest,
        "baseline changed after verification",
    )?;
    Ok((data, digest))
}

fn arm<'a>(run: &'a Run<'a>, groups: usize, baseline: &'a Value) -> Result<Trial<'a>> {
    let root = run.work.join(format!("groups-{groups}"));
    let plan = oracle::build(
        &run.subject.inventory,
        &run.subject.individual,
        &run.subject.counts,
        groups,
    )?;
    let arm = Arm {
        run,
        groups,
        plan,
        db: root.join("catalog"),
        tier: root.join("media"),
        root,
        layout: baseline["build"]["build"]["layout"].clone(),
        map_bytes: 0,
    };
    let geometry = Geometry::new(&arm)?;
    Ok(Trial {
        arm,
        generation: String::new(),
        geometry,
        baseline,
    })
}

fn rows(arms: &[Value]) -> Value {
    let series:Vec<_>=arms.iter().map(|a|{
        let p=&a["pricing"];
        let v=&a["probe"];
        let d=&v["open_directory"];
        json!({"groups":a["groups"],"full_map_bytes":a["full_map_bytes"],"map_bytes":v["map_bytes"],
            "open_route_bytes":d["route_bytes"],"root_bytes":d["root_bytes"],
            "point_route_bytes":v["probe"]["point_directory"]["bytes"],
            "point_p95_us":v["probe"]["point_p95_us"],"normal_shared_bps":p["normal_shared_bps"],
            "restart_shared_bps":p["verified_restart_shared_bps"],"from_zero_bps":p["full_restart_shared_bps"],
            "ordinary_bps":p["plans"]["ordinary_targeted"]["shared_bps"],
            "ordinary_link_bps":p["plans"]["ordinary_targeted"]["link_bps"],
            "ordinary_fits_at_equal_cost":p["plans"]["ordinary_targeted"]["fits_at_equal_cost"],
            "full_map_restart_bps":p["evidence"]["recorded"]["interrupted_shared_bps"],
            "concurrent_enrollment_bps":p["retained"]["concurrent_shared_bps"],
            "fits_with_headroom":p["fits_with_headroom"],"fits_at_150_percent":p["fits_at_150_percent"]})
    }).collect();
    json!({"arms":series,"ordered":62,"mixed_pairs":3,"qualification":"none","planning_only":true})
}

fn exercise(
    run: &Run<'_>,
    base: &Path,
    prior: &Value,
    control: &Binary,
    arms: &mut Vec<Value>,
) -> Result<Value> {
    for n in 4..=6 {
        let mut trial = arm(run, n, &prior["runs"][n - 4])?;
        let item = trial.measure(base, control)?;
        trial.check(&item)?;
        arms.push(item);
    }
    control.verify()?;
    run.bin.verify()?;
    run.subject.check()?;
    Ok(rows(arms))
}

fn inspect(run: &Run<'_>, prior: &Value, control: &Binary, source_hash: &str) -> Result<Value> {
    let (report, digest) = load(&run.work)?;
    let matches = |v: &Value, b: &Binary| {
        let expected = b.artifact();
        v["sha256"] == expected.sha256 && v["bytes"] == expected.bytes
    };
    ensure(
        report["schema"] == "qoredb-goals/bench-renew/v1"
            && report["status"] == "passed"
            && report["qualification"] == "none"
            && report.get("failure") == Some(&Value::Null)
            && report["base_sha256"] == source_hash
            && report["trial_sha256"] == run.subject.digest
            && report["manifest_sha256"] == run.subject.inventory.manifest_sha256
            && report["store_id"] == json!(run.subject.id)
            && matches(&report["binary"], run.bin)
            && matches(&report["control"], control),
        "wrong renewal result, source or binary",
    )?;
    let arms = report["arms"]
        .as_array()
        .filter(|a| a.len() == 3)
        .ok_or_else(|| invalid("missing renewal arms"))?;
    for (n, item) in (4..=6).zip(arms) {
        let mut trial = arm(run, n, &prior["runs"][n - 4])?;
        ensure(
            trial.arm.root.symlink_metadata()?.is_dir(),
            "invalid renewal root",
        )?;
        trial.arm.map_bytes = number(&item["probe"], "map_bytes")?;
        trial.generation = item["enroll"]["enrollment"]["generation"]
            .as_str()
            .ok_or_else(|| invalid("missing enrollment generation"))?
            .into();
        trial.check(item)?;
    }
    ensure(
        report["comparison"] == rows(arms),
        "renewal comparison does not replay",
    )?;
    control.verify()?;
    run.bin.verify()?;
    run.subject.check()?;
    Ok(
        json!({"schema":"qoredb-goals/verify-renew/v1","verified":true,"report_sha256":digest,
        "comparison":report["comparison"],"qualification":"none"}),
    )
}

pub(crate) fn run(cli: &Cli) -> Result<ExitCode> {
    if let Some(s) = cli.flags.get("scenario")
        && !matches!(s.as_str(), "recovery" | "priority")
    {
        return Err(invalid("cell scenario must be recovery or priority"));
    }
    let deadline = Instant::now() + bench_server::RUN_DEADLINE;
    let subject = Subject::load(cli)?;
    let engine = required(cli, "bin")?;
    let bin = Binary::trust(engine)?;
    let control = Binary::trust(required(cli, "control")?)?;
    let old = Binary::trust(cli.flags.get("base-bin").map_or(engine, String::as_str))?;
    let base = Path::new(required(cli, "base")?).canonicalize()?;
    let (baseline, digest) = verify_input(&subject, &old, &base, deadline)?;
    let replay = cli.command.starts_with("verify-");
    let previous = if !cli.command.ends_with("-renew") {
        let previous = Path::new(required(cli, "renew")?);
        ensure(
            previous.symlink_metadata()?.is_dir(),
            "expected a renewal directory",
        )?;
        let previous = previous.canonicalize()?;
        let used = Binary::trust(cli.flags.get("renew-bin").map_or(engine, String::as_str))?;
        let verify = Run {
            subject: &subject,
            bin: &used,
            deadline,
            reverse: baseline["order"] == "reverse",
            work: previous.clone(),
        };
        let checked = inspect(&verify, &baseline, &control, &digest)?;
        let (data, hash) = load(&previous)?;
        ensure(
            checked["report_sha256"] == hash,
            "renewal report changed after replay",
        )?;
        Some((previous, hash, data["arms"][0].clone()))
    } else {
        None
    };
    let comparison = if cli.command.ends_with("-containers") {
        let (_, hash, prior) = previous
            .as_ref()
            .ok_or_else(|| invalid("missing renewal"))?;
        let input = Path::new(required(cli, "cells")?);
        ensure(
            input.symlink_metadata()?.is_dir(),
            "expected a device trial",
        )?;
        let input = input.canonicalize()?;
        let used = Binary::trust(cli.flags.get("cells-bin").map_or(engine, String::as_str))?;
        let verify = Run {
            subject: &subject,
            bin: &used,
            deadline,
            reverse: baseline["order"] == "reverse",
            work: input.clone(),
        };
        let mut t = arm(&verify, 4, &baseline["runs"][0])?;
        let receipt = cells::inspect(&mut t, &control, hash, prior, false)?;
        used.verify()?;
        Some((input, receipt))
    } else {
        None
    };
    let path = Path::new(required(cli, "work")?);
    let work = if replay {
        ensure(
            path.symlink_metadata()?.is_dir(),
            "expected an existing renewal directory",
        )?;
        path.canonicalize()?
    } else {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .canonicalize()?;
        ensure(
            !parent.starts_with(&base)
                && previous.as_ref().is_none_or(|v| !parent.starts_with(&v.0))
                && comparison
                    .as_ref()
                    .is_none_or(|v| !parent.starts_with(&v.0))
                && !parent.starts_with(&subject.tier)
                && !parent.starts_with(&subject.trial),
            "renewal work overlaps a source",
        )?;
        bench_server::fresh_work(path)?
    };
    let run = Run {
        subject: &subject,
        bin: &bin,
        deadline,
        reverse: baseline["order"] == "reverse",
        work,
    };
    if let Some((_, hash, earlier)) = previous {
        let trial = arm(&run, 4, &baseline["runs"][0])?;
        if let Some((_, control_receipt)) = comparison {
            return cells::containers::run(cli, trial, &base, &control, &control_receipt, &earlier);
        }
        if cli.command.ends_with("-cells") {
            return cells::run(cli, trial, &base, &control, &hash, &earlier);
        }
        return flow::run(cli, trial, &base, &control, &hash, &earlier);
    }
    if replay {
        let verified = inspect(&run, &baseline, &control, &digest)?;
        if cli.json {
            print_json(&verified)?;
        } else {
            println!(
                "Verified 3 bounded bindings and 62 target continuations · {}",
                verified["report_sha256"]
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut arms = Vec::new();
    let result = exercise(&run, &base, &baseline, &control, &mut arms);
    let report = json!({"schema":"qoredb-goals/bench-renew/v1","status":if result.is_ok(){"passed"}else{"failed"},
        "qualification":"none","binary":bin.artifact(),"control":control.artifact(),
        "base_sha256":digest,"trial_sha256":subject.digest,"manifest_sha256":subject.inventory.manifest_sha256,
        "store_id":subject.id,"arms":arms,"comparison":result.as_ref().ok(),
        "failure":result.as_ref().err().map(ToString::to_string)});
    fs::write(
        run.work.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if cli.json {
        print_json(&report)?;
    } else if let Ok(v) = &result {
        for row in v["arms"].as_array().expect("arms") {
            println!(
                "{} groups · {} map B · {} B additional cold routes · {} B/s verified restart (planning only)",
                row["groups"], row["map_bytes"], row["open_route_bytes"], row["restart_shared_bps"]
            );
        }
    } else if let Err(err) = &result {
        eprintln!("renewal failed: {err}");
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
