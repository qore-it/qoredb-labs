use super::{
    Case,
    probes::{self, Trace, Work},
    span,
};
use crate::{
    Result,
    mixed::{self, Transfer},
    ns, queries,
    script::{self, History},
};
use qoredb::quorum::{Failure, Mode, Read};
use qoredb_reference::{
    checked,
    local::{Install, Local, Traffic},
    stream::Subscription,
    view,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

const WAIT: Duration = Duration::from_secs(180);

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Delta {
    pub service: [u64; 3],
    pub wait: [u64; 3],
    pub accept: [u64; 3],
    pub learn: [u64; 3],
    pub bytes: u64,
    pub calls: u64,
}

pub(super) fn delta(a: &Traffic, b: &Traffic) -> Delta {
    let sub = |x: [u64; 3], y: [u64; 3]| std::array::from_fn(|i| y[i] - x[i]);
    Delta {
        service: sub(a.service_ns, b.service_ns),
        wait: sub(a.queue_ns, b.queue_ns),
        accept: sub(a.accept_ns, b.accept_ns),
        learn: sub(a.learn_ns, b.learn_ns),
        calls: b.calls - a.calls,
        bytes: b.request_bytes - a.request_bytes + b.reply_bytes - a.reply_bytes,
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Offer {
    pub id: u64,
    pub due: u64,
    pub sent: u64,
    pub start: u64,
    pub proposal: u64,
    pub ack: u64,
    pub complete: u64,
    pub learner: u64,
    pub bytes: u64,
    pub foreground: Delta,
    pub client: Delta,
    pub trace: Trace,
    pub work: Work,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flush: Option<Flush>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pair: Option<span::Pair>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Flush {
    pub start: u64,
    pub end: u64,
    pub voters: [Install; 2],
}
impl Flush {
    pub fn run(db: &mut Local, clock: Instant) -> Result<Self> {
        let start = ns(clock);
        let voters = db.install_donors()?;
        Ok(Self {
            start,
            end: ns(clock),
            voters,
        })
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Run {
    pub case: Case,
    pub offers: Vec<Offer>,
    pub transfers: Vec<Transfer>,
    pub audits: Vec<Value>,
    pub drain: u64,
    pub promote_ns: u64,
    pub base: u64,
    pub through: u64,
    pub isolated_refused: bool,
}

pub(super) fn execute(
    mut db: Local,
    path: &Path,
    h: &mut History,
    case: Case,
) -> Result<(Local, Run)> {
    let mut worker = db.detach()?;
    fs::remove_dir_all(path.join("0"))
        .and_then(|_| File::open(path)?.sync_all())
        .map_err(|e| e.to_string())?;
    db.isolate(2)?;
    let isolated_refused = db.service().read(0, Read::View(0, None)) == Err(Failure::NoQuorum);
    db.isolate(0)?;
    let base = case.start();
    if !isolated_refused || db.head().slot != base || worker.head()?.slot != 0 {
        return Err("invalid initial membership".into());
    }
    worker.catch_up(base - 24)?;
    if case.arm.pack() {
        worker.group_installs();
    }
    if case.arm.tail() {
        db.defer_donors(true)?;
    }
    let mut sub = Subscription::new(0, view(db.service(), 0, 0, None)?);
    if queries::stream(db.service(), &mut sub)?.0 != h.oracle.feed(sub.view()) {
        return Err("incorrect subscription start".into());
    }
    let mut audit = db.audit()?;
    let n = case.groups;
    let mut offers = Vec::with_capacity(n as usize);
    let progress = Arc::new(AtomicU64::new(base - 24));
    let (send, receive) = mpsc::sync_channel(n as usize);
    let (post, jobs) = mpsc::sync_channel(n as usize + 1);
    let clock = Instant::now();
    let (worker, transfers) = thread::scope(|scope| -> Result<_> {
        let seen = progress.clone();
        let copier = scope.spawn(move || mixed::copy(worker, clock, seen, jobs));
        let sender = scope.spawn(move || mixed::produce(clock, send, n, case.period()));
        let issue = (|| -> Result<()> {
            post.send(base).map_err(|e| e.to_string())?;
            for id in 0..n {
                let (index, sent) = receive.recv_timeout(WAIT).map_err(|e| e.to_string())?;
                if index != id {
                    return Err("lost or reordered offer".into());
                }
                let start = ns(clock);
                let before = db.traffic()?;
                let first = base + case.width() * id + 1;
                let (requests, commands) =
                    script::window(db.service(), &h.oracle, first, case.width())?;
                let (proposal, ack, batch, close) = if case.arm.pair() {
                    let c = span::close(&mut db, case.arm, &requests, clock)?;
                    (c.proposal, c.ack, c.batch.clone(), Some(c))
                } else {
                    let proposal = ns(clock);
                    let batch = checked(db.service_mut().certify(Mode::Ordered, &requests))?;
                    (proposal, ns(clock), batch, None)
                };
                let learner = progress.load(Ordering::Acquire);
                let active = db.traffic()?;
                h.accept_group(commands, &batch)?;
                let through = first + case.width() - 1;
                if db.head().slot != through {
                    return Err("wrong writer progress".into());
                }
                post.send(through).map_err(|e| e.to_string())?;
                audit.publish()?;
                let (trace, work, pair) = if let Some(close) = close {
                    let (intermediate, mut work) =
                        probes::read(db.service(), &h.oracle, &mut sub, 2 * id, Some(through - 4))?;
                    let (trace, end) =
                        probes::read(db.service(), &h.oracle, &mut sub, 2 * id + 1, None)?;
                    work.add(end);
                    (trace, work, Some(close.evidence(intermediate)))
                } else {
                    let (trace, work) = probes::read(db.service(), &h.oracle, &mut sub, id, None)?;
                    (trace, work, None)
                };
                let flush = if case.arm.tail() {
                    Some(Flush::run(&mut db, clock)?)
                } else {
                    None
                };
                let bytes = h.log[first as usize - 1..].iter().map(|r| r.useful()).sum();
                let foreground = delta(&before, &active);
                let client = delta(&active, &db.traffic()?);
                offers.push(Offer {
                    id,
                    due: id * case.period(),
                    sent,
                    start,
                    proposal,
                    ack,
                    learner,
                    trace,
                    work,
                    flush,
                    pair,
                    bytes,
                    foreground,
                    client,
                    complete: ns(clock),
                });
            }
            Ok(())
        })();
        drop(post);
        let emitted = sender.join().map_err(|_| "producer failed")?;
        let transfer = copier.join().map_err(|_| "copy worker failed")?;
        issue?;
        emitted?;
        transfer
    })?;
    let samples = audit.drain(WAIT)?;
    let drain = ns(clock);
    let through = db.head().slot;
    if through != case.end() || worker.head()? != *db.head() {
        return Err("not caught up".into());
    }
    if case.arm.tail() {
        db.defer_donors(false)?;
    }
    let barrier = Instant::now();
    let db = db.promote(worker)?;
    let promote_ns = ns(barrier);
    let audits = samples.iter().map(|s| json!(s)).collect();
    Ok((
        db,
        Run {
            case,
            offers,
            transfers,
            audits,
            drain,
            promote_ns,
            base,
            through,
            isolated_refused,
        },
    ))
}
