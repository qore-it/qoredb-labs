//! Bind live fan-out spans to replay probes and per-window charges.
use super::*;
use order::dispatch::{Probe, Span};
use order::wave::Sample as WaveSample;
use qoredb_goals::canonical::{digest_of, is_sha256};

const FRAME_MAX: u64 = 65_536;

fn add_u64(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .ok_or_else(|| bad("dispatch arithmetic overflow"))
}

fn sub_u64(a: u64, b: u64) -> Result<u64> {
    a.checked_sub(b)
        .ok_or_else(|| bad("dispatch interval underflow"))
}

fn add_usize(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b)
        .ok_or_else(|| bad("dispatch index overflow"))
}

fn frame_len(len: usize) -> Result<u64> {
    let bytes = u64::try_from(len).map_err(|_| bad("dispatch frame too large"))?;
    let framed = add_u64(bytes, 4)?;
    require(framed <= FRAME_MAX, "dispatch frame exceeds reservation")?;
    Ok(framed)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Inspect,
    Offer,
    Publish,
    LearnRun,
    Scalar,
}

impl Kind {
    fn fanout(self) -> Option<usize> {
        match self {
            Self::Inspect | Self::Offer => Some(3),
            Self::Publish | Self::LearnRun => Some(2),
            Self::Scalar => None,
        }
    }
}

pub(super) struct Entry {
    pub(super) member: u8,
    pub(super) kind: Kind,
    pub(super) bytes: u64,
    pub(super) peak: u64,
    pub(super) window: usize,
}

pub(super) struct Group {
    pub(super) start: usize,
    pub(super) len: usize,
    pub(super) kind: Kind,
    pub(super) window: usize,
}

impl Group {
    fn end(&self) -> Result<usize> {
        add_usize(self.start, self.len)
    }
}

pub(super) struct ProbeCharge {
    pub(super) live_ns: u64,
    pub(super) outside_ns: u64,
    pub(super) replay_ns: u64,
    pub(super) replay_cpu_ns: u64,
}

pub(super) fn parse_entry(e: &Exchange) -> Result<Entry> {
    require(e.start_ns <= e.finish_ns, "reversed live exchange")?;
    let request: Value = serde_json::from_str(&e.request)?;
    let member = request
        .get("member")
        .and_then(Value::as_u64)
        .and_then(|member| u8::try_from(member).ok())
        .ok_or_else(|| bad("missing dispatch packet member"))?;
    require(member < 3, "invalid dispatch packet member")?;
    let call = request
        .get("call")
        .ok_or_else(|| bad("missing dispatch packet call"))?;
    let kind = if call.as_str() == Some("Inspect") {
        Kind::Inspect
    } else if call.get("Offer").is_some() {
        Kind::Offer
    } else if call.get("Publish").is_some() {
        Kind::Publish
    } else if call.get("LearnRun").is_some() {
        Kind::LearnRun
    } else {
        Kind::Scalar
    };
    if kind == Kind::Scalar {
        require(
            member == 0 && e.response.is_some(),
            "nonlocal scalar data call",
        )?;
    }
    let request_bytes = frame_len(e.request.len())?;
    let response_bytes = match &e.response {
        Some(raw) => frame_len(raw.len())?,
        None => 0,
    };
    let bytes = add_u64(request_bytes, response_bytes)?;
    let peak = request_bytes.max(response_bytes);
    Ok(Entry {
        member,
        kind,
        bytes,
        peak,
        window: 0,
    })
}

pub(super) fn group_entries(entries: &[Entry]) -> Result<Vec<Group>> {
    let mut groups = Vec::new();
    let mut cursor = 0usize;
    while let Some(entry) = entries.get(cursor) {
        if let Some(width) = entry.kind.fanout() {
            let end = add_usize(cursor, width)?;
            require(end <= entries.len(), "incomplete fanout round")?;
            let mut members = Vec::with_capacity(width);
            for offset in 0..width {
                let item = entries
                    .get(cursor + offset)
                    .ok_or_else(|| bad("missing fanout exchange"))?;
                require(
                    item.kind == entry.kind && item.window == entry.window,
                    "mixed or split fanout round",
                )?;
                members.push(item.member);
            }
            members.sort_unstable();
            require(
                members == (0..width as u8).collect::<Vec<_>>(),
                "round members are not ascending from zero",
            )?;
            groups.push(Group {
                start: cursor,
                len: width,
                kind: entry.kind,
                window: entry.window,
            });
            cursor = end;
        } else {
            cursor = add_usize(cursor, 1)?;
        }
    }
    Ok(groups)
}

fn window_for(e: &Exchange, sample: &WaveSample) -> Result<usize> {
    let mut after = sample.start_ns;
    for (g, step) in sample.steps.iter().enumerate() {
        if e.start_ns >= after && e.finish_ns <= step.end_ns {
            return Ok(g);
        }
        after = step.end_ns;
    }
    Err(bad("exchange outside history window"))
}

pub(super) fn frames_digest(trace: &[Exchange], group: &Group) -> Result<String> {
    let end = group.end()?;
    let mut frames: Vec<(u8, String, Option<String>)> = Vec::with_capacity(group.len);
    for index in group.start..end {
        let e = trace
            .get(index)
            .ok_or_else(|| bad("missing round exchange"))?;
        let entry = parse_entry(e)?;
        frames.push((entry.member, e.request.clone(), e.response.clone()));
    }
    frames.sort_by_key(|item| item.0);
    require(
        frames.len() == group.len
            && frames
                .iter()
                .enumerate()
                .all(|(i, (member, _, _))| usize::from(*member) == i),
        "round members are not ascending",
    )?;
    Ok(digest_of(&frames)?)
}

pub(super) fn validate_round(
    trace: &[Exchange],
    group: &Group,
    span: &Span,
    probe: &Probe,
) -> Result<ProbeCharge> {
    require(
        span.count == group.len && probe.span.count == group.len,
        "round or probe count changed",
    )?;
    require(span.begin < span.end, "empty or reversed live round")?;
    require(
        probe.span.begin < probe.span.end,
        "empty or reversed probe span",
    )?;
    let end = group.end()?;
    let mut first: Option<u64> = None;
    let mut latest: Option<u64> = None;
    for index in group.start..end {
        let e = trace
            .get(index)
            .ok_or_else(|| bad("missing round exchange"))?;
        require(
            span.begin <= e.start_ns && e.start_ns <= e.finish_ns && e.finish_ns <= span.end,
            "round span does not bracket fanout",
        )?;
        first = Some(first.map_or(e.start_ns, |value| value.min(e.start_ns)));
        latest = Some(latest.map_or(e.finish_ns, |value| value.max(e.finish_ns)));
    }
    let first = first.ok_or_else(|| bad("empty fanout round"))?;
    let latest = latest.ok_or_else(|| bad("empty fanout round"))?;
    let live_ns = sub_u64(span.end, span.begin)?;
    let outside_ns = add_u64(sub_u64(first, span.begin)?, sub_u64(span.end, latest)?)?;
    let replay_ns = sub_u64(probe.span.end, probe.span.begin)?;
    require(probe.jobs.len() == group.len, "probe job count differs")?;
    for job in &probe.jobs {
        let [begin, finish] = *job;
        require(begin < finish, "empty or reversed replay job")?;
        require(
            probe.span.begin <= begin && finish <= probe.span.end,
            "replay job outside probe span",
        )?;
    }
    let digest = frames_digest(trace, group)?;
    require(
        is_sha256(&probe.frames_sha256) && probe.frames_sha256 == digest,
        "replay frames differ from live exchange",
    )?;
    require(
        (1..=128 * LIMIT).contains(&probe.cpu_ns),
        "invalid replay process cpu",
    )?;
    Ok(ProbeCharge {
        live_ns,
        outside_ns,
        replay_ns,
        replay_cpu_ns: probe.cpu_ns,
    })
}

pub(super) fn check(
    trace: &[Exchange],
    evidence: &order::dispatch::Sample,
    expected: &history::waves::Expected,
    wire_bytes: u64,
) -> Result<Vec<Window>> {
    let sample = &evidence.history;
    let (rounds, probes) = (&evidence.rounds, &evidence.probes);
    require(
        !sample.steps.is_empty() && sample.steps.len() == expected.runs.len(),
        "incomplete dispatch history windows",
    )?;
    let mut entries = Vec::with_capacity(trace.len());
    let mut last_start: Option<u64> = None;
    for exchange in trace {
        let mut entry = parse_entry(exchange)?;
        entry.window = window_for(exchange, sample)?;
        if let Some(previous) = last_start {
            require(previous <= exchange.start_ns, "live exchanges out of order")?;
        }
        last_start = Some(exchange.start_ns);
        entries.push(entry);
    }
    let groups = group_entries(&entries)?;
    require(
        !entries.is_empty() && !groups.is_empty(),
        "missing live fanout rounds",
    )?;
    require(
        rounds.len() == groups.len() && probes.len() == groups.len(),
        "extra or missing dispatch spans",
    )?;
    let mut windows: Vec<Window> = expected
        .runs
        .iter()
        .map(|run| Window {
            phases: Phases::default(),
            useful: run.useful,
            rounds: 0,
            live_ns: 0,
            outside_ns: 0,
            replay_ns: 0,
            replay_cpu_ns: 0,
            bytes: 0,
            peak_frame: 0,
        })
        .collect();
    require(windows.len() == sample.steps.len(), "window count changed")?;
    for entry in &entries {
        let window = windows
            .get_mut(entry.window)
            .ok_or_else(|| bad("invalid dispatch window"))?;
        window.bytes = add_u64(window.bytes, entry.bytes)?;
        window.peak_frame = window.peak_frame.max(entry.peak);
        require(
            window.peak_frame <= FRAME_MAX,
            "dispatch frame exceeds reservation",
        )?;
    }
    let mut cursor = 0usize;
    let mut group_index = 0usize;
    let mut previous_end: Option<u64> = None;
    let mut previous_probe_end: Option<u64> = None;
    while cursor < entries.len() {
        if groups
            .get(group_index)
            .is_some_and(|group| group.start == cursor)
        {
            let group = groups
                .get(group_index)
                .ok_or_else(|| bad("missing fanout round"))?;
            let span = rounds
                .get(group_index)
                .ok_or_else(|| bad("missing live round span"))?;
            let probe = probes
                .get(group_index)
                .ok_or_else(|| bad("missing replay probe"))?;
            let g = group.window;
            let step = sample
                .steps
                .get(g)
                .ok_or_else(|| bad("missing dispatch window"))?;
            let after = if g == 0 {
                sample.start_ns
            } else {
                sample
                    .steps
                    .get(g - 1)
                    .ok_or_else(|| bad("missing previous window"))?
                    .end_ns
            };
            require(
                span.begin >= after && span.end <= step.end_ns,
                "round span outside history window",
            )?;
            match group.kind {
                Kind::Offer => require(
                    span.begin >= step.inputs_ns && span.end <= step.launched_ns,
                    "offer round outside preparation phase",
                )?,
                Kind::Publish | Kind::LearnRun => require(
                    span.begin >= step.release_ns && span.end <= step.ack_ns,
                    "release round outside publication phase",
                )?,
                Kind::Inspect => require(
                    (span.begin >= after && span.end <= step.inputs_ns)
                        || (span.begin >= step.ack_ns && span.end <= step.read_ns),
                    "inspect round outside read phase",
                )?,
                Kind::Scalar => return Err(bad("scalar exchange inside fanout round")),
            }
            require(
                probe.span.begin >= evidence.replay_ready_ns
                    && probe.span.end <= evidence.replay_end_ns,
                "probe span outside replay phase",
            )?;
            if let Some(previous) = previous_probe_end {
                require(
                    previous < probe.span.begin,
                    "probe spans not strictly ordered",
                )?;
            }
            previous_probe_end = Some(probe.span.end);
            let charge = validate_round(trace, group, span, probe)?;
            let window = windows
                .get_mut(g)
                .ok_or_else(|| bad("missing dispatch window"))?;
            window.rounds = add_u64(window.rounds, 1)?;
            window.live_ns = add_u64(window.live_ns, charge.live_ns)?;
            window.outside_ns = add_u64(window.outside_ns, charge.outside_ns)?;
            window.replay_ns = add_u64(window.replay_ns, charge.replay_ns)?;
            window.replay_cpu_ns = add_u64(window.replay_cpu_ns, charge.replay_cpu_ns)?;
            let p = &mut window.phases;
            match group.kind {
                Kind::Inspect => p.inspect_ns += charge.live_ns,
                Kind::Offer => p.offer_ns = charge.live_ns,
                Kind::Publish => {
                    p.publish_ns = charge.live_ns;
                    for packet in &trace[group.start..group.end()?] {
                        let [a, b] = packet
                            .vote
                            .as_ref()
                            .ok_or_else(|| bad("missing ledger interval"))?
                            .ledger;
                        p.longest_ledger_ns = p.longest_ledger_ns.max(sub_u64(b, a)?);
                    }
                }
                Kind::LearnRun => p.apply_ns = charge.live_ns,
                Kind::Scalar => return Err(bad("nonvoting replay job")),
            }
            let enter = probe
                .jobs
                .iter()
                .map(|j| j[0])
                .min()
                .ok_or_else(|| bad("no replay entry"))?;
            let exit = probe
                .jobs
                .iter()
                .map(|j| j[1])
                .max()
                .ok_or_else(|| bad("no replay exit"))?;
            p.replay_entry_ns += enter - probe.span.begin;
            p.replay_exit_ns += probe.span.end - exit;
            if let Some(previous) = previous_end {
                require(
                    previous <= span.begin,
                    "live phases overlap or out of order",
                )?;
            }
            previous_end = Some(span.end);
            cursor = group.end()?;
            group_index = add_usize(group_index, 1)?;
            continue;
        }
        let exchange = trace
            .get(cursor)
            .ok_or_else(|| bad("missing local exchange"))?;
        if let Some(previous) = previous_end {
            require(
                previous <= exchange.start_ns,
                "local call overlaps live phase",
            )?;
        }
        previous_end = Some(exchange.finish_ns);
        cursor = add_usize(cursor, 1)?;
    }
    require(
        cursor == entries.len() && group_index == groups.len(),
        "unaccounted dispatch phases",
    )?;
    let mut total = 0u64;
    for window in &windows {
        let p = &window.phases;
        require(
            p.publish_ns >= p.longest_ledger_ns
                && p.longest_ledger_ns > 0
                && p.offer_ns + p.publish_ns + p.apply_ns + p.inspect_ns == window.live_ns
                && p.replay_entry_ns + p.replay_exit_ns <= window.replay_ns,
            "incomplete dispatch phase ledger",
        )?;
        total = add_u64(total, window.bytes)?;
    }
    require(
        total == wire_bytes,
        "live framed bytes differ from audited trace",
    )?;
    Ok(windows)
}
