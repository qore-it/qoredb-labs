//! Fresh continuing histories for the generated value-order shapes.
use crate::{Result, encode, late_order::net::Link, ns, sha};
use qoredb::{
    handoff::branches::{Document, Select, View},
    quorum::{
        Answer, Batch, Config, CutMode, Leader, Mode, Packet, Read, Response, Transaction, Verdict,
        indexed::generation::Series,
    },
};
use qoredb_goals::order::{
    Exchange, Study,
    value::{self, Source},
    wave::Shape,
};
use qoredb_reference::{checked, local::Local, view};
use serde_json::{Value, json};
use std::{path::Path, time::Instant};

const WIDTH: usize = 8;
const KEYS: [u8; 6] = [0, 2, 16, 33, 128, 254];

fn normal_keys(i: u8) -> [u8; 4] {
    [2 * i, 2 * i + 1, 128 + 2 * i, 129 + 2 * i]
}

fn base_time(c: usize) -> i64 {
    10 + ((c * 7) % 11) as i64
}

fn write_key(c: usize, i: u8, old: u8, dense: bool) -> u8 {
    if old == 175 {
        175 + (((c / 64) + usize::from(c % 16 == 7)) % 4) as u8
    } else if dense
        && (128..=173).contains(&old)
        && ((c * 13 + usize::from(i) * 11 + c / 9) % 7) < 3
    {
        old + 52
    } else {
        old
    }
}

fn write_time(c: usize, i: u8, j: usize, dense: bool) -> i64 {
    if dense {
        10 + ((c * 7 + usize::from(i) * 17 + j * 3 + (c / 3) * j + c / 17) % 19) as i64
    } else if i == 6 && j == 3 && c % 16 == 11 {
        8 + ((c / 16) % 2) as i64
    } else {
        base_time(c)
    }
}

fn expected(shape: Shape, g: usize, j: usize) -> Verdict {
    if shape == Shape::Guarded && g > 0 {
        match j {
            0 => Verdict::Conflict,
            1 => Verdict::Exists,
            2 => Verdict::ReadOnly,
            _ => Verdict::Committed,
        }
    } else {
        Verdict::Committed
    }
}

fn build_group(
    l: &Leader<&Link>,
    c: usize,
    shape: Shape,
    g: usize,
    time: i64,
    dense: Option<bool>,
) -> Result<Vec<Transaction>> {
    let mut txs = Vec::with_capacity(WIDTH);
    for j in 0..WIDTH {
        let i = (8 * g + j) as u8;
        let id = 100 + (24 * c) as u64 + u64::from(i);
        let mut t = checked(l.begin(0, 0, id))?;
        let mut copied = None;
        if shape == Shape::Reply && g > 0 && j == 0 {
            let prior = checked(l.point(&mut t, 2 * (i - 8), Select::Latest))?;
            let doc = prior.document.ok_or("missing predecessor")?;
            copied = Some(doc.edit.text().ok_or("no caller choice")?.to_owned());
        }
        if shape == Shape::Guarded && g > 0 {
            match j {
                0 => {
                    let _ = checked(l.range(&mut t, 0, 2, Select::Latest))?;
                }
                1 => {
                    checked(t.insert(2, time, &value::text(c, i, 2)))?;
                    txs.push(t);
                    continue;
                }
                2 => {
                    let p = checked(l.point(&mut t, 0, Select::Effective(1)))?;
                    if p.document.is_some() {
                        return Err("wrong effective cut".into());
                    }
                    txs.push(t);
                    continue;
                }
                _ => {}
            }
        }
        for (at, old) in normal_keys(i).into_iter().enumerate() {
            let (key, write_at) = match dense {
                Some(d) => (write_key(c, i, old, d), write_time(c, i, at, d)),
                None => (old, time),
            };
            let body = if at == 0 {
                copied.take().unwrap_or_else(|| value::text(c, i, key))
            } else {
                value::text(c, i, key)
            };
            checked(t.put(key, write_at, &body))?;
        }
        txs.push(t);
    }
    Ok(txs)
}

fn check_batch(shape: Shape, g: usize, before: u64, config: Config, batch: &Batch) -> Result<()> {
    if batch.outcomes.len() != WIDTH
        || batch.reused.len() != WIDTH
        || batch.reused.iter().any(|r| *r)
    {
        return Err("unexpected retry or width".into());
    }
    for (j, d) in batch.outcomes.iter().enumerate() {
        let verdict = expected(shape, g, j);
        let sequence = before.checked_add(j as u64 + 1).ok_or("slot overflow")?;
        let events: u16 = if verdict == Verdict::Committed { 4 } else { 0 };
        if d.verdict != verdict
            || d.receipt.store_id != config.domain
            || d.receipt.sequence != sequence
            || d.receipt.events != events
        {
            return Err(format!("unexpected decision at group {g} slot {j}: {d:?}"));
        }
    }
    Ok(())
}

fn feed_page(
    l: &Leader<&Link>,
    before: &View,
    after: &View,
    feeds: &mut Vec<String>,
) -> Result<()> {
    let expected_slot = before
        .cut
        .through
        .checked_add(WIDTH as u64)
        .ok_or("slot overflow")?;
    if after.cut.through != expected_slot {
        return Err("feed window does not cover eight positions".into());
    }
    let Answer::Feed(page) =
        checked(l.read(0, Read::Follow(before.clone(), after.clone(), WIDTH)))?
    else {
        return Err("missing feed page".into());
    };
    if page.view != *after || page.next.is_some() || page.query.is_some() {
        return Err("broken feed page".into());
    }
    if page.items.len() > WIDTH
        || page.items.iter().any(|item| {
            item.branch != 0
                || item.position <= before.cut.through
                || item.position > after.cut.through
        })
    {
        return Err("feed position out of bounds".into());
    }
    let raw = encode(&json!(page.items))?;
    feeds.push(sha(&raw));
    Ok(())
}

fn append_window(series: &mut [Series; 2], calls: Vec<Exchange>) -> Result<()> {
    let mut traces: [Vec<(Packet, Response)>; 2] = [Vec::new(), Vec::new()];
    for e in calls {
        let request: Value =
            serde_json::from_str(&e.request).map_err(|err| format!("packet json: {err}"))?;
        let member = request["member"].as_u64().ok_or("missing packet member")?;
        if member == 2 {
            continue;
        }
        if member > 1 {
            return Err("unexpected packet member".into());
        }
        let reply = e.response.ok_or("missing packet response")?;
        let answer: Value =
            serde_json::from_str(&reply).map_err(|err| format!("reply json: {err}"))?;
        if answer["member"].as_u64() != Some(member) {
            return Err("mismatched responder".into());
        }
        let packet: Packet =
            serde_json::from_str(&e.request).map_err(|err| format!("packet: {err}"))?;
        let response: Response =
            serde_json::from_str(&reply).map_err(|err| format!("response: {err}"))?;
        traces[member as usize].push((packet, response));
    }
    for (member, trace) in traces.iter().enumerate() {
        if trace.is_empty() {
            return Err("missing responder trace".into());
        }
        checked(series[member].append(member as u8, trace))?;
    }
    Ok(())
}

fn observe_points(
    l: &Leader<&Link>,
    tuples: &mut Vec<(u64, u8, Select, Option<Document>)>,
) -> Result<()> {
    let latest = view(l, 0, 0, None)?;
    let through = latest.cut.through;
    for key in KEYS {
        for select in [Select::Latest, Select::Effective(1), Select::Effective(14)] {
            let Answer::Point(point) =
                checked(l.read(0, Read::Point(latest.clone(), key, select)))?
            else {
                return Err("missing point answer".into());
            };
            if point.view != latest || point.key != key || point.select != select {
                return Err("wrong point answer".into());
            }
            tuples.push((through, key, select, point.document));
        }
    }
    Ok(())
}

pub(super) fn generate(dir: &Path, shape: Shape) -> Result<(Series, Source)> {
    build(dir, shape, value::COHORTS, None)
}

pub(crate) fn irregular(dir: &Path, dense: bool) -> Result<(Series, Source)> {
    build(dir, Shape::Guarded, 8 * value::COHORTS, Some(dense))
}

fn build(
    dir: &Path,
    shape: Shape,
    cohorts: usize,
    dense: Option<bool>,
) -> Result<(Series, Source)> {
    let started = Instant::now();
    let db = Local::create(dir, [10, 20, 30])?;
    let config = db.config();
    let genesis = db.head().clone();
    drop(db);

    let link = Link::open(dir, config, true, Study::Cut)?;
    let mut l = checked(Leader::elect(config, 2, &link))?;
    if *l.head() != genesis {
        return Err("different genesis head".into());
    }
    let mut series = [
        checked(Series::new(config, 2))?,
        checked(Series::new(config, 2))?,
    ];
    let mut lower = view(&l, 0, 0, None)?;
    let mut feeds = Vec::new();
    let mut tuples = Vec::new();
    let mut all_txs = Vec::new();
    let mut all_decisions = Vec::new();

    for c in 0..cohorts {
        let time = base_time(c);
        let windows = if shape == Shape::Abandon { 1 } else { 3 };
        let mut queued = Vec::new();
        if shape != Shape::Reply {
            for g in 0..windows {
                queued.push(build_group(&l, c, shape, g, time, dense)?);
            }
        }
        for g in 0..windows {
            let group = if shape == Shape::Reply {
                build_group(&l, c, shape, g, time, dense)?
            } else {
                queued.remove(0)
            };
            link.take()?;
            let before = view(&l, 0, 0, None)?;
            if before != lower || before.cut.through != l.head().slot {
                return Err("broken feed link".into());
            }
            link.take()?;
            let candidate = checked(l.prepare_cut(CutMode::InlineSeal, &group))?;
            let batch = checked(l.publish_cut(candidate))?;
            link.drain()?;
            let calls = link.take()?;
            check_batch(shape, g, before.cut.through, config, &batch)?;
            append_window(&mut series, calls)?;
            if series[0].tip() != l.head() || series[1].tip() != l.head() {
                return Err("series tip differs from leader".into());
            }
            let after = view(&l, 0, 0, None)?;
            feed_page(&l, &before, &after, &mut feeds)?;
            lower = after;
            link.take()?;
            all_txs.extend(group.iter().cloned());
            all_decisions.extend(batch.outcomes.iter().copied());
        }
        observe_points(&l, &mut tuples)?;
        link.take()?;
    }

    let head = l.head().clone();
    if series[0].tip() != &head || series[1].tip() != &head {
        return Err("series ended at another head".into());
    }
    let canonical0 = checked(series[0].canonical())?;
    let canonical1 = checked(series[1].canonical())?;
    if canonical0 != canonical1 {
        return Err("responders produced different series".into());
    }
    let source_sha256 = sha(&canonical0);
    let points_sha256 = sha(&encode(&json!(tuples))?);
    let elapsed_ns = ns(started);
    drop(l);
    drop(link);

    let reopen_start = Instant::now();
    let fresh = Link::open(dir, config, false, Study::Late)?;
    let mut again = checked(Leader::elect(config, 3, &fresh))?;
    let reopen_ns = ns(reopen_start);
    if *again.head() != head {
        return Err("changed history on reopen".into());
    }
    let mut retried = Vec::new();
    for chunk in all_txs.chunks(4) {
        let batch = checked(again.certify(Mode::Ordered, chunk))?;
        if batch.outcomes.len() != chunk.len()
            || batch.reused.len() != chunk.len()
            || batch.reused.iter().any(|r| !*r)
        {
            return Err("retry did not reuse all positions".into());
        }
        retried.extend_from_slice(&batch.outcomes);
        if *again.head() != head {
            return Err("retry created new positions".into());
        }
    }
    if retried != all_decisions {
        return Err("retry changed decisions or verdicts".into());
    }
    let retries_sha256 = sha(&encode(&json!(retried))?);
    let source = Source {
        domain: config.domain.0,
        head: head.digest.clone(),
        feeds,
        points_sha256,
        retries_sha256,
        source_sha256,
        elapsed_ns,
        reopen_ns,
    };
    drop(again);
    drop(fresh);
    let [first, _] = series;
    Ok((first, source))
}

#[cfg(test)]
mod tests;
