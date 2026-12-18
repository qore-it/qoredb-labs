//! Check paired file timing intervals and their per-history charges.
use crate::order_check::{Result, bad, median, require};
use qoredb_goals::order::{
    file::{self, ARMS, Case, Io, Layout, Sample, Stamp, Timing},
    wave::{SHAPES, Shape},
};
use serde_json::{Value, json};

const LIMIT: u64 = 120_000_000_000;
const REPETITIONS: usize = file::REPETITIONS as usize;
const BODY_BYTES: u64 = 15_104;
const GUARDED_BYTES: u64 = 9_440;
const ARM_COUNT: usize = ARMS.len();
type Series = [Option<(History, usize)>; ARM_COUNT];
type Metric = (&'static str, fn(&Charges) -> u64);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Charges {
    elapsed_ns: u64,
    service_ns: u64,
    cut_only_ns: u64,
    voter_service_ns: u64,
    round_span_ns: u64,
    busy_ns: u64,
    setup_ns: u64,
    readback_ns: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WindowCharge {
    cut_only_ns: u64,
    service_ns: u64,
    elapsed_ns: u64,
}

#[derive(Debug)]
struct History {
    charges: Charges,
    windows: Vec<WindowCharge>,
}

fn add(a: u64, b: u64) -> Result<u64> {
    a.checked_add(b)
        .ok_or_else(|| bad("timing charge overflow"))
}

fn sub(a: u64, b: u64) -> Result<u64> {
    a.checked_sub(b)
        .ok_or_else(|| bad("timing interval reversed"))
}

fn delta(candidate: u64, control: u64) -> Result<i64> {
    i64::try_from(i128::from(candidate) - i128::from(control))
        .map_err(|_| bad("signed delta overflow"))
}

fn signed_median(values: &mut [i64]) -> Result<i64> {
    require(!values.is_empty(), "missing paired deltas")?;
    values.sort_unstable();
    let low = values[(values.len() - 1) / 2];
    let high = values[values.len() / 2];
    let mid = (i128::from(low) + i128::from(high)).div_euclid(2);
    i64::try_from(mid).map_err(|_| bad("signed median overflow"))
}

fn p95(values: &mut [u64]) -> u64 {
    values.sort_unstable();
    let index = (95 * values.len()).div_ceil(100) - 1;
    values[index]
}

fn arm_index(io: Io, layout: Layout) -> Result<usize> {
    ARMS.iter()
        .position(|&(i, l)| i == io && l == layout)
        .ok_or_else(|| bad("unknown file arm"))
}

fn window_count(shape: Shape) -> usize {
    if shape == Shape::Abandon { 1 } else { 3 }
}

pub(in crate::order_check) fn window_bytes(shape: Shape, window: usize) -> Result<u64> {
    require(window < window_count(shape), "unexpected window index")?;
    let guarded = shape == Shape::Guarded && window > 0;
    Ok(if guarded { GUARDED_BYTES } else { BODY_BYTES })
}

fn history_bytes(shape: Shape) -> Result<u64> {
    let mut total = 0;
    for window in 0..window_count(shape) {
        total = add(total, window_bytes(shape, window)?)?;
    }
    Ok(total)
}

fn check_phase(stamps: &[Stamp; 2], io: Io, round_begin: u64, round_done: u64) -> Result<()> {
    for (index, stamp) in stamps.iter().enumerate() {
        require(stamp.member == index as u8, "wrong member label")?;
        require(
            stamp.start_ns >= round_begin && stamp.finish_ns <= round_done,
            "phase stamp outside its round",
        )?;
        require(
            stamp.start_ns < stamp.returned_ns && stamp.returned_ns <= stamp.finish_ns,
            "write return order is invalid",
        )?;
        match io {
            Io::Direct => require(
                stamp.returned_ns == stamp.finish_ns,
                "direct call returned before finish",
            )?,
            Io::Buffered => require(
                stamp.returned_ns < stamp.finish_ns,
                "buffered call has no separate sync",
            )?,
        }
    }
    Ok(())
}

fn validate(case: Case, timing: &Timing) -> Result<()> {
    require(
        timing.setup_ns > 0 && timing.setup_ns <= LIMIT,
        "bad setup clock",
    )?;
    require(
        (1..=LIMIT).contains(&timing.readback_ns),
        "bad readback clock",
    )?;
    require(
        timing.rounds.len() == window_count(case.shape),
        "wrong window count",
    )?;
    let mut previous_done = None;
    for round in &timing.rounds {
        require(
            round.begin_ns >= timing.setup_ns
                && round.begin_ns <= round.done_ns
                && round.done_ns <= LIMIT,
            "round clock outside absolute bounds",
        )?;
        if let Some(done) = previous_done {
            require(
                round.begin_ns >= done,
                "next round starts before earlier done",
            )?;
        }
        match (case.layout, &round.body) {
            (Layout::Joint, None) => {}
            (Layout::Joint, Some(_)) => return Err(bad("joint layout has body phase")),
            (Layout::Split, None) => return Err(bad("split layout missing body phase")),
            (Layout::Split, Some(body)) => {
                check_phase(body, case.io, round.begin_ns, round.done_ns)?;
                let barrier = body[0].finish_ns.max(body[1].finish_ns);
                for stamp in &round.cut {
                    require(
                        stamp.start_ns >= barrier,
                        "cut starts before both body phases complete",
                    )?;
                }
            }
        }
        check_phase(&round.cut, case.io, round.begin_ns, round.done_ns)?;
        previous_done = Some(round.done_ns);
    }
    Ok(())
}

fn calculate(timing: &Timing) -> Result<History> {
    let first = timing.rounds.first().ok_or_else(|| bad("missing rounds"))?;
    let last = timing.rounds.last().ok_or_else(|| bad("missing rounds"))?;
    let elapsed_ns = sub(last.done_ns, first.begin_ns)?;
    let mut service_ns = 0;
    let mut cut_only_ns = 0;
    let mut voter_service_ns = 0;
    let mut round_span_ns = 0;
    let mut busy = [0u64; 2];
    let mut windows = Vec::with_capacity(timing.rounds.len());
    for round in &timing.rounds {
        let mut window_service = 0;
        if let Some(body) = &round.body {
            let mut body_max = 0;
            for (member, stamp) in body.iter().enumerate() {
                let span = sub(stamp.finish_ns, stamp.start_ns)?;
                body_max = body_max.max(span);
                busy[member] = add(busy[member], span)?;
                voter_service_ns = add(voter_service_ns, span)?;
            }
            window_service = add(window_service, body_max)?;
        }
        let mut cut_max = 0;
        for (member, stamp) in round.cut.iter().enumerate() {
            let span = sub(stamp.finish_ns, stamp.start_ns)?;
            cut_max = cut_max.max(span);
            busy[member] = add(busy[member], span)?;
            voter_service_ns = add(voter_service_ns, span)?;
        }
        window_service = add(window_service, cut_max)?;
        cut_only_ns = add(cut_only_ns, cut_max)?;
        service_ns = add(service_ns, window_service)?;
        let span = sub(round.done_ns, round.begin_ns)?;
        round_span_ns = add(round_span_ns, span)?;
        windows.push(WindowCharge {
            cut_only_ns: cut_max,
            service_ns: window_service,
            elapsed_ns: span,
        });
    }
    Ok(History {
        charges: Charges {
            elapsed_ns,
            service_ns,
            cut_only_ns,
            voter_service_ns,
            round_span_ns,
            busy_ns: busy[0].max(busy[1]),
            setup_ns: timing.setup_ns,
            readback_ns: timing.readback_ns,
        },
        windows,
    })
}

fn measure(case: Case, timing: &Timing) -> Result<History> {
    validate(case, timing)?;
    calculate(timing)
}

fn comparison(shape: Shape, io: Io, layout: Layout, histories: &[&History]) -> Result<Value> {
    require(histories.len() == REPETITIONS, "wrong repetition count")?;
    let useful = history_bytes(shape)?;
    let budget = useful
        .checked_mul(8)
        .ok_or_else(|| bad("budget overflow"))?;
    let metrics: [Metric; 8] = [
        ("elapsed_ns", |c| c.elapsed_ns),
        ("service_ns", |c| c.service_ns),
        ("cut_only_ns", |c| c.cut_only_ns),
        ("voter_service_ns", |c| c.voter_service_ns),
        ("round_span_ns", |c| c.round_span_ns),
        ("busy_ns", |c| c.busy_ns),
        ("setup_ns", |c| c.setup_ns),
        ("readback_ns", |c| c.readback_ns),
    ];
    let mut medians = serde_json::Map::new();
    let mut minima = serde_json::Map::new();
    let mut ceilings = serde_json::Map::new();
    for (name, select) in metrics {
        let mut values: Vec<u64> = histories.iter().map(|h| select(&h.charges)).collect();
        let low = *values.iter().min().ok_or_else(|| bad("missing samples"))?;
        let high = p95(&mut values);
        let mid = median(&mut values);
        medians.insert(name.to_string(), json!(mid));
        minima.insert(name.to_string(), json!(low));
        ceilings.insert(name.to_string(), json!(high));
    }
    let count = |select: fn(&Charges) -> u64| -> usize {
        histories
            .iter()
            .filter(|h| select(&h.charges) <= budget)
            .count()
    };
    let windows = window_count(shape);
    let mut window_fits = Vec::with_capacity(windows);
    let mut totals = [0usize; 3];
    for window in 0..windows {
        let bytes = window_bytes(shape, window)?;
        let window_budget = bytes.checked_mul(8).ok_or_else(|| bad("budget overflow"))?;
        let mut counts = [0usize; 3];
        for history in histories {
            let w = history
                .windows
                .get(window)
                .ok_or_else(|| bad("missing window charge"))?;
            counts[0] += usize::from(w.cut_only_ns <= window_budget);
            counts[1] += usize::from(w.service_ns <= window_budget);
            counts[2] += usize::from(w.elapsed_ns <= window_budget);
        }
        for (total, count) in totals.iter_mut().zip(counts) {
            *total += count;
        }
        window_fits.push(json!({
            "window": window,
            "useful_bytes": bytes,
            "budget_ns": window_budget,
            "samples": REPETITIONS,
            "cut_only": counts[0],
            "service": counts[1],
            "elapsed": counts[2],
        }));
    }
    Ok(json!({
        "shape": shape,
        "io": io,
        "layout": layout,
        "samples": REPETITIONS,
        "windows": windows,
        "useful_bytes": useful,
        "serial_budget_ns": budget,
        "medians": Value::Object(medians),
        "minima": Value::Object(minima),
        "p95": Value::Object(ceilings),
        "fits": {
            "service": count(|c| c.service_ns),
            "cut_only": count(|c| c.cut_only_ns),
            "elapsed": count(|c| c.elapsed_ns),
        },
        "window_fits": window_fits,
        "window_fits_total": {
            "samples": REPETITIONS * windows,
            "cut_only": totals[0],
            "service": totals[1],
            "elapsed": totals[2],
        },
    }))
}

fn pair(shape: Shape, table: &[Series], control: usize, candidate: usize) -> Result<Value> {
    let mut control_first = 0;
    let mut candidate_first = 0;
    let mut service_wins = 0;
    let mut elapsed_wins = 0;
    let mut cut_wins = 0;
    let mut service_deltas = Vec::with_capacity(REPETITIONS);
    let mut elapsed_deltas = Vec::with_capacity(REPETITIONS);
    let mut cut_deltas = Vec::with_capacity(REPETITIONS);
    for cells in table {
        let (a, a_order) = cells[control]
            .as_ref()
            .ok_or_else(|| bad("missing control sample"))?;
        let (b, b_order) = cells[candidate]
            .as_ref()
            .ok_or_else(|| bad("missing candidate sample"))?;
        require(a_order != b_order, "ambiguous sample order")?;
        if a_order < b_order {
            control_first += 1;
        } else {
            candidate_first += 1;
        }
        let (ca, cb) = (&a.charges, &b.charges);
        service_wins += usize::from(cb.service_ns < ca.service_ns);
        elapsed_wins += usize::from(cb.elapsed_ns < ca.elapsed_ns);
        cut_wins += usize::from(cb.cut_only_ns < ca.cut_only_ns);
        service_deltas.push(delta(cb.service_ns, ca.service_ns)?);
        elapsed_deltas.push(delta(cb.elapsed_ns, ca.elapsed_ns)?);
        cut_deltas.push(delta(cb.cut_only_ns, ca.cut_only_ns)?);
    }
    require(
        control_first == REPETITIONS / 2 && candidate_first == REPETITIONS / 2,
        "unbalanced paired order strata",
    )?;
    let (cio, clayout) = ARMS[control];
    let (dio, dlayout) = ARMS[candidate];
    Ok(json!({
        "shape": shape,
        "control": {"io": cio, "layout": clayout},
        "candidate": {"io": dio, "layout": dlayout},
        "count": REPETITIONS,
        "control_first": control_first,
        "candidate_first": candidate_first,
        "service_wins": service_wins,
        "elapsed_wins": elapsed_wins,
        "cut_wins": cut_wins,
        "service_delta_ns": signed_median(&mut service_deltas)?,
        "elapsed_delta_ns": signed_median(&mut elapsed_deltas)?,
        "cut_delta_ns": signed_median(&mut cut_deltas)?,
    }))
}

pub(super) fn compare(samples: &[Sample]) -> Result<Value> {
    let schedule = file::schedule();
    let expected = SHAPES.len() * REPETITIONS * ARM_COUNT;
    require(
        schedule.len() == expected && samples.len() == expected,
        "wrong timing sample count",
    )?;
    let mut table: Vec<Vec<Series>> = (0..SHAPES.len())
        .map(|_| {
            (0..REPETITIONS)
                .map(|_| std::array::from_fn(|_| None))
                .collect()
        })
        .collect();
    for (position, sample) in samples.iter().enumerate() {
        require(schedule[position] == sample.case, "wrong file schedule")?;
        let shape = SHAPES
            .iter()
            .position(|s| *s == sample.case.shape)
            .ok_or_else(|| bad("unknown shape"))?;
        let repeat = usize::from(sample.case.repeat);
        require(repeat < REPETITIONS, "unknown repetition")?;
        let arm = arm_index(sample.case.io, sample.case.layout)?;
        require(
            table[shape][repeat][arm].is_none(),
            "duplicate scheduled sample",
        )?;
        let history = measure(sample.case, &sample.timing)?;
        table[shape][repeat][arm] = Some((history, position));
    }
    for shape_table in &table {
        for cells in shape_table {
            require(
                cells.iter().all(Option::is_some),
                "missing scheduled sample",
            )?;
        }
    }
    let mut comparisons = Vec::with_capacity(SHAPES.len() * ARM_COUNT);
    let mut pairs = Vec::with_capacity(SHAPES.len() * 6);
    for (si, &shape) in SHAPES.iter().enumerate() {
        for (ai, &(io, layout)) in ARMS.iter().enumerate() {
            let histories = table[si]
                .iter()
                .map(|cells| {
                    cells[ai]
                        .as_ref()
                        .map(|(history, _)| history)
                        .ok_or_else(|| bad("missing repetition arm"))
                })
                .collect::<Result<Vec<_>>>()?;
            comparisons.push(comparison(shape, io, layout, &histories)?);
        }
        for control in 0..ARM_COUNT {
            for candidate in (control + 1)..ARM_COUNT {
                pairs.push(pair(shape, &table[si], control, candidate)?);
            }
        }
    }
    Ok(json!({"comparisons": comparisons, "pairs": pairs}))
}

#[cfg(test)]
mod tests;
