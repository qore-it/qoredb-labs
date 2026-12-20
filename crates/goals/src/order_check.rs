//! Independently replay the two-voter generated histories and reprice their phases.
use crate::{Cli, print_json, required};
use qoredb_goals::{
    GoalError,
    canonical::{is_sha256, sha256_hex},
    order::{self, Arm, Case, Exchange, Report, Sample, Study},
};
use serde_json::{Value, json};
use std::{fs, io::Read, path::Path, process::ExitCode};

mod address;
mod causal;
mod delivery;
mod dispatch;
mod file;
pub(crate) mod finite;
mod history;
mod layout;
mod ledger;
mod lifecycle;
mod mount;
mod native;
mod online;
mod owner;
mod paired;
mod progress;
mod sector;
#[cfg(test)]
mod tests;
mod value;
mod waves;
mod wire;

type Result<T> = std::result::Result<T, GoalError>;
fn bad(s: &str) -> GoalError {
    GoalError::Invalid(s.into())
}
fn require(ok: bool, s: &str) -> Result<()> {
    if ok { Ok(()) } else { Err(bad(s)) }
}
fn number(v: &Value, k: &str) -> Result<u64> {
    v[k].as_u64().ok_or_else(|| bad("expected unsigned cost"))
}

fn pinned(path: &Path, pin: &str, max: u64) -> Result<Vec<u8>> {
    let meta = path.symlink_metadata()?;
    require(
        is_sha256(pin) && meta.is_file() && meta.len() > 0 && meta.len() <= max,
        "invalid evidence file",
    )?;
    let mut buf = Vec::new();
    fs::File::open(path)?.take(max + 1).read_to_end(&mut buf)?;
    require(
        buf.len() as u64 == meta.len() && sha256_hex(&buf) == pin,
        "evidence digest changed",
    )?;
    Ok(buf)
}

fn validate(s: &Sample, case: Case, h: &history::History) -> Result<()> {
    let arm = case.arm;
    require(
        s.case == case
            && s.start_ns <= s.deposited_ns
            && s.deposited_ns <= s.ordering_ns
            && s.ordering_ns <= s.selecting_ns
            && s.selecting_ns < s.ack_ns
            && s.ack_ns < s.drained_ns
            && s.drained_ns <= 120_000_000_000
            && (1..=120_000_000_000).contains(&s.reopen_ns)
            && (s.start_ns < s.deposited_ns) == (arm.staged() || arm.precheck())
            && (s.deposited_ns < s.ordering_ns) == case.race
            && (s.ordering_ns < s.selecting_ns) == (arm == Arm::Log),
        "wrong case or phase bounds",
    )?;
    require(
        s.outcomes == h.target.plan["outcomes"]
            && s.retried == s.outcomes
            && h.target.tip["digest"] == s.head
            && s.reopened_head == s.head
            && s.cuts == h.cuts
            && s.recovered_cuts == h.cuts
            && s.lagging_pages == h.lagging,
        "wrong cut, response or retry",
    )?;
    for (member, v) in s.voters.iter().enumerate() {
        let deposits = u64::from(arm.staged()) * 2 + u64::from(arm.reference());
        let writes = deposits + u64::from(arm == Arm::Log) + 2 * u64::from(case.race) + 2;
        let m = u64::from(arm.staged());
        let reads = m * (3 + u64::from(member == 0)) + u64::from(arm == Arm::Reference);
        let persisted = m + u64::from(arm.reference());
        require(
            v.frame_growth.is_some() == h.measured_cut,
            "missing or unexpected frame charges",
        )?;
        if let Some([early, gap, vote]) = v.frame_growth {
            require(
                (early != 0) == arm.reference()
                    && (gap != 0) == case.race
                    && vote > 0
                    && early
                        .checked_add(gap)
                        .and_then(|n| n.checked_add(vote))
                        .is_some_and(|total| total < v.ledger_growth),
                "invalid offer, competing writer or acceptance growth",
            )?;
        }
        require(
            v.member == member as u8
                && v.ledger_start == 3
                && v.ledger_end == 3 + writes
                && v.ledger_ack == v.ledger_end - u64::from(arm.carry())
                && v.installed == u64::from(case.race)
                && v.ack_debt == 8
                && v.end_debt == 0
                && v.carried == 8 * u64::from(arm.carry()),
            "unexpected durable or applied frontier",
        )?;
        require(
            v.writes == 8 * persisted
                && v.written_bytes == h.target.input_bytes * persisted
                && v.reads == 8 * reads
                && v.read_bytes == h.target.input_bytes * reads,
            "input deposit or reread count changed",
        )?;
        require(
            [v.ledger_bytes, v.ledger_growth, v.projection_growth]
                .iter()
                .all(|n| (1..=16_777_216).contains(n))
                && v.ledger_bytes >= v.written_bytes,
            "missing storage costs",
        )?;
    }
    Ok(())
}

fn median(values: &mut [u64]) -> u64 {
    values.sort_unstable();
    u64::midpoint(values[(values.len() - 1) / 2], values[values.len() / 2])
}

fn analyze(rows: &[(&Sample, &wire::Wire)], useful: u64) -> Value {
    let med = |read: fn(&Sample, &wire::Wire) -> u64| {
        median(&mut rows.iter().map(|(s, w)| read(s, w)).collect::<Vec<_>>())
    };
    let elapsed = rows
        .iter()
        .map(|(s, _)| s.drained_ns - s.start_ns)
        .sum::<u64>();
    let budget = useful * 8;
    let mut ack = rows
        .iter()
        .map(|(s, _)| s.ack_ns - s.start_ns)
        .collect::<Vec<_>>();
    let mid = median(&mut ack);
    let case = rows[0].0.case;
    let mut out = json!({
        "arm":case.arm,"payload_bytes":case.bytes,"intervening":case.race,"samples":rows.len(),
        "cohort_useful_bytes":useful,"serial_budget_ns":budget,
        "order_fits":rows.iter().filter(|(s,_)|s.ack_ns-s.ordering_ns<=budget).count(),
        "cohort_bps_through_drain":useful*(rows.len() as u64)*1_000_000_000/elapsed,
        "ack_p95_ns":ack[(95*ack.len()).div_ceil(100)-1],
        "medians":{
            "deposit_ns":med(|s,_|s.deposited_ns-s.start_ns),"rival_ns":med(|s,_|s.ordering_ns-s.deposited_ns),
            "order_ns":med(|s,_|s.ack_ns-s.ordering_ns),"selection_ns":med(|s,_|s.ack_ns-s.selecting_ns),
            "ack_ns":mid,
            "drained_ns":med(|s,_|s.drained_ns-s.start_ns),"reopen_ns":med(|s,_|s.reopen_ns),
            "order_wire":med(|_,w|w.order),"selection_wire":med(|_,w|w.selection),"total_wire":med(|_,w|w.total),
            "input_reread_bytes":med(|s,_|s.voters.iter().map(|v|v.read_bytes).sum()),
            "ledger_request_bytes":med(|s,_|s.voters.iter().map(|v|v.ledger_bytes).sum()),
            "ledger_growth":med(|s,_|s.voters.iter().map(|v|v.ledger_growth).sum()),
            "projection_growth":med(|s,_|s.voters.iter().map(|v|v.projection_growth).sum())
        }
    });
    if rows[0].1.vote.is_none() {
        out["residual_fits"] = json!(rows.iter().filter(|(_, w)| w.residual_ns <= budget).count());
        out["overlapping_deposits"] = json!(rows.iter().filter(|(_, w)| w.overlap_ns > 0).count());
        out["medians"]["residual_ns"] = json!(med(|_, w| w.residual_ns));
    }
    out
}

fn replay(root: &Path, r: &Report, study: Study) -> Result<Value> {
    let (schema, cases, repetitions) = study.plan();
    require(
        r.schema == schema
            && r.profile == order::PROFILE
            && r.qualification == "none"
            && is_sha256(&r.genesis_sha256)
            && cases.len() == r.samples.len(),
        "wrong study or missing cases",
    )?;
    let config =
        json!({"domain":r.domain,"generation":1,"design":"Complete","placement":[10,20,30]});
    let mut volumes = [None, None];
    let mut wire = vec![];
    for (index, (&case, s)) in cases.iter().zip(&r.samples).enumerate() {
        let mut check = || -> Result<_> {
            let h = history::build(r.domain, case, study)?;
            validate(s, case, &h)?;
            let path = root.join(format!("wire-{index:03}.json"));
            let packets: Vec<Exchange> =
                serde_json::from_slice(&pinned(&path, &s.wire_sha256, 512 * 1024)?)?;
            let w = wire::verify(&packets, s, &config, &h, &mut volumes)?;
            ledger::check(s, &config, &volumes, &h)?;
            Ok((s, w))
        };
        wire.push(check().map_err(|e| bad(&format!("sample {index}: {e}")))?);
    }
    let mut summaries = Vec::new();
    for case in cases.into_iter().filter(|c| c.repeat == 0) {
        let mut group = Vec::new();
        for (sample, wire) in &wire {
            if (Case {
                repeat: 0,
                ..sample.case
            }) == case
            {
                group.push((*sample, wire));
            }
        }
        require(group.len() == repetitions, "wrong sample count")?;
        let useful = history::build(r.domain, case, study)?.target.useful;
        let mut summary = analyze(&group, useful);
        if study != Study::Late {
            summary["vote_path"] = wire::vote::summarize(&group, useful * 8, study)?;
        }
        if matches!(study, Study::Incremental | Study::Cut) {
            summary["wide"] = json!(case.wide);
            let fields = summary["medians"].as_object_mut().expect("medians");
            let pre = fields.remove("deposit_ns").expect("preparation");
            fields.insert("precheck_ns".into(), pre);
        }
        summaries.push(summary);
    }
    let receipt_schema = match study {
        Study::Late => "qoredb-goals/verify-order/v1",
        Study::Vote => "qoredb-goals/verify-vote/v1",
        Study::Incremental => "qoredb-goals/verify-incremental/v1",
        Study::Cut => "qoredb-goals/verify-cut/v1",
    };
    let method = if study != Study::Late {
        "The no-ledger schedule removes only exclusive commit time. Validation, draft and learn still count."
    } else {
        "Order includes Log preparation. Residual removes both entire vote and application RPC spans."
    };
    let mut result = json!({"schema":receipt_schema,"verified":true,"qualification":"none",
        "samples":r.samples.len(),"decisions":8*r.samples.len(),"comparisons":summaries,
        "assumptions":["Generated local histories, two of three voters; no site, power or sustained load claim.",
            "Wire includes unavailable requests and 4 B per frame. Counts are not physical network I/O.",
            method,
            "100 MB/s, 20% reserve. Rates exclude the rival's payload but pay its time. Timings and storage counters are observations, not attested."]});
    if study != Study::Late {
        let applications = if study == Study::Cut {
            Some(
                wire.iter()
                    .map(|(_, w)| {
                        w.vote
                            .as_ref()
                            .map(|c| c.apply)
                            .ok_or_else(|| bad("missing application time"))
                    })
                    .collect::<Result<Vec<_>>>()?,
            )
        } else {
            None
        };
        result["pairs"] = paired::verify(&r.samples, study, applications.as_deref())?;
        result["resumed_pages"] = json!(
            r.samples
                .iter()
                .filter_map(|s| s.lagging_pages.as_ref())
                .map(Vec::len)
                .sum::<usize>()
        );
    }
    if study == Study::Cut {
        result["assumptions"].as_array_mut().expect("assumptions").push(json!(
            "Witness verification rereads stored frames and checks indexes. Removing the entire exclusive ledger call also gives away witness capture. The outside-both-rounds sensitivity additionally removes all vote and learn work."
        ));
    }
    Ok(result)
}

pub(super) fn handles(command: &str) -> bool {
    matches!(
        command,
        "address-space"
            | "verify-address"
            | "causal-space"
            | "verify-causal"
            | "native-space"
            | "verify-native"
            | "lifecycle-space"
            | "verify-lifecycle"
            | "layout-space"
            | "verify-layout"
            | "online-space"
            | "verify-online"
            | "delivery-space"
            | "verify-delivery"
            | "owner-space"
            | "verify-owner"
            | "verify-dispatch"
            | "dispatch-space"
            | "verify-wave"
            | "verify-file"
            | "verify-mount"
            | "verify-value"
            | "verify-sector"
            | "verify-routes"
            | "verify-directory"
            | "verify-columns"
            | "verify-fence"
            | "verify-custody"
            | "verify-overlap"
            | "verify-pair"
            | "verify-retire"
            | "verify-admit"
            | "verify-readback"
    ) || study(command).is_some()
}

pub(super) fn flags(command: &str) -> &'static [&'static str] {
    if command == "address-space" {
        return address::INPUTS;
    }
    if command == "verify-address" {
        return address::FLAGS;
    }
    if command == "causal-space" {
        return causal::INPUTS;
    }
    if command == "verify-causal" {
        return causal::FLAGS;
    }
    if command == "verify-native" {
        return native::FLAGS;
    }
    if command == "native-space" {
        return &[
            "plan",
            "prices",
            "upstream",
            "owner",
            "layout",
            "lifecycle",
            "out",
        ];
    }
    if command == "lifecycle-space" {
        return &["plan", "prices", "upstream", "owner", "layout", "out"];
    }
    if command == "verify-lifecycle" {
        return lifecycle::FLAGS;
    }
    if matches!(command, "layout-space" | "online-space" | "delivery-space") {
        return &["plan", "prices", "upstream", "owner", "out"];
    }
    if matches!(
        command,
        "verify-delivery" | "verify-online" | "verify-layout"
    ) {
        return &[
            "plan", "prices", "upstream", "owner", "bin", "work", "sha256", "out",
        ];
    }
    if matches!(command, "dispatch-space" | "owner-space") {
        return &["plan", "prices", "upstream", "out"];
    }
    if command == "verify-owner" {
        return progress::OWNER_FLAGS;
    }
    if command == "verify-dispatch" {
        return &["plan", "prices", "upstream", "bin", "work", "sha256", "out"];
    }
    progress::prior_flags(command)
}

fn study(command: &str) -> Option<(Study, &'static str)> {
    Some(match command {
        "verify-order" => (Study::Late, "late-order"),
        "verify-vote" => (Study::Vote, "vote-order"),
        "verify-incremental" => (Study::Incremental, "incremental-order"),
        "verify-cut" => (Study::Cut, "cut-order"),
        _ => return None,
    })
}

pub(super) fn run(cli: &Cli) -> Result<ExitCode> {
    match cli.command.as_str() {
        "address-space" => return progress::emit(cli, &progress::address_space(cli)?),
        "causal-space" => return progress::emit(cli, &progress::causal_space(cli)?),
        "native-space" => return progress::emit(cli, &progress::native_space(cli)?),
        "lifecycle-space" => return progress::emit(cli, &progress::lifecycle_space(cli)?),
        "layout-space" | "online-space" | "delivery-space" => {
            return progress::emit(cli, &progress::delivery_space(cli)?);
        }
        "owner-space" => return progress::emit(cli, &progress::funding(cli)?.report),
        "dispatch-space" | "verify-dispatch" => return dispatch::run(cli),
        _ => {}
    }
    let root = Path::new(required(cli, "work")?);
    require(
        root.symlink_metadata()?.is_dir(),
        "expected order evidence directory",
    )?;
    let pin = required(cli, "sha256")?;
    let raw = pinned(&root.join("report.json"), pin, 4 * 1024 * 1024)?;
    if cli.command == "verify-address" {
        return address::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-causal" {
        return causal::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-native" {
        return native::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-lifecycle" {
        return lifecycle::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-layout" {
        return layout::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-online" {
        return online::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-delivery" {
        return delivery::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-owner" {
        return owner::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-readback" {
        return sector::volume::readback::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-admit" {
        return sector::volume::admit::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-retire" {
        return sector::volume::retire::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-pair" {
        return sector::volume::pair::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-overlap" {
        return sector::volume::overlap::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-custody" {
        return sector::volume::custody::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-fence" {
        return sector::volume::fence::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-columns" {
        return sector::volume::columns::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-directory" {
        return sector::volume::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-routes" {
        return sector::projection::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-sector" {
        return sector::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-value" {
        return value::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-mount" {
        return mount::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-file" {
        return file::run(cli, root, &raw, pin);
    }
    if cli.command == "verify-wave" {
        return waves::run(cli, root, &raw, pin);
    }
    let report: Report = serde_json::from_slice(&raw)?;
    pinned(
        Path::new(required(cli, "bin")?),
        &report.binary_sha256,
        256 * 1024 * 1024,
    )?;
    let (study, name) = study(&cli.command).ok_or_else(|| bad("unknown order study"))?;
    let mut receipt = replay(root, &report, study)?;
    receipt["report_sha256"] = json!(pin);
    if cli.json {
        print_json(&receipt)?;
    } else {
        println!("Verified {} {} samples · {pin}", report.samples.len(), name);
    }
    Ok(ExitCode::SUCCESS)
}
