//! Bound both the decision count and bytes in an externally selected suffix.
mod exits;
mod tests;
mod window;

pub(super) use super::super::super::archive::Image;
use super::super::super::{
    LIMIT, Reply,
    archive::{Gate, MAX, prepare},
    compare_replies, provision, put,
};
use super::selection::Seal;
use super::{
    BAD, CACHE, COUNT, LANE, Mode, Overlay, PERIOD, Phases, Report, Result, Rotation, Selection,
    Store, Tip, Trace, Value, digest, ensure, fs, json, mpsc, scratch, study, thread, verify,
};
use crate::Cut;
use std::{
    path::Path,
    time::{Duration, Instant},
};
pub(super) use window::{Boundary, Publisher, Window};

const PLAN: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/research/basin-protocol.md"
));

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Variant {
    Fairway,
    Single,
    Pair,
    One,
    Four,
    Serial,
    Twin,
}

impl Variant {
    pub fn cohorts(self) -> bool {
        matches!(self, Self::One | Self::Four) || self.catamaran()
    }

    pub fn catamaran(self) -> bool {
        matches!(self, Self::Serial | Self::Twin)
    }
}

const ORDER: [Variant; 6] = [
    Variant::Fairway,
    Variant::Single,
    Variant::Pair,
    Variant::Pair,
    Variant::Single,
    Variant::Fairway,
];

fn width(variant: Variant, first: u64) -> u64 {
    if variant.cohorts() {
        match first % 8 {
            1 => 4,
            6 => 2,
            _ => 1,
        }
    } else if variant == Variant::Pair && matches!(first % 8, 1 | 3 | 6) {
        2
    } else {
        1
    }
}

fn room(issued: u64, applied: u64, width: u64) -> Result<u64> {
    let debt = issued.checked_sub(applied).ok_or(BAD)?;
    ensure(
        matches!(width, 1 | 2 | 4) && debt <= LIMIT - width,
        crate::Error::Limit("Basin backpressure"),
    )?;
    Ok(debt + width)
}

pub(super) fn run(
    variant: Variant,
    db: &mut Store,
    old: Cut,
    offers: super::Offers<'_>,
    gate: &mut Gate,
    dir: &Path,
    mut observer: Option<&mut super::crosswind::Observer>,
) -> Result<Trace> {
    let count = offers.count;
    let r = offers.rotation.ok_or(BAD)?;
    let (split, closed) = r.split.take().ok_or(BAD)?;
    ensure(
        count.is_multiple_of(16) && split == count / 2 && gate.tip.n == 0,
        BAD,
    )?;
    let mut index = Overlay::new(&dir.join("prefix"), gate.tip.clone())?;
    let mut source = (variant == Variant::Twin)
        .then(|| Overlay::new(&dir.join("source"), gate.tip.clone()))
        .transpose()?;
    thread::scope(|scope| {
        let (send, rx) = mpsc::sync_channel::<Image>(LIMIT as usize);
        let (progress, completed) = mpsc::sync_channel(LIMIT as usize);
        let worker = scope.spawn(move || -> Result<Vec<(Instant, Duration)>> {
            let mut applied = vec![];
            while let Ok(image) = rx.recv() {
                let begin = Instant::now();
                let first = image.tip.n;
                let count_here = width(variant, first).min(count - 1 - first);
                let (last, credits) = if variant.catamaran() {
                    let mut group = vec![image];
                    for _ in 1..count_here {
                        group.push(rx.recv_timeout(Duration::from_secs(30)).map_err(|_| BAD)?);
                    }
                    if let Some(local) = &mut source {
                        local.apply_group(&group)?;
                    }
                    index.apply_group(&group)?;
                    (group.pop().ok_or(BAD)?.tip, count_here)
                } else {
                    index.apply_image(&image.body, &image.tip, false)?;
                    (image.tip, 1)
                };
                if last.n == split {
                    index = Overlay::new(dir, last.clone())?;
                    closed.send(last.clone()).map_err(|_| BAD)?;
                }
                let end = Instant::now();
                applied.push((end, end - begin));
                for _ in 1..credits {
                    applied.push((end, Duration::ZERO));
                }
                progress.send(last.n).map_err(|_| BAD)?;
            }
            Ok(applied)
        });
        let mut groups = vec![];
        let mut peak = 0;
        let mut folded = 0;
        let origin = Instant::now();
        if let Some(start) = offers.start {
            start.send(origin).map_err(|_| BAD)?;
        }
        if let Some(host) = observer.as_mut() {
            host.begin(origin)?;
        }
        while gate.tip.n < count {
            let n = gate.tip.n;
            let size = width(variant, n + 1);
            let due = origin + PERIOD * (n + size - 1) as u32;
            if let Some(audit) = observer.as_mut().and_then(|o| o.audit.as_mut()) {
                audit.before(due)?;
            }
            thread::sleep(due.saturating_duration_since(Instant::now()));
            let start = Instant::now();
            folded = completed.try_iter().last().unwrap_or(folded);
            if n + size > folded + LIMIT {
                let wait = Instant::now();
                while n + size > folded + LIMIT {
                    folded = completed
                        .recv_timeout(Duration::from_secs(30))
                        .map_err(|_| BAD)?;
                }
                r.wait += wait.elapsed();
                r.blocked += size;
            }
            peak = peak.max(room(n, folded, size)?);
            let mut images = Vec::with_capacity(size as usize);
            let mut pending = Vec::with_capacity(size as usize);
            let mut bill = Phases::default();
            let mut tip = gate.tip.clone();
            if size == 4 {
                let host = observer.as_mut().ok_or(BAD)?;
                (images, pending, bill) = host.group(db, &tip, origin)?;
                tip = images.last().ok_or(BAD)?.tip.clone();
                gate.bytes += images.iter().map(|i| i.body.len() as u64).sum::<u64>();
            } else {
                for _ in 0..size {
                    let (image, reply, cost) = prepare(db, old, count, &tip, &gate.replies)?;
                    if let Some(host) = observer.as_mut() {
                        host.record(cost.source_start.ok_or(BAD)?, cost.ordinary);
                    }
                    bill.ordinary += cost.ordinary;
                    bill.capture += cost.capture;
                    gate.bytes += image.body.len() as u64;
                    tip = image.tip.clone();
                    images.push(image);
                    pending.push(reply);
                }
            }
            ensure(
                images.len() as u64 == size && pending.len() == images.len(),
                BAD,
            )?;
            let publication = Instant::now();
            r.advance(&tip, folded, &images, &mut bill)?;
            bill.publish = publication.elapsed();
            let calls = if variant == Variant::Twin {
                (2, 0)
            } else {
                (1, 1)
            };
            ensure((bill.file_calls, bill.dir_calls) == calls, BAD)?;
            gate.tip = tip;
            gate.replies.extend(pending);
            let replied = Instant::now();
            groups.push((size as usize, start, replied, bill));
            if let Some(audit) = observer.as_mut().and_then(|o| o.audit.as_mut()) {
                for reply in &gate.replies[n as usize..] {
                    if let Reply::Decision(_, _, outcome) = reply
                        && let Some(seq) = outcome.sequence
                    {
                        audit.committed(seq, replied)?;
                    }
                }
            }
            // The publisher compared every byte against the new file first.
            for image in images {
                if image.tip.n <= count - 2 {
                    send.send(image).map_err(|_| BAD)?;
                }
            }
        }
        drop(send);
        if let Some(audit) = observer.and_then(|o| o.audit.as_mut()) {
            audit.drain()?;
        }
        let applied = worker.join().unwrap()?;
        ensure(applied.len() as u64 == count - 2 && peak <= LIMIT, BAD)?;
        let expected = if variant.cohorts() {
            count / 2
        } else if variant == Variant::Pair {
            count / 8 * 5
        } else {
            count
        };
        ensure(groups.len() as u64 == expected, BAD)?;
        Ok(Trace::slots(groups, applied, peak, origin))
    })
}

pub(super) fn costs(row: &mut Value, variant: Variant, r: &Rotation, count: u64) {
    let pairs = match variant {
        Variant::Pair => count / 8 * 3,
        v if v.cohorts() => count / 8,
        _ => 0,
    };
    let joined = if variant.cohorts() { count / 2 } else { pairs };
    row["variant"] = json!(format!("{variant:?}"));
    row["pairs"] = json!(pairs);
    row["publications"] = json!(count - joined);
    row["formation_us"] = json!((PERIOD * joined as u32).as_micros());
    row["copied_forward_bytes"] = json!(r.window.as_ref().map_or(0, |w| w.carried));
    row["prior_read_bytes"] = json!(r.window.as_ref().map_or(0, |w| w.prior_bytes));
    row["max_records"] = json!(r.window.as_ref().map_or(0, |w| w.peak));
}

fn arm(root: &Path, index: usize, variant: Variant, plan: &str) -> Result<Value> {
    let base = if index == 0 {
        study::base(root)?
    } else {
        let prev = scratch::load(root, &format!("basin-{}.json", index - 1));
        let expected: Report =
            serde_json::from_value(scratch::load(root, "base.json")).map_err(|_| BAD)?;
        ensure(
            prev["index"] == index - 1
                && prev["protocol"] == plan
                && prev["base"] == expected.sha256
                && prev["variant"] == format!("{:?}", ORDER[index - 1]),
            BAD,
        )?;
        ensure(
            verify(&root.join("protected"), Default::default())? == expected,
            BAD,
        )?;
        expected
    };
    ensure(base.store.events == 100_000, BAD)?;
    let dir = root.join(format!("basin-{index}"));
    let mut row = super::exercise_as(Mode::Paced, root, &dir, &base, COUNT, variant)?;
    ensure(
        row["head"] == 26_536 && row["events"] == 103_072 && row["logical"] == 100_000_849_208_u64,
        BAD,
    )?;
    ensure(
        row["acked"] == 26_535 && row["pending"] == 26_536 && row["replayed"] == 2,
        BAD,
    )?;
    row["index"] = json!(index);
    row["protocol"] = json!(plan);
    row["base"] = json!(base.sha256);
    row["scratch"] = json!(scratch::check_space(root));
    ensure(row.to_string().len() < 8190, BAD)?;
    Ok(row)
}

#[test]
#[ignore = "requires a fresh completed release-only 100 GB load and checked failure controls"]
fn panel() -> Result<()> {
    let root = scratch::directory();
    let index: usize = std::env::var("QOREDB_BASIN_ARM").unwrap().parse().unwrap();
    let variant = *ORDER.get(index).ok_or(BAD)?;
    let plan = digest(PLAN);
    scratch::record(
        &root,
        &format!("started-{index}.json"),
        &json!({
            "index":index,"mode":"Paced","variant":format!("{variant:?}"),"protocol":plan,
        }),
    );
    let mut row = arm(&root, index, variant, &plan).inspect_err(|error| {
        scratch::record(
            &root,
            &format!("failed-{index}.json"),
            &json!({
                "index":index,"error":error.to_string()
            }),
        );
    })?;
    scratch::record(&root, &format!("basin-{index}.json"), &row);
    row.as_object_mut().ok_or(BAD)?.remove("base");
    println!("\nBasin detail: {row}");
    Ok(())
}
