use super::*;
use qoredb::quorum::{QuorumLayout, indexed::Serving, parcel::Courier};
use qoredb_goals::{
    convergence::layout as plan,
    order::{layout as data, online::Path as ReadPath},
};

fn compact_rounds(history: &History, addressed: bool) -> Result<Vec<Span>> {
    let mut spans = vec![];
    for span in history.rounds.iter().filter(|s| s.count == 3) {
        let first = history
            .calls
            .iter()
            .find(|c| c.start_ns >= span.begin && c.finish_ns <= span.end)
            .ok_or("missing broadcast")?;
        let request: Value = serde_json::from_str(&first.request).map_err(|e| e.to_string())?;
        let call = &request["call"];
        if call == "Inspect"
            || call.get("Offer").is_some()
            || (addressed && call.get("Slices").is_some())
        {
            spans.push(*span);
        }
    }
    Ok(spans)
}

pub(super) fn run_case(
    root: &Path,
    seed: &backup::Seal,
    i: usize,
    case: data::Case,
    mut observer: Option<&mut lifecycle::Observer>,
) -> Result<data::Sample> {
    let dir = root.join(format!("history-{i:03}"));
    backup::restore(&root.join("seed"), seed, &dir)?;
    let mut link = Link::open(&dir, seed.config, true, Study::Cut)?;
    let addressed = observer.as_ref().is_some_and(|o| o.address.is_some());
    if addressed {
        link.measure_reads();
    }
    let transport = &link;
    let clock = link.clock;
    let start = Instant::now();
    let serving = match case.path {
        ReadPath::View => Serving::View,
        ReadPath::Index => Serving::Index,
        ReadPath::Fields => Serving::Fields,
    };
    for node in &link.nodes {
        let mut voter = node.lock().map_err(|_| "online lock")?;
        let requested = observer
            .as_ref()
            .and_then(|o| o.probe.as_ref())
            .map_or(serving, causal::Probe::mode);
        checked(voter.enable_online_index(requested))?;
        if let Some(o) = &observer {
            if o.arm.frontier {
                checked(voter.enable_search_frontier())?;
            }
            if o.arm.passive {
                checked(voter.enable_activation_receipts())?;
            }
        }
    }
    let log = delivery::Log::new(transport, delivery::Path::Push);
    let inputs = Case {
        arm: Arm::Resident,
        shape: case.shape,
        pending: case.pending,
        repeat: case.repeat,
    };
    let policy = QuorumLayout {
        slices: case.arm.slices(),
        joined: case.arm.grant(),
    };
    let (startup_ns, mut trial) = thread::scope(|scope| -> Result<_> {
        let workers = checked(Resident::new(scope, &transport))?;
        let courier = checked(if addressed {
            Courier::new_addressed(workers, log.mode(), &log)
        } else {
            Courier::new(workers, log.mode(), &log)
        })?;
        Ok((
            ns(start),
            conduct(
                courier,
                &link,
                &dir,
                seed,
                inputs,
                Options {
                    include_creation: true,
                    layout: policy,
                    observer: observer.as_deref_mut(),
                },
            )?,
        ))
    })?;
    if startup_ns > trial.elected || trial.result.drained_ns > ns(clock) {
        return Err("bad layout clock".into());
    }
    let frames = log.measured(&compact_rounds(&trial, addressed)?)?;
    let image = file_order::from_trace(seed.config, &trial.calls, 3)?;
    let voters = online::compare(&link, &image)?;
    if let Some(extra) = observer.as_mut().and_then(|o| o.address.as_mut()) {
        address::capture(&link, &trial, extra)?;
    }
    if let Some(probe) = observer.as_mut().and_then(|o| o.probe.as_mut()) {
        probe.capture(root, i, &link, &image)?;
    }
    drop(link);
    let peers = reopen(&dir, seed, &mut trial.result, &trial.groups)?;
    let begin = Instant::now();
    let read = |id: usize| -> Result<data::Readback> {
        let voter = peers.nodes[id].lock().map_err(|_| "readback lock")?;
        let values = checked(voter.audit_vote_layout(&image, case.arm.slices()))?;
        serde_json::from_slice(&encode(&values)?).map_err(|e| e.to_string())
    };
    let readback = [read(0)?, read(1)?];
    let audit_ns = ns(begin);
    if let Some(o) = observer {
        o.search(&peers, seed)?;
    }
    let records = std::array::from_fn(|n| sha(&image.records[n]));
    save(
        &root.join(format!("wave-{i:03}.json")),
        &encode(&trial.calls)?,
    )?;
    Ok(data::Sample {
        case,
        history: trial.result,
        records,
        rounds: trial.rounds,
        frames,
        voters,
        readback,
        startup_ns,
        cpu_ns: trial.cpu_ns,
        audit_ns,
    })
}

pub(crate) fn run(root: &Path) -> Result<Value> {
    let (seed, binary_sha256) = delivery::setup(root)?;
    let samples = data::schedule()
        .into_iter()
        .enumerate()
        .map(|(i, c)| run_case(root, &seed, i, c, None))
        .collect::<Result<Vec<_>>>()?;
    let report = data::Report {
        schema: data::SCHEMA.into(),
        plan_sha256: sha(plan::PLAN),
        binary_sha256,
        qualification: "none".into(),
        domain: seed.config.domain.0,
        genesis_sha256: seed.sha256,
        samples,
    };
    let bytes = encode(&report)?;
    if bytes.len() > 4 << 20 {
        return Err("oversized layout report".into());
    }
    save(&root.join("report.json"), &bytes)?;
    Ok(
        json!({"schema":report.schema,"sha256":sha(&bytes),"binary_sha256":report.binary_sha256,
        "plan_sha256":report.plan_sha256,"samples":report.samples.len(),"qualification":"none"}),
    )
}
