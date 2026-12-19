use super::super::owner;
use super::super::{Result, check, invalid};
use super::{BODY_LIMIT, CHECK_BYTES, NOTICE_BYTES, REPLY_BYTES, TAG_BYTES};
use serde::Serialize;
use serde_json::Value;

#[derive(Clone)]
struct Step {
    kind: String,
    request: u64,
    response: u64,
}

#[derive(Clone)]
struct Window {
    shape: String,
    ordinal: u64,
    record: u64,
    steps: Vec<Step>,
}

#[derive(Clone, Serialize)]
pub(super) struct Row {
    pub g: u64,
    pub pending: bool,
    pub arm: String,
    pub late: bool,
    pub label: String,
    pub count: u64,
    pub checks: u64,
    pub writes: u64,
    pub bytes: u64,
    pub order_bps: u64,
    pub wire_ns: u64,
    pub turns: u64,
    pub work: u64,
    pub budget: u64,
    pub caller: u64,
    pub local: u64,
}

fn u64_at(value: &Value, key: &str, message: &str) -> Result<u64> {
    value[key].as_u64().ok_or_else(|| invalid(message))
}

fn parse_windows(src: &Value) -> Result<Vec<Window>> {
    let raw = src["source"]["windows"]
        .as_array()
        .ok_or_else(|| invalid("missing D063 capture windows"))?;
    check(raw.len() == 10, "changed D063 capture row count")?;
    raw.iter()
        .map(|w| {
            let steps = w["steps"]
                .as_array()
                .ok_or_else(|| invalid("missing captured steps"))?
                .iter()
                .map(|s| {
                    Ok(Step {
                        kind: s["kind"]
                            .as_str()
                            .ok_or_else(|| invalid("missing captured step kind"))?
                            .into(),
                        request: u64_at(s, "request", "missing captured request")?,
                        response: u64_at(s, "response", "missing captured response")?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            check(steps.len() >= 3, "missing captured write steps")?;
            Ok(Window {
                shape: w["shape"]
                    .as_str()
                    .ok_or_else(|| invalid("missing captured shape"))?
                    .into(),
                ordinal: u64_at(w, "ordinal", "missing captured ordinal")?,
                record: u64_at(w, "record_bytes", "missing captured record size")?,
                steps,
            })
        })
        .collect()
}

fn write_step<'a>(w: &'a Window, kind: &str) -> Result<&'a Step> {
    let mut found = None;
    for s in &w.steps {
        if s.kind == kind {
            check(found.is_none(), "duplicate captured write step")?;
            found = Some(s);
        }
    }
    found.ok_or_else(|| invalid("missing captured write step"))
}

fn wire(bytes: u64, gbps: u64) -> Result<u64> {
    let ns = (u128::from(bytes) * 8).div_ceil(u128::from(gbps));
    u64::try_from(ns).map_err(|_| invalid("wire time overflow"))
}

fn add_group(bytes: &mut u128, wire_ns: &mut u128, group: u64, gbps: u64) -> Result<()> {
    *bytes = bytes
        .checked_add(u128::from(group))
        .ok_or_else(|| invalid("delivery byte overflow"))?;
    *wire_ns = wire_ns
        .checked_add(u128::from(wire(group, gbps)?))
        .ok_or_else(|| invalid("delivery wire overflow"))?;
    Ok(())
}

fn charge(w: &Window, arm: &str, late: bool, gbps: u64) -> Result<(u64, u64)> {
    let offer = write_step(w, "Offer")?;
    let publish = write_step(w, "Publish")?;
    let learn = write_step(w, "LearnRun")?;
    check(
        w.record >= offer.request && w.record <= BODY_LIMIT,
        "body size outside bound",
    )?;
    let mut bytes = 0u128;
    let mut wire_ns = 0u128;
    for step in &w.steps {
        if matches!(step.kind.as_str(), "Offer" | "Publish" | "LearnRun") {
            continue;
        }
        add_group(&mut bytes, &mut wire_ns, 2 * CHECK_BYTES, gbps)?;
        add_group(&mut bytes, &mut wire_ns, REPLY_BYTES, gbps)?;
    }
    match arm {
        "push" => {
            let group = 2u64
                .checked_mul(NOTICE_BYTES + w.record)
                .ok_or_else(|| invalid("push body overflow"))?;
            add_group(&mut bytes, &mut wire_ns, group, gbps)?;
        }
        "fetch" => {
            let k: u64 = if late { 2 } else { 1 };
            add_group(&mut bytes, &mut wire_ns, 2 * NOTICE_BYTES, gbps)?;
            add_group(
                &mut bytes,
                &mut wire_ns,
                k.checked_mul(NOTICE_BYTES)
                    .ok_or_else(|| invalid("fetch request overflow"))?,
                gbps,
            )?;
            let data = k
                .checked_mul(NOTICE_BYTES + w.record)
                .ok_or_else(|| invalid("fetch body overflow"))?;
            add_group(&mut bytes, &mut wire_ns, data, gbps)?;
        }
        _ => return Err(invalid("unknown delivery arm")),
    }
    add_group(
        &mut bytes,
        &mut wire_ns,
        offer
            .response
            .checked_add(TAG_BYTES)
            .ok_or_else(|| invalid("offer reply overflow"))?,
        gbps,
    )?;
    for step in [publish, learn] {
        for size in [step.request, step.response] {
            add_group(
                &mut bytes,
                &mut wire_ns,
                size.checked_add(TAG_BYTES)
                    .ok_or_else(|| invalid("written reply overflow"))?,
                gbps,
            )?;
        }
    }
    Ok((
        u64::try_from(bytes).map_err(|_| invalid("delivery bytes overflow"))?,
        u64::try_from(wire_ns).map_err(|_| invalid("delivery wire time overflow"))?,
    ))
}

fn work(record: u64, arm: &str, late: bool) -> Result<u64> {
    let k = if late { 2 } else { 1 };
    let remote_copies = if arm == "push" { 2 } else { k };
    let checked_targets = if late { 3 } else { 2 };
    let factor = 2 + remote_copies + 1 + 2 * checked_targets;
    record
        .checked_mul(factor)
        .ok_or_else(|| invalid("delivery work overflow"))
}

fn order_bps(bytes: u64, count: u64, budget: u64) -> Result<u64> {
    check(budget > 0, "zero delivery budget")?;
    let bps = (u128::from(bytes) * u128::from(count) * 800_000_000).div_ceil(u128::from(budget));
    u64::try_from(bps).map_err(|_| invalid("delivery order rate overflow"))
}

struct Frame<'a> {
    window: &'a Window,
    base_turns: u64,
    local: u64,
    caller: u64,
    count: u64,
    budget: u64,
}

fn expand(g: u64, pending: bool, label: String, frame: Frame) -> Result<Vec<Row>> {
    let checks = frame
        .base_turns
        .checked_sub(3)
        .ok_or_else(|| invalid("delivery inspection count"))?;
    let mut rows = vec![];
    for arm in ["push", "fetch"] {
        let writes = if arm == "push" { 3 } else { 4 };
        let turns = checks
            .checked_add(writes)
            .ok_or_else(|| invalid("delivery turn overflow"))?;
        for late in [false, true] {
            let (bytes, wire_ns) = charge(frame.window, arm, late, g)?;
            let work = work(frame.window.record, arm, late)?;
            let order = order_bps(bytes, frame.count, frame.budget)?;
            rows.push(Row {
                g,
                pending,
                arm: arm.into(),
                late,
                label: label.clone(),
                count: frame.count,
                checks,
                writes,
                bytes,
                order_bps: order,
                wire_ns,
                turns,
                work,
                budget: frame.budget,
                caller: frame.caller,
                local: frame.local,
            });
        }
    }
    Ok(rows)
}

pub(super) fn build(previous: &owner::Funding, src: &Value) -> Result<Vec<Row>> {
    check(previous.links.len() == 4, "changed owner link count")?;
    let windows = parse_windows(src)?;
    let mut rows = Vec::with_capacity(4 * 14 * 4);
    for link in &previous.links {
        check(
            matches!(link.gbps, 50 | 100) && link.rows.len() == 14,
            "changed owner link rows",
        )?;
        let g2 = link
            .rows
            .iter()
            .find(|r| r.label == "Guarded:2")
            .ok_or_else(|| invalid("missing Guarded:2 owner row"))?
            .local_ns;
        for (i, old) in link.rows.iter().enumerate() {
            check(old.count > 0, "zero owner count")?;
            if i < 10 {
                let w = &windows[i];
                check(
                    old.label == format!("{}:{}", w.shape, w.ordinal),
                    "captured row order changed",
                )?;
                let caller = if w.shape == "Reply" && w.ordinal > 0 {
                    16_000
                } else {
                    0
                };
                rows.extend(expand(
                    link.gbps,
                    link.pending,
                    old.label.clone(),
                    Frame {
                        window: w,
                        base_turns: old.turns,
                        local: old.local_ns,
                        caller,
                        count: old.count,
                        budget: old.budget_ns,
                    },
                )?);
            } else {
                check(
                    old.label.starts_with("steady:")
                        && windows[5].shape == "Guarded"
                        && windows[5].ordinal == 2,
                    "changed sustained owner row",
                )?;
                let local = old.local_ns.max(
                    old.count
                        .checked_mul(g2)
                        .ok_or_else(|| invalid("sustained local work overflow"))?,
                );
                rows.extend(expand(
                    link.gbps,
                    link.pending,
                    old.label.clone(),
                    Frame {
                        window: &windows[5],
                        base_turns: 5,
                        local,
                        caller: 0,
                        count: old.count,
                        budget: old.budget_ns,
                    },
                )?);
            }
        }
    }
    check(rows.len() == 4 * 14 * 4, "lost delivery row")?;
    Ok(rows)
}

pub(super) fn peak(rows: &[Row], arm: &str) -> Result<u64> {
    rows.iter()
        .filter(|r| r.arm == arm)
        .map(|r| r.order_bps)
        .max()
        .filter(|&n| n > 0)
        .ok_or_else(|| invalid("missing delivery arm order rate"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(kind: &str, request: u64, response: u64) -> Step {
        Step {
            kind: kind.into(),
            request,
            response,
        }
    }

    #[test]
    fn arithmetic_prices_push_and_fetch() {
        let w = Window {
            shape: "Open".into(),
            ordinal: 0,
            record: 24576,
            steps: vec![
                step("Offer", 19016, 712),
                step("Publish", 344, 1431),
                step("LearnRun", 284, 1022),
                step("View", 175, 591),
                step("Follow", 175, 591),
            ],
        };
        assert_eq!(charge(&w, "push", false, 50).unwrap(), (53809, 8614));
        assert_eq!(charge(&w, "fetch", false, 50).unwrap(), (29441, 4716));
        assert_eq!(charge(&w, "fetch", true, 50).unwrap(), (54225, 8682));
        assert_eq!(charge(&w, "fetch", true, 100).unwrap().0, 54225);
        assert!(charge(&w, "other", false, 50).is_err());
        assert!(order_bps(1, 1, 0).is_err());
        assert_eq!(work(24576, "push", false).unwrap(), 221184);
        assert_eq!(work(24576, "push", true).unwrap(), 270336);
        assert_eq!(work(24576, "fetch", false).unwrap(), 196608);
        assert_eq!(work(24576, "fetch", true).unwrap(), 270336);
        assert_eq!(order_bps(53809, 1, 120832).unwrap(), 356256621);
    }

    #[test]
    fn oversized_or_undersized_body_is_refused() {
        let mut w = Window {
            shape: "Open".into(),
            ordinal: 0,
            record: 100,
            steps: vec![
                step("Offer", 101, 712),
                step("Publish", 344, 1431),
                step("LearnRun", 284, 1022),
            ],
        };
        assert!(charge(&w, "push", false, 50).is_err());
        w.record = BODY_LIMIT + 1;
        assert!(charge(&w, "push", false, 50).is_err());
    }
}
