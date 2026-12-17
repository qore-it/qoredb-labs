//! Matched ordinary, direct, byte relay and target digest continuations.
use super::*;
use std::collections::BTreeSet;

mod budget;
mod exercise;
mod relay;
mod replay;
mod transcript;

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
];

#[derive(Clone, Copy)]
struct Case {
    target: usize,
    held: usize,
    completed: usize,
    late: bool,
    mode: &'static str,
}

impl Case {
    fn mixed(self) -> bool {
        self.target == 3 && self.held == 0
    }
    fn action(self) -> &'static str {
        if self.mixed() {
            "mixed"
        } else if self.mode == "direct" {
            "resume"
        } else {
            "flow"
        }
    }
}

fn cases(units: usize, reverse: bool) -> Vec<Case> {
    let mut list = Vec::new();
    for late in [false, true] {
        if units == 1 && !late {
            continue;
        }
        for target in 0..4 {
            for held in 0..4 {
                if held == target {
                    continue;
                }
                let mut modes = ["direct", "raw", "digest"];
                modes.rotate_left((list.len() / 3 + usize::from(late)) % 3);
                for mode in modes {
                    list.push(Case {
                        target,
                        held,
                        mode,
                        late,
                        completed: if late { units } else { 1 },
                    });
                }
            }
        }
    }
    if reverse {
        list.reverse();
    }
    list
}

fn bind_identity(report: &Value, trial: &Trial<'_>, control: &Binary, prior: &str) -> Result<()> {
    let r = trial.arm.run;
    let matches = |v: &Value, b: &Binary| {
        let expected = b.artifact();
        v["sha256"] == expected.sha256 && v["bytes"] == expected.bytes
    };
    ensure(
        report["schema"] == "qoredb-goals/bench-flow/v1"
            && report["status"] == "passed"
            && report["qualification"] == "none"
            && report.get("failure") == Some(&Value::Null)
            && report["renew_sha256"] == prior
            && report["trial_sha256"] == r.subject.digest
            && report["manifest_sha256"] == r.subject.inventory.manifest_sha256
            && report["store_id"] == json!(r.subject.id)
            && matches(&report["binary"], r.bin)
            && matches(&report["control"], control),
        "wrong flow outcome, binary or source",
    )
}

pub(super) fn run(
    cli: &Cli,
    mut trial: Trial<'_>,
    base: &Path,
    control: &Binary,
    prior: &str,
    earlier: &Value,
) -> Result<ExitCode> {
    let run = trial.arm.run;
    let schedule = cases(trial.geometry.ends.len(), run.reverse);
    if cli.command == "verify-flow" {
        let (report, digest) = load(&run.work)?;
        bind_identity(&report, &trial, control, prior)?;
        let sample = &report["sample"];
        ensure(
            trial.arm.root.symlink_metadata()?.is_dir(),
            "redirected flow arm",
        )?;
        trial.generation = sample["enroll"]["enrollment"]["generation"]
            .as_str()
            .ok_or_else(|| invalid("missing flow generation"))?
            .into();
        trial.arm.map_bytes = number(&sample["probe"], "map_bytes")?;
        let comparison = trial.verify_flow(sample, earlier, &schedule)?;
        ensure(
            report["comparison"] == comparison,
            "different flow comparison",
        )?;
        let bypass = relay::assess(&trial.arm, &comparison["terminal"], earlier)?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        if cli.json {
            print_json(
                &json!({"schema":"qoredb-goals/verify-flow/v1","verified":true,
                "report_sha256":digest,"comparison":comparison,"relay_screen":bypass,"qualification":"none"}),
            )?;
        } else {
            println!(
                "Verified {} 4/2 continuations · {digest} · one slow path with two alternatives: {} (planning only)",
                schedule.len(),
                bypass["digest"]["both_fit"]
            );
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut sample = Value::Null;
    let result = (|| -> Result<Value> {
        sample = trial.exercise_flow(base, control, &schedule)?;
        let comparison = trial.verify_flow(&sample, earlier, &schedule)?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        Ok(comparison)
    })();
    let report = json!({"schema":"qoredb-goals/bench-flow/v1","status":if result.is_ok(){"passed"}else{"failed"},
        "qualification":"none","binary":run.bin.artifact(),"control":control.artifact(),
        "trial_sha256":run.subject.digest,"manifest_sha256":run.subject.inventory.manifest_sha256,
        "store_id":run.subject.id,"renew_sha256":prior,"sample":sample,
        "comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    fs::write(
        run.work.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if cli.json {
        print_json(&report)?;
    } else {
        match &result {
            Ok(v) => {
                let late = &v["terminal"];
                println!(
                    "{} continuations · worst terminal wire {} → {} B · {} B/s shared if independent (planning only)",
                    schedule.len(),
                    late["raw_wire_bytes"],
                    late["digest_wire_bytes"],
                    late["digest_bps"]
                );
            }
            Err(err) => eprintln!("flow failed: {err}"),
        }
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
    fn matched_order_covers_all_losses_and_does_not_double_count_one_extent() {
        for units in [1, 2, 64, 255] {
            let forward = cases(units, false);
            let reverse = cases(units, true);
            let mut seen = BTreeSet::new();
            for (c, r) in forward.iter().zip(reverse.iter().rev()) {
                let key = |x: &Case| (x.target, x.held, x.completed, x.mode);
                assert_eq!(key(c), key(r));
                assert_ne!(c.target, c.held);
                assert_eq!(c.late, c.completed == units);
                assert!(seen.insert(key(c)));
            }
            assert_eq!(seen.len(), if units == 1 { 36 } else { 72 });
            assert_eq!(
                forward.iter().filter(|c| c.mixed()).count(),
                seen.len() / 12
            );
        }
    }
}
