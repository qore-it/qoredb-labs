//! Reconcile retained schedules. No service, installation or database access.
use super::{load::Ack, metrics::Sample, reads::Read as Probe, *};
use qoredb_goals::canonical::is_sha256;
use serde::{Deserialize, de::DeserializeOwned};
use std::io::Read;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Calls {
    acks: Vec<Ack>,
    points: Vec<Probe>,
    searches: Vec<Probe>,
}

fn field<'a>(record: &'a Value, key: &str) -> Result<&'a str> {
    record[key]
        .as_str()
        .filter(|s| is_sha256(s) && !s.bytes().all(|b| b == b'0'))
        .ok_or_else(|| GoalError::Invalid(format!("missing {key} pin")))
}

pub(super) fn pinned<T: DeserializeOwned>(path: &Path, pin: &str, max: u64) -> Result<T> {
    crate::records::read_checked(path, max, "backfill", |file| {
        let mut bytes = vec![];
        file.take(max + 1).read_to_end(&mut bytes)?;
        ensure(
            bytes.len() as u64 <= max && sha256_hex(&bytes) == pin,
            "backfill digest differs",
        )?;
        Ok(serde_json::from_slice(&bytes)?)
    })
}

fn check_plan(value: &Value, paired: bool) -> Result<Plan> {
    let plan: Plan = serde_json::from_value(value["plan"].clone())?;
    let server = if paired {
        Some(field(value, "server_sha256")?)
    } else {
        None
    };
    let expected = plan.inventory(
        field(value, "binary_sha256")?,
        field(value, "runner_sha256")?,
        server,
    )?;
    ensure(
        expected == *value && paired == plan.paired(),
        "changed backfill plan",
    )?;
    Ok(plan)
}

const LAST_US: u64 = 1_860_000_000;

fn probes(calls: &Calls, plan: Plan, arm: Arm) -> Result<Value> {
    let head = SEED + plan.count();
    for (series, step) in [(&calls.points, 50_000), (&calls.searches, 250_000)] {
        let mut prev = 0;
        for (i, p) in series.iter().enumerate() {
            ensure(
                p.due == step / 2 + i as u64 * step
                    && p.issue >= p.due.max(prev)
                    && p.done >= p.issue
                    && p.done <= LAST_US,
                "late slots were shifted, skipped or overlapped",
            )?;
            prev = p.done;
            if plan.paired() && step != 50_000 {
                ensure(
                    p.coverage_before.is_some_and(|m| {
                        (PREFIX_INDEX..=head).contains(&m) && (p.path == "index" || m < p.cut)
                    }),
                    "bad pre-search coverage",
                )?;
            } else {
                ensure(
                    p.coverage_before.is_none(),
                    "unexpected coverage observation",
                )?;
            }
            if step == 50_000 {
                ensure(
                    p.path == "point" && (SEED..=head).contains(&p.cut),
                    "incorrect point trace",
                )?;
            } else if i.is_multiple_of(2) {
                ensure(
                    p.path == "index" && p.cut == PREFIX_INDEX,
                    "historical rank not indexed",
                )?;
            } else {
                ensure(
                    (SEED..=head).contains(&p.cut)
                        && (p.path == "index"
                            || (arm != Arm::Covered
                                && matches!(
                                    p.path.as_str(),
                                    "decoded_limit" | "examined_limit" | "scan"
                                ))),
                    "unexpected current rank outcome",
                )?;
            }
        }
    }
    reads::summary(plan, &calls.points, &calls.searches)
}

fn samples_valid(samples: &[Sample], plan: Plan, arm: Arm, id: StoreId) -> Result<()> {
    ensure(
        (3..=10_000).contains(&samples.len()),
        "invalid observation count",
    )?;
    let mut prev = (0, SEED, PREFIX_INDEX);
    let total = SEED + plan.count();
    for s in samples {
        ensure(
            s.t <= LAST_US
                && s.t >= prev.0
                && (prev.1..=total).contains(&s.head)
                && (prev.2..=s.head).contains(&s.through),
            "impossible sample timeline",
        )?;
        prev = (s.t, s.head, s.through);
        let due = plan.offered(s.t);
        let m = &s.raw;
        ensure(
            m["store_id"] == json!(id)
                && m["head"] == s.head
                && m["options"] == json!(arm.policy())
                && m["text"]["head"] == s.head
                && m["text"]["through"] == s.through
                && m["text_pending"] == (s.head != s.through)
                && m["text"]["complete"] == (s.head == s.through)
                && m["time"]["through"] == s.head
                && m["time"]["complete"] == true
                && m["time_pending"] == false
                && s.due == due
                && s.head <= SEED + due
                && s.in_flight == SEED + due - s.head
                && s.debt == s.head - s.through
                && s.combined == s.debt + s.in_flight
                && s.rss <= s.high_water
                && s.high_water <= 8 << 30
                && (arm != Arm::Covered || (s.debt == 0 && m["text_batches"] == 0)),
            "inconsistent observations",
        )?;
    }
    ensure(
        samples[0].head == SEED
            && (samples[0].debt == 0) == (arm == Arm::Covered)
            && prev.2 == total,
        "unmatched initial or final coverage",
    )
}

fn verify_arm(
    dir: &Path,
    arm: Arm,
    plan: Plan,
    v: &Value,
    id: StoreId,
    bin: &str,
) -> Result<Value> {
    let name = arm.name();
    let path = |key| dir.join(format!("{name}-{key}.json"));
    let data: Calls = pinned(&path("calls"), field(v, "calls_sha256")?, 16 << 20)?;
    let samples: Vec<Sample> = pinned(&path("samples"), field(v, "samples_sha256")?, 32 << 20)?;
    samples_valid(&samples, plan, arm, id)?;
    let read = probes(&data, plan, arm)?;
    ensure(read == v["reads"], "read availability or latency mismatch")?;
    let order = load::ordered(&data.acks, plan)?;
    let mut prev = [0; 8];
    for a in &data.acks {
        let lane = (a.slot % 8) as usize;
        ensure(
            a.done <= LAST_US && a.issue >= prev[lane],
            "overlapping writer or invalid ACK time",
        )?;
        prev[lane] = a.done;
    }
    let load = metrics::summarize_load(plan, arm, &data.acks, &samples)?;
    ensure(load == v["load"], "load verdict or latency mismatch")?;
    let head = SEED + plan.count();
    let audit = &v["audit"];
    let stats = &v["commit_stats"];
    ensure(
        v["arm"] == name
            && audit["schema"] == "qoredb/release-audit/v1"
            && audit["scope"] == "main"
            && audit["binary_sha256"] == bin
            && audit["store_id"] == json!(id)
            && audit["head"] == head
            && audit["logical_payload_bytes"] == head * 50_000
            && audit["events"] == 2 * head
            && stats["positions"] == plan.count()
            && stats["requests"] == plan.count() + 8
            && stats["group_size"] == 8
            && stats["replays"] == 8
            && stats["rejected"] == 0
            && stats["failed"] == 0
            && v["offline_prebuild_us"]
                .as_u64()
                .is_some_and(|t| (t > 0) == (arm == Arm::Covered))
            && audit["audit_pages"] == audit["feed_pages"]
            && audit["feed_pages"]
                .as_u64()
                .is_some_and(|n| n >= head.div_ceil(64)),
        "incorrect arm or audit identity",
    )?;
    let boundary = samples
        .iter()
        .find(|s| v["boundary_us"] == s.t)
        .ok_or_else(|| GoalError::Invalid("missing post-load sample".into()))?;
    let final_sample = samples.last().unwrap();
    ensure(
        boundary.t >= plan.horizon()
            && boundary.head == head
            && v["boundary_debt"] == boundary.debt
            && v["drain_us"]
                .as_u64()
                .is_some_and(|t| t.abs_diff(final_sample.t - boundary.t) <= 1_000_000),
        "invalid post-load observation or drain duration",
    )?;
    ensure(
        audit["feed_sha256"] == model::feed_digest(id, &order)?,
        "feed digest differs from the offer ledger",
    )?;

    // Separate the original sampled write test from service throughout the window.
    let h = plan.horizon();
    let after = samples
        .iter()
        .position(|s| s.t >= h)
        .ok_or_else(|| GoalError::Invalid("no end sample".into()))?;
    let interval = &samples[..=after];
    let end_gap = interval
        .windows(2)
        .filter(|pair| pair[1].t >= h - 1_000_000)
        .map(|pair| pair[1].t - pair[0].t)
        .max()
        .unwrap_or(h);
    let during = load["covered_suffix_start_us"].as_u64().is_some()
        && interval[after].debt == 0
        && end_gap <= 500_000;
    let all_reads = ["point", "historical", "current"]
        .iter()
        .all(|&k| read[k]["all_available_in_window"] == true);
    let mut result = json!({"arm":arm,"kept_up":load["kept_up"],"coverage_confirmed":during,
        "final_second_max_sample_gap_us":end_gap,"first_post_horizon_debt":interval[after].debt,
        "all_reads_available":all_reads,"joint_service":load["kept_up"]==true && during && all_reads,
        "outstanding":load["outstanding_at_horizon"],
        "current_refusals":read["current"]["refused"],"feed_sha256":audit["feed_sha256"]});
    if plan.paired() {
        handoff::pins(&data.acks, &data.searches, &samples)?;
        let cost = handoff::work(
            &path("work"),
            field(v, "work_sha256")?,
            arm,
            id,
            v,
            &samples,
        )?;
        ensure(v["handoff"] == cost, "handoff costs differ")?;
        handoff::classify(&mut result, &data.searches, &cost, &load, &read)?;
    } else {
        ensure(
            v.get("handoff").is_none() && v.get("work_sha256").is_none(),
            "unexpected handoff fields",
        )?;
    }
    Ok(result)
}

pub(crate) fn verify(cli: &Cli) -> Result<ExitCode> {
    let dir = Path::new(required(cli, "work")?);
    let pin = required(cli, "sha256")?;
    let root: Value = pinned(&dir.join("report.json"), pin, 1 << 20)?;
    let paired = cli.command == "verify-handoff";
    let raw: Value = pinned(&dir.join("plan.json"), field(&root, "plan_sha256")?, 65536)?;
    ensure(raw == root["plan"], "plan differs from report")?;
    let plan = check_plan(&raw, paired)?;
    ensure(
        root["schema"] == plan.schema()
            && root["qualification_evidence"] == false
            && root["synthetic"] == true
            && root["promotion"] == false
            && root["deployment_authorized"] == false
            && root["arms"]
                .as_array()
                .is_some_and(|arms| arms.len() == plan.arms.slice().len()),
        "incorrect comparison envelope",
    )?;
    field(&root, "snapshot_sha256")?;
    let id: StoreId = serde_json::from_value(root["arms"][0]["audit"]["store_id"].clone())?;
    let mut results = Vec::new();
    for (index, &arm) in plan.arms.slice().iter().enumerate() {
        results.push(verify_arm(
            dir,
            arm,
            plan,
            &root["arms"][index],
            id,
            field(&raw, "binary_sha256")?,
        )?);
    }
    let mut review = json!({"schema":"qoredb-goals/backfill-review/v1","report_sha256":pin,
        "rate":plan.rate,"offered_per_arm":plan.count(),"results":results,
        "synthetic":true,"qualification_evidence":false,"promotion":false,"deployment_authorized":false});
    if paired {
        review["schema"] = json!("qoredb-goals/handoff-review/v1");
        review["comparison"] = handoff::compare(&results, plan)?;
    }
    if cli.json {
        println!("{review}");
    } else {
        crate::print_json(&review)?;
    }
    Ok(ExitCode::SUCCESS)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(t: u64, head: u64, through: u64) -> Sample {
        let due = ((t + 1) * 600).div_ceil(1_000_000).min(1200);
        Sample {
            t,
            head,
            through,
            due,
            in_flight: SEED + due - head,
            debt: head - through,
            combined: SEED + due - through,
            rss: 100,
            high_water: 200,
            raw: json!({"store_id":[0,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0],
                "head":head,"options":Arm::Fast.policy(),"text":{"head":head,"through":through,
                "complete":head==through},"text_pending":head!=through,
                "time":{"complete":true,"through":head},"time_pending":false}),
        }
    }

    #[test]
    fn replay_checks_client_debt_not_only_service_watermarks() {
        let plan = Plan {
            rate: 600,
            seconds: 2,
            arms: Arms::Standard([Arm::Default, Arm::Fast, Arm::Covered]),
            pattern: Pattern::Uniform,
        };
        let id = StoreId([0; 16]);
        let mut v = [
            sample(0, SEED, 16),
            sample(1_500_000, SEED + 850, SEED + 800),
            sample(2_100_000, SEED + 1200, SEED + 1200),
        ];
        samples_valid(&v, plan, Arm::Fast, id).unwrap();
        v[1].combined = v[1].debt;
        assert!(samples_valid(&v, plan, Arm::Fast, id).is_err());
        v[1] = sample(1_500_000, SEED + 850, SEED + 800);
        v[2].raw["text_pending"] = json!(true);
        assert!(samples_valid(&v, plan, Arm::Fast, id).is_err());
    }

    #[test]
    fn input_pin_binds_exact_bytes_even_if_the_json_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("data.json");
        let pin = save(&path, &json!({"head":12})).unwrap();
        assert_eq!(pinned::<Value>(&path, &pin, 1024).unwrap()["head"], 12);
        fs::write(&path, b"{\"head\":12}").unwrap();
        assert!(pinned::<Value>(&path, &pin, 1024).is_err());
    }
}
