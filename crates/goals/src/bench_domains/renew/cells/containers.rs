//! Same device count, authenticated offsets and byte budget for both layout controls.
use super::*;
mod billing;
mod exercise;
mod replay;
mod reserve;
mod scale;
mod service;
mod shape;

pub(crate) const FLAGS: &[&str] = &[
    "bin",
    "cells",
    "cells-bin",
    "control",
    "base",
    "base-bin",
    "renew",
    "renew-bin",
    "trial",
    "tier-input",
    "work",
];

const MODES: [(usize, bool); 5] = [(1, false), (4, false), (4, true), (8, false), (8, true)];
const SCHEMA: &str = "qoredb-goals/bench-containers/v1";

struct Packed<'a> {
    study: Study<'a>,
    shape: shape::Shape,
    contiguous: bool,
}

impl<'a> Packed<'a> {
    fn new(trial: &'a Trial<'a>, lanes: usize, contiguous: bool) -> Result<Self> {
        let a = &trial.arm;
        let shape = shape::derive(a, &trial.generation, lanes, contiguous)?;
        let media = a.root.join(format!("packed-{lanes}-{}", mode(contiguous)));
        let mut seal = b"QPC1".to_vec();
        seal.extend([lanes as u8, u8::from(contiguous)]);
        let digest = super::super::super::oracle::digest_bytes;
        seal.extend(digest(&trial.generation)?);
        seal.extend(digest(&shape.root)?);
        let marker = a.tier.join("domain.json");
        ensure(
            marker.symlink_metadata()?.is_file() && marker.metadata()?.len() <= 2048,
            "invalid packed source seal",
        )?;
        seal.extend(fs::read(marker)?);
        let mut expected = Vec::new();
        let mut selected = Vec::new();
        let base = number(
            &billing::cold(a, &shape, lanes, contiguous, None, None)?,
            "read_bytes",
        )?;
        for target in 0..4 {
            for held in 0..4 {
                if target == held {
                    continue;
                }
                let mut groups = BTreeMap::new();
                for mask in oracle::masks(lanes) {
                    let mut v =
                        billing::expected(a, &shape, lanes, contiguous, target, held, mask)?;
                    let cold = billing::cold(
                        a,
                        &shape,
                        lanes,
                        contiguous,
                        Some(held),
                        Some((target, mask)),
                    )?;
                    v["partial_open_bytes"] = json!(
                        number(&cold, "read_bytes")?
                            .checked_sub(base)
                            .ok_or_else(|| invalid("packed cold reads below control"))?
                    );
                    v["mask"] = json!(mask);
                    let rank = (peak(&v)?, number(&v, "written_bytes")?, mask);
                    let current = groups.entry(mask.count_ones()).or_insert(rank);
                    *current = (*current).max(rank);
                    expected.push(v);
                }
                for (_, _, mask) in groups.into_values() {
                    selected.push(Loss { target, held, mask });
                }
            }
        }
        if a.run.reverse {
            selected.reverse();
        }
        let study = Study {
            trial,
            lanes,
            media,
            files: shape.files.clone(),
            seal,
            expected,
            selected,
        };
        Ok(Self {
            study,
            shape,
            contiguous,
        })
    }
    fn mode(&self) -> &'static str {
        mode(self.contiguous)
    }
    fn token(&self) -> String {
        format!("{}:{}", self.study.trial.generation, self.shape.root)
    }
    fn stamp(&self, issue: &Value) -> Result<()> {
        let extents = self.study.trial.geometry.ends.len();
        ensure(
            issue["token"] == self.token()
                && issue["enrollment"]["packed"]
                    == json!({
                        "root":self.shape.root,"containers":self.shape.packs.len(),"row_bytes":self.shape.row_bytes,
                        "header_bytes":100,"key_bytes":8*(1+extents)
                    }),
            "container address book differs from the authenticated history",
        )
    }
    fn price(&self, prior: &Value, allocation: u64) -> Result<Value> {
        let s = &self.study;
        let reads = number(
            &billing::fanout(&s.trial.arm, &self.shape, s.lanes, self.contiguous, None)?,
            "reads",
        )?;
        price::packed(
            prior,
            &s.expected,
            s.lanes,
            allocation,
            self.shape.files.len() as u64,
            s.seal.len() as u64,
            reads,
        )
    }
}

fn mode(contiguous: bool) -> &'static str {
    if contiguous { "range" } else { "stripe" }
}

fn compare(arms: &[Value], previous: &Value) -> Result<Value> {
    ensure(arms.len() == MODES.len(), "missing matched containers")?;
    let mut rows = Vec::new();
    for (v, (n, contiguous)) in arms.iter().zip(MODES) {
        let baseline = previous["comparison"]["arms"]
            .as_array()
            .and_then(|a| a.iter().find(|r| r["lanes"] == n))
            .ok_or_else(|| invalid("missing unpacked comparison"))?;
        let p = &v["pricing"];
        let usage = &p["container"];
        let probe = &v["probe"]["probe"];
        let damage = &v["damage"];
        rows.push(json!({"lanes":n,"mode":mode(contiguous),"containers":v["containers"],
            "original_files":baseline["files"],"files":v["build"]["build"]["files"],
            "original_allocated_bytes":baseline["allocated_bytes"],"allocated_bytes":v["allocated_bytes"],
            "original_reads":baseline["point_reads"],"reads":probe["point_cells"]["reads"],
            "bytes":probe["point_cells"]["read_bytes"],"p95_us":probe["point_p95_us"],
            "point_address_bytes":usage["point_address_bytes"],"point_read_calls_per_s":usage["point_read_calls_per_s"],
            "single_peak_bytes":p["single"]["peak_bytes"],"single_with_split_bps":usage["single"]["with_split_bps"],
            "single_fits":usage["single"]["fits_split"],"pair_fits":usage["pair"]["fits_split"],
            "site_fits":usage["group"]["fits_split"],"cases":v["incidents"].as_array().map(Vec::len),
            "damage_bytes":damage["whole"]["sweep"]["work"]["written_bytes"],
            "patch_bytes":damage["patch"]["sweep"]["work"]["written_bytes"]}));
    }
    for i in [1, 3] {
        let (s, c) = (&arms[i], &arms[i + 1]);
        ensure(
            s["build"]["build"]["slot_bytes"] == c["build"]["build"]["slot_bytes"]
                && s["probe"]["probe"]["point_io"] == c["probe"]["probe"]["point_io"]
                && s["probe"]["probe"]["point_addresses"] == c["probe"]["probe"]["point_addresses"]
                && ["single", "pair", "group"].iter().all(|k| {
                    let (a, b) = (&s["pricing"][*k], &c["pricing"][*k]);
                    ["lost_bytes", "peak_bytes", "donor_bytes", "shared_bps"]
                        .iter()
                        .all(|f| a[*f] == b[*f])
                }),
            "placement or source charges diverged between equally packed arms",
        )?;
    }
    Ok(json!({"arms":rows,"planning_only":true,"qualification":"none","independence_proven":false}))
}

fn check(
    trial: &mut Trial<'_>,
    control: &Binary,
    previous: &Value,
    prior: &Value,
) -> Result<Value> {
    let run = trial.arm.run;
    let (report, digest) = load(&run.work)?;
    let matches = |key: &str, b: &Binary| {
        let artifact = b.artifact();
        report[key]["bytes"] == artifact.bytes && report[key]["sha256"] == artifact.sha256
    };
    ensure(
        report["schema"] == SCHEMA
            && report["status"] == "passed"
            && report.get("failure") == Some(&Value::Null)
            && report["qualification"] == "none"
            && report["revoked"] == true
            && report["trial_sha256"] == run.subject.digest
            && report["cells_sha256"] == previous["report_sha256"]
            && report["store_id"] == json!(run.subject.id)
            && report["manifest_sha256"] == run.subject.inventory.manifest_sha256
            && matches("binary", run.bin)
            && matches("control", control)
            && trial.arm.root.symlink_metadata()?.is_dir(),
        "wrong container study or binary",
    )?;
    let issue = &report["enroll"];
    trial.generation = issue["enrollment"]["generation"]
        .as_str()
        .ok_or_else(|| invalid("missing packed enrollment"))?
        .into();
    trial.check_issue(issue, "pack-enroll")?;
    trial.arm.complete()?;
    let arms = report["arms"]
        .as_array()
        .filter(|a| a.len() == MODES.len())
        .ok_or_else(|| invalid("missing container arm"))?;
    let mut pages = Vec::new();
    let mut bounds = Vec::new();
    let mut scales = Vec::new();
    for (v, (width, contiguous)) in arms.iter().zip(MODES) {
        let item = Packed::new(trial, width, contiguous)?;
        item.stamp(issue)?;
        item.verify(v, prior)?;
        let cold = billing::pressure(&trial.arm, &item.shape, width, contiguous, v, prior)?;
        bounds.push(service::assess(v, prior, &cold)?);
        scales.push(scale::assess(v, prior)?);
        pages.push(cold);
    }
    let allocated = |key| -> Result<i64> {
        let bytes = number(issue, key)?;
        ensure(bytes.is_multiple_of(512), "unaligned catalog allocation")?;
        i64::try_from(bytes).map_err(|_| invalid("oversized catalog allocation"))
    };
    let delta = allocated("final_allocated_bytes")? - allocated("initial_allocated_bytes")?;
    let reserve = reserve::assess(
        &trial.arm,
        &arms[2]["pricing"],
        prior,
        &scales[2],
        &pages[2],
    )?;
    ensure(
        report["comparison"] == compare(arms, previous)?,
        "container summary differs from replay",
    )?;
    Ok(
        json!({"schema":"qoredb-goals/verify-containers/v1","verified":true,"report_sha256":digest,
        "comparison":report["comparison"],"catalog_allocation_delta":delta,
        "page_sensitivity":pages,"service_bounds":bounds,"scale_sensitivity":scales,"reserve":reserve,
        "qualification":"none"}),
    )
}

pub(in crate::bench_domains::renew) fn run(
    cli: &Cli,
    mut trial: Trial<'_>,
    base: &Path,
    control: &Binary,
    previous: &Value,
    prior: &Value,
) -> Result<ExitCode> {
    let run = trial.arm.run;
    if cli.command == "verify-containers" {
        let proof = check(&mut trial, control, previous, prior)?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        if cli.json {
            print_json(&proof)?;
        } else {
            println!("Verified five packed arms · {}", proof["report_sha256"]);
        }
        return Ok(ExitCode::SUCCESS);
    }
    let mut arms = Vec::new();
    let mut issued = Value::Null;
    let result = (|| -> Result<Value> {
        issued = trial.issue(base, "pack-enroll")?;
        let db = &trial.arm.db;
        ensure(
            trial.authority(db, "pack-generation", None, false)?
                == json!({"command":"pack-generation","token":issued["token"]}),
            "wrong recovered container token",
        )?;
        let mut order = MODES;
        if run.reverse {
            order.reverse();
        }
        for (n, contiguous) in order {
            let study = Packed::new(&trial, n, contiguous)?;
            study.stamp(&issued)?;
            let arm = study.measure(prior)?;
            study.verify(&arm, prior)?;
            arms.push(arm);
        }
        if run.reverse {
            arms.reverse();
        }
        trial.retire(db)?;
        ensure(
            trial.authority(db, "pack-generation", None, false)?
                == json!({"command":"pack-generation","token":null}),
            "container table survived revocation",
        )?;
        let stale = issued["token"].as_str().expect("checked token").to_owned();
        trial.arm.exec_on(
            db,
            &trial.arm.root.join("packed-4-range"),
            "pack-probe",
            &[stale, "4".into(), "range".into()],
            Some("missing domain index"),
        )?;
        trial.arm.complete()?;
        control.verify()?;
        run.bin.verify()?;
        run.subject.check()?;
        compare(&arms, previous)
    })();
    let report = json!({"schema":SCHEMA,"status":if result.is_ok(){"passed"}else{"failed"},"qualification":"none",
        "revoked":result.is_ok(),"binary":run.bin.artifact(),"control":control.artifact(),
        "trial_sha256":run.subject.digest,"cells_sha256":previous["report_sha256"],
        "manifest_sha256":run.subject.inventory.manifest_sha256,"store_id":run.subject.id,"enroll":issued,
        "arms":arms,"comparison":result.as_ref().ok(),"failure":result.as_ref().err().map(ToString::to_string)});
    fs::write(
        run.work.join("report.json"),
        serde_json::to_vec_pretty(&report)?,
    )?;
    if cli.json {
        print_json(&report)?;
    } else if let Ok(comparison) = &result {
        for row in comparison["arms"].as_array().expect("arms") {
            println!(
                "{} lanes {} · {} files · {} point reads · {} B per single-device peak",
                row["lanes"], row["mode"], row["files"], row["reads"], row["single_peak_bytes"]
            );
        }
    } else if let Err(error) = &result {
        eprintln!("container trial failed: {error}");
    }
    Ok(if result.is_ok() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}
