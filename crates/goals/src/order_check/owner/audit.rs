//! Independent D066 owner-round audit against a checked D065 resident source.
use super::*;
use serde::Serialize;

#[cfg(test)]
mod tests;

const OWNER_LIMIT: u64 = 120_000_000_000;
const OWNER_CPU_LIMIT: u64 = 128 * OWNER_LIMIT;

#[derive(Default, Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub(super) struct Totals {
    pub rounds: u64,
    pub jobs: u64,
    pub register_ns: u64,
    pub copy_ns: u64,
    pub dispatch_ns: u64,
    pub entry_ns: u64,
    pub exit_ns: u64,
    pub cpu_ns: u64,
    pub caller_cpu_ns: u64,
    pub paid_ns: u64,
}

fn add_ns(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .ok_or_else(|| bad("owner audit arithmetic overflow"))
}

fn sub_ns(a: u64, b: u64) -> Result<u64> {
    a.checked_sub(b)
        .ok_or_else(|| bad("owner audit interval underflow"))
}

fn window_for(round: &old::Span, source: &old::Sample) -> Result<usize> {
    let mut after = source.history.start_ns;
    let mut found = None;
    for (g, step) in source.history.steps.iter().enumerate() {
        require(step.end_ns >= after, "owner history window reversed")?;
        if round.begin >= after && round.end <= step.end_ns && round.begin < round.end {
            require(found.is_none(), "owner live span matches multiple windows")?;
            found = Some(g);
        }
        after = step.end_ns;
    }
    found.ok_or_else(|| bad("owner live span outside source windows"))
}

pub(super) fn check(sample: &data::Sample, source: &old::Sample) -> Result<[Totals; 3]> {
    require(
        source.case.arm == old::Arm::Resident,
        "owner source is not D065 resident",
    )?;
    require(
        sample.decode_ns <= sample.ready_ns
            && sample.ready_ns <= sample.finish_ns
            && sample.finish_ns <= sample.joined_ns
            && sample.joined_ns <= OWNER_LIMIT,
        "owner sample phases out of order or beyond limit",
    )?;
    require(
        (1..=OWNER_CPU_LIMIT).contains(&sample.process_ns),
        "invalid owner process cpu",
    )?;
    let (fanouts, sends) = match (source.case.shape, source.case.pending) {
        (order::wave::Shape::Guarded, false) => ([5u64, 5, 5], [13u64, 13, 13]),
        (order::wave::Shape::Reply, false) => ([5, 14, 14], [13, 40, 40]),
        (order::wave::Shape::Reply, true) => ([5, 8, 8], [13, 22, 22]),
        _ => return Err(bad("owner source shape is not measured")),
    };
    require(
        source.history.steps.len() == 3
            && source.rounds.len() == source.probes.len()
            && sample.rounds.len() == source.probes.len(),
        "owner source windows or round count changed",
    )?;
    let mut totals = [Totals::default(); 3];
    let mut total_jobs = 0u64;
    let mut total_cpu = 0u64;
    let mut previous_probe_end: Option<u64> = None;
    let mut previous_window: Option<usize> = None;
    for (index, round) in sample.rounds.iter().enumerate() {
        let probe = &round.probe;
        let span = &probe.span;
        let src_probe = source
            .probes
            .get(index)
            .ok_or_else(|| bad("missing owner source probe"))?;
        let src_round = source
            .rounds
            .get(index)
            .ok_or_else(|| bad("missing owner source live span"))?;
        require(
            probe.span.count == src_probe.span.count
                && probe.span.count > 0
                && probe.jobs.len() == probe.span.count,
            "owner member count changed or job lost",
        )?;
        require(
            probe.frames_sha256 == src_probe.frames_sha256,
            "owner probe frames changed",
        )?;
        require(
            sample.ready_ns <= round.register_ns
                && round.register_ns <= round.copy_ns
                && round.copy_ns <= span.begin
                && span.begin < span.end
                && span.end <= sample.finish_ns,
            "owner round phases out of order",
        )?;
        let register_ns = sub_ns(round.copy_ns, round.register_ns)?;
        let copy_ns = sub_ns(span.begin, round.copy_ns)?;
        let dispatch_ns = sub_ns(span.end, span.begin)?;
        require(
            register_ns > 0
                && copy_ns > 0
                && probe.cpu_ns > 0
                && (1..=OWNER_LIMIT).contains(&round.caller_cpu_ns),
            "nonpositive owner registration, copy or cpu",
        )?;
        require(
            probe.cpu_ns <= OWNER_CPU_LIMIT && round.caller_cpu_ns <= probe.cpu_ns,
            "owner probe cpu out of bounds",
        )?;
        if let Some(previous) = previous_probe_end {
            require(
                previous < span.begin && previous <= round.register_ns,
                "consecutive owner probes out of order",
            )?;
        }
        let g = window_for(src_round, source)?;
        if let Some(previous) = previous_window {
            require(g >= previous, "owner source rounds out of window order")?;
        }
        previous_window = Some(g);
        let mut earliest: Option<u64> = None;
        let mut latest: Option<u64> = None;
        for job in &probe.jobs {
            let [begin, finish] = *job;
            require(
                begin < finish && span.begin <= begin && finish <= span.end,
                "owner job outside probe span",
            )?;
            earliest = Some(earliest.map_or(begin, |value| value.min(begin)));
            latest = Some(latest.map_or(finish, |value| value.max(finish)));
        }
        let earliest = earliest.ok_or_else(|| bad("owner round has no jobs"))?;
        let latest = latest.ok_or_else(|| bad("owner round has no jobs"))?;
        let entry_ns = sub_ns(earliest, span.begin)?;
        let exit_ns = sub_ns(span.end, latest)?;
        match sample.case.arm {
            data::Path::Serial => {
                for pair in probe.jobs.windows(2) {
                    require(
                        pair[0][1] <= pair[1][0],
                        "serial owner jobs overlap or are out of order",
                    )?;
                }
            }
            data::Path::Ready => {
                for pair in probe.jobs.windows(2) {
                    require(
                        pair[1][1] <= pair[0][0],
                        "ready owner jobs overlap or are out of order",
                    )?;
                }
            }
            data::Path::Resident | data::Path::Polled => {}
        }
        let jobs = u64::try_from(probe.jobs.len()).map_err(|_| bad("owner job count overflow"))?;
        let total = totals
            .get_mut(g)
            .ok_or_else(|| bad("invalid owner window"))?;
        total.rounds = add_ns(total.rounds, 1)?;
        total.jobs = add_ns(total.jobs, jobs)?;
        total.register_ns = add_ns(total.register_ns, register_ns)?;
        total.copy_ns = add_ns(total.copy_ns, copy_ns)?;
        total.dispatch_ns = add_ns(total.dispatch_ns, dispatch_ns)?;
        total.entry_ns = add_ns(total.entry_ns, entry_ns)?;
        total.exit_ns = add_ns(total.exit_ns, exit_ns)?;
        total.cpu_ns = add_ns(total.cpu_ns, probe.cpu_ns)?;
        total.caller_cpu_ns = add_ns(total.caller_cpu_ns, round.caller_cpu_ns)?;
        total_jobs = add_ns(total_jobs, jobs)?;
        total_cpu = add_ns(total_cpu, probe.cpu_ns)?;
        previous_probe_end = Some(span.end);
    }
    require(
        sample.process_ns >= total_cpu,
        "owner process cpu below probe cpu total",
    )?;
    for (g, total) in totals.iter_mut().enumerate() {
        let expected_rounds = *fanouts
            .get(g)
            .ok_or_else(|| bad("missing owner fanout expectation"))?;
        let expected_jobs = *sends
            .get(g)
            .ok_or_else(|| bad("missing owner send expectation"))?;
        require(
            total.rounds == expected_rounds && total.jobs == expected_jobs,
            "owner fanouts or sends changed",
        )?;
        total.paid_ns = add_ns(add_ns(total.register_ns, total.copy_ns)?, total.dispatch_ns)?;
    }
    match sample.case.arm {
        data::Path::Ready | data::Path::Polled => {
            let credits = sample
                .credits
                .as_ref()
                .ok_or_else(|| bad("missing owner credits"))?;
            require(
                credits.issued == total_jobs
                    && credits.completed == total_jobs
                    && credits.cancelled == 0
                    && credits.discarded == 0
                    && credits.outstanding == 0,
                "owner credits disagree or leave debt",
            )?;
            if sample.case.arm == data::Path::Ready {
                require(credits.empty_polls == 0, "ready owner arm had empty polls")?;
            }
        }
        data::Path::Resident | data::Path::Serial => {
            require(sample.credits.is_none(), "unexpected owner credits")?;
        }
    }
    Ok(totals)
}
