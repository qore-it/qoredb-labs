//! Verify a bounded device loss without changing the history or the site count.
use super::*;
use std::collections::{BTreeMap, BTreeSet};
use std::os::unix::fs::MetadataExt;

pub(crate) mod containers;
mod discovery;
mod exercise;
mod media;
mod oracle;
mod pressure;
mod price;
mod replay;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "renew-bin",
    "base-bin",
    "control",
    "trial",
    "base",
    "renew",
    "work",
    "tier-input",
    "scenario",
];

const WIDTHS: [usize; 3] = [1, 4, 8];
const IDLE: u64 = 8_000_000;
const BUSY: u64 = 2_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Loss {
    target: usize,
    held: usize,
    mask: u8,
}

struct Study<'a> {
    trial: &'a Trial<'a>,
    lanes: usize,
    media: PathBuf,
    files: BTreeMap<PathBuf, Vec<u8>>,
    seal: Vec<u8>,
    expected: Vec<Value>,
    selected: Vec<Loss>,
}

fn peak(v: &Value) -> Result<u64> {
    let matrix: [[u64; 8]; 8] = serde_json::from_value(v["links"].clone())?;
    Ok(matrix.into_iter().flatten().max().expect("matrix"))
}

fn schedule(a: &Arm<'_>, lanes: usize) -> Result<(Vec<Value>, Vec<Loss>)> {
    let mut cases = Vec::new();
    let mut selected = Vec::new();
    let base = number(&replay::cold_parts(a, lanes, None, None)?, "read_bytes")?;
    for target in 0..4 {
        for held in 0..4 {
            if target == held {
                continue;
            }
            let mut worst = BTreeMap::new();
            for mask in oracle::masks(lanes) {
                let mut bill = oracle::expected(a, lanes, target, held, mask, a.plan.counts.len())?;
                bill["mask"] = json!(mask);
                let opening =
                    replay::cold_parts(a, lanes, Some(held), Some(Loss { target, held, mask }))?;
                bill["partial_open_bytes"] = json!(
                    number(&opening, "read_bytes")?
                        .checked_sub(base)
                        .ok_or_else(|| invalid("missing boundary charges"))?
                );
                let rank = (peak(&bill)?, number(&bill, "written_bytes")?, mask);
                let entry = worst.entry(mask.count_ones()).or_insert(rank);
                *entry = (*entry).max(rank);
                cases.push(bill);
            }
            for (_, _, mask) in worst.into_values() {
                selected.push(Loss { target, held, mask });
            }
        }
    }
    if a.run.reverse {
        selected.reverse();
    }
    Ok((cases, selected))
}

fn summary(arms: &[Value]) -> Value {
    let comparison=arms.iter().map(|arm|{
        let p=&arm["pricing"];
        let probe=&arm["probe"]["probe"];
        json!({"lanes":arm["lanes"],"files":arm["build"]["build"]["files"],
            "allocated_bytes":arm["allocated_bytes"],"point_bytes":probe["point_cells"]["read_bytes"],
            "point_reads":probe["point_cells"]["reads"],"p95_us":probe["point_p95_us"],
            "physical_losses":arm["incidents"].as_array().map(Vec::len),
            "modeled_losses":arm["modeled_losses"],"single_peak_bytes":p["single"]["peak_bytes"],
            "single_shared_bps":p["single"]["shared_bps"],"single_slow_fits":p["single"]["fits_slow_150"],
            "pair_slow_fits":p["pair"]["fits_slow_150"],"group_slow_fits":p["group"]["fits_slow_150"]})
    }).collect::<Vec<_>>();
    json!({"arms":comparison,"qualification":"none","planning_only":true,"independence_proven":false})
}

pub(super) fn inspect(
    trial: &mut Trial<'_>,
    control: &Binary,
    hash: &str,
    prior: &Value,
    priority: bool,
) -> Result<Value> {
    let run = trial.arm.run;
    let (v, digest) = load(&run.work)?;
    let matches = |key: &str, b: &Binary| {
        let expected = b.artifact();
        v[key]["sha256"] == expected.sha256 && v[key]["bytes"] == expected.bytes
    };
    ensure(
        v["schema"] == schema(priority)
            && v["status"] == "passed"
            && v["qualification"] == "none"
            && v.get("failure") == Some(&Value::Null)
            && v["trial_sha256"] == run.subject.digest
            && v["renew_sha256"] == hash
            && v["store_id"] == json!(run.subject.id)
            && v["manifest_sha256"] == run.subject.inventory.manifest_sha256
            && matches("binary", run.bin)
            && matches("control", control)
            && v["revoked"] == true,
        "wrong device trial, history, control or executable",
    )?;
    ensure(
        trial.arm.root.symlink_metadata()?.is_dir(),
        "redirected device trial",
    )?;
    trial.generation = v["enroll"]["enrollment"]["generation"]
        .as_str()
        .ok_or_else(|| invalid("missing cell generation"))?
        .into();
    trial.check_enrollment(&v["enroll"])?;
    trial.arm.complete()?;
    let arms = v["arms"]
        .as_array()
        .filter(|a| a.len() == WIDTHS.len())
        .ok_or_else(|| invalid("incomplete device series"))?;
    trial.arm.map_bytes = number(&arms[0]["probe"], "map_bytes")?;
    ensure(
        (1..=16384).contains(&trial.arm.map_bytes),
        "unbounded cell routing map",
    )?;
    let mut budgets = Vec::new();
    for (width, item) in WIDTHS.into_iter().zip(arms) {
        let study = Study::new(trial, width)?;
        if priority {
            study.check_discovery(item, prior)?;
        } else {
            study.check(item, prior)?;
        }
        budgets.push(pressure::assess(item, prior)?);
    }
    ensure(
        v["comparison"] == summary(arms),
        "different device comparison",
    )?;
    Ok(
        json!({"schema":"qoredb-goals/verify-cells/v1","verified":true,"report_sha256":digest,
        "study":schema(priority),"pressure":budgets,"comparison":v["comparison"],"qualification":"none"}),
    )
}

fn schema(priority: bool) -> &'static str {
    if priority {
        "qoredb-goals/bench-cell-priority/v1"
    } else {
        "qoredb-goals/bench-cells/v1"
    }
}

pub(super) fn run(
    cli: &Cli,
    mut trial: Trial<'_>,
    base: &Path,
    control: &Binary,
    hash: &str,
    prior: &Value,
) -> Result<ExitCode> {
    let run = trial.arm.run;
    let priority = cli.flags.get("scenario").is_some_and(|s| s == "priority");
    if cli.command == "verify-cells" {
        let receipt = inspect(&mut trial, control, hash, prior, priority)?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        if cli.json {
            print_json(&receipt)?;
        } else {
            println!(
                "Verified three failure-unit layouts · {}",
                receipt["report_sha256"]
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut arms = Vec::new();
    let mut issued = Value::Null;
    let result = (|| -> Result<Value> {
        issued = trial.prepare(base)?;
        trial.admission()?;
        trial.arm.map_bytes = number(&trial.call("probe", &[])?, "map_bytes")?;
        let mut widths = WIDTHS;
        if run.reverse {
            widths.reverse();
        }
        for width in widths {
            let study = Study::new(&trial, width)?;
            let arm = if priority {
                let v = study.discover(prior)?;
                study.check_discovery(&v, prior)?;
                v
            } else {
                let v = study.measure(prior)?;
                study.check(&v, prior)?;
                v
            };
            pressure::assess(&arm, prior)?;
            arms.push(arm);
        }
        arms.sort_by_key(|arm| arm["lanes"].as_u64());
        trial.retire(&trial.arm.db)?;
        for width in WIDTHS {
            let media = trial.arm.root.join(format!("lanes-{width}"));
            trial.arm.exec_on(
                &trial.arm.db,
                &media,
                "cell-probe",
                &[trial.generation.clone(), width.to_string()],
                Some("missing domain index"),
            )?;
        }
        trial.arm.complete()?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        Ok(summary(&arms))
    })();
    let report = json!({"schema":schema(priority),"status":if result.is_ok(){"passed"}else{"failed"},
        "qualification":"none","binary":run.bin.artifact(),"control":control.artifact(),
        "trial_sha256":run.subject.digest,"manifest_sha256":run.subject.inventory.manifest_sha256,
        "store_id":run.subject.id,"renew_sha256":hash,"revoked":result.is_ok(),"enroll":issued,"arms":arms,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    fs::write(
        run.work.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if cli.json {
        print_json(&report)?;
    } else if let Ok(v) = &result {
        for item in v["arms"].as_array().expect("arms") {
            println!(
                "{} lanes · {} point reads · {} B on busiest link after one device loss (planning only)",
                item["lanes"], item["point_reads"], item["single_peak_bytes"]
            );
        }
    } else if let Err(error) = &result {
        eprintln!("cell trial failed: {error}");
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
