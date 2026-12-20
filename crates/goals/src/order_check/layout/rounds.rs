use super::*;
use order::dispatch::Span;

#[derive(PartialEq, Eq, Clone, Copy)]
enum Kind {
    Inspect,
    Grant,
    Offer,
    Slices,
    Publish,
    Learn,
    Observe,
    Follow,
    View,
}
use Kind::*;

fn kind(item: &Exchange) -> Result<Kind> {
    let p: Value = serde_json::from_str(&item.request)?;
    let call = &p["call"];
    if call == "Inspect" {
        return Ok(Inspect);
    }
    for (name, kind) in [
        ("Grant", Grant),
        ("Offer", Offer),
        ("Slices", Slices),
        ("Publish", Publish),
        ("LearnRun", Learn),
        ("Observe", Observe),
    ] {
        if call.get(name).is_some() {
            return Ok(kind);
        }
    }
    let query = &call["Read"][2];
    if query.get("Follow").is_some() {
        return Ok(Follow);
    }
    if query.get("View").is_some() {
        return Ok(View);
    }
    Err(bad("unknown layout exchange"))
}

fn bracket(span: &Span, items: &[Exchange], start: u64, end: u64) -> Result<()> {
    require(
        span.begin >= start
            && span.end <= end
            && span.begin < span.end
            && span.count == items.len()
            && items.iter().all(|e| {
                span.begin <= e.start_ns && e.start_ns < e.finish_ns && e.finish_ns <= span.end
            }),
        "layout round does not bracket exactly its operations",
    )
}

pub(super) fn check(
    s: &data::Sample,
    trace: &[Exchange],
    runs: &[history::Run],
    session: u64,
    addressed: bool,
) -> Result<[Window; 3]> {
    let h = &s.history;
    let mut spans = s.rounds.iter();
    let mut frames = s.frames.iter();
    let mut at = 0;
    let mut lower = h.start_ns;
    let mut windows = [Window::default(); 3];
    let guarded = s.case.shape == order::wave::Shape::Guarded;
    let mut seq = match (guarded, s.case.arm.grant()) {
        (true, true) => 8,
        (true, false) => 33,
        (false, true) => 2,
        (false, false) => 11,
    };
    for (g, w) in windows.iter_mut().enumerate() {
        let step = &h.steps[g];
        let mut last = lower;
        while let Some(entry) = trace.get(at).filter(|e| e.start_ns < step.read_ns) {
            let op = kind(entry)?;
            if matches!(op, View | Follow | Observe) {
                require(
                    entry.start_ns >= last
                        && entry.start_ns < entry.finish_ns
                        && entry.finish_ns <= step.read_ns,
                    "overlapping or empty layout read",
                )?;
                let ns = entry.finish_ns - entry.start_ns;
                match op {
                    View => {
                        w.local_views += 1;
                        w.view_ns += ns;
                        w.local_view_ns += ns;
                    }
                    Observe => w.observe_ns += ns,
                    _ => w.follow_ns += ns,
                }
                last = entry.finish_ns;
                at += 1;
                continue;
            }
            let width = if matches!(op, Publish | Learn) { 2 } else { 3 };
            let items = trace
                .get(at..at + width)
                .ok_or_else(|| bad("missing layout exchanges"))?;
            let next = spans.next().ok_or_else(|| bad("layout span missing"))?;
            let (start, end) = match op {
                Offer | Slices => (step.inputs_ns, step.release_ns),
                Publish | Learn => (step.release_ns, step.ack_ns),
                _ if entry.start_ns < step.inputs_ns => (lower, step.inputs_ns),
                _ => (step.ack_ns, step.read_ns),
            };
            bracket(next, items, start.max(last), end)?;
            at += width;
            w.rounds += 1;
            w.jobs += width as u64;
            if op == Grant {
                w.grants += 1;
                w.view_ns += next.end - next.begin;
            } else if op == Inspect && trace.get(at).map(kind).transpose()? == Some(View) {
                w.view_ns += next.end - next.begin;
            }
            let frame = if matches!(op, Inspect | Offer) || (addressed && op == Slices) {
                let f = frames
                    .next()
                    .ok_or_else(|| bad("missing compact layout frame"))?;
                require(
                    f.session == session && f.sequence == seq,
                    "stale compact layout ticket",
                )?;
                seq += 1;
                Some(f)
            } else {
                None
            };
            w.remote_bytes += delivery::push_round(next, &items.iter().collect::<Vec<_>>(), frame)?;
            last = next.end;
        }
        let dependent = !guarded && g > 0;
        let grants = if !s.case.arm.grant() {
            0
        } else if !dependent {
            1
        } else if s.case.pending {
            2
        } else {
            9
        };
        let rounds = if !dependent {
            5
        } else if s.case.pending {
            8
        } else {
            14
        };
        require(
            w.grants == grants
                && w.rounds == rounds
                && w.jobs == 3 * rounds - 2
                && w.local_views + w.grants == if dependent { 9 } else { 1 },
            "missing view work or changed barriers",
        )?;
        let slower =
            |f: fn(&order::online::Stamp) -> u64| f(&s.voters[0][g]).max(f(&s.voters[1][g]));
        w.stage_ns = slower(|t| t.stage_ns);
        w.bind_ns = slower(|t| t.bind_ns);
        w.activate_ns = slower(|t| t.activate_ns);
        w.budget_ns = 8 * runs[g].useful;
        w.prepare_ns = step.release_ns - step.inputs_ns;
        w.ack_ns = step.ack_ns - lower;
        w.through_read_ns = step.read_ns - lower;
        w.drain_ns = step.flushed_ns - step.read_ns;
        w.complete_ns = step.end_ns - lower;
        w.frame_bytes = step.members.iter().map(|m| m.vote_bytes).sum();
        lower = step.end_ns;
    }
    require(
        at == trace.len() && spans.next().is_none() && frames.next().is_none(),
        "unused layout evidence",
    )?;
    Ok(windows)
}
