use crate::{
    Result, ns,
    script::{self, FIRST, GROUPS, History},
};
use qoredb::quorum::{Failure, Mode, Read};
use qoredb_reference::{
    checked,
    local::{Local, Repair, Sample, Traffic, WindowCost},
};
use serde::Serialize;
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

pub const PERIOD: u64 = 125_000_000;
pub const DEADLINE: u64 = 40_000_000;
const TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Serialize)]
pub struct Load {
    pub offer: u64,
    pub due_ns: u64,
    pub sent_ns: u64,
    pub start_ns: u64,
    pub submit_ns: u64,
    pub ack_ns: u64,
    pub checked_ns: u64,
    pub accepted_bytes: u64,
    pub through: u64,
    pub learner_at_ack: u64,
    pub read_ns: u64,
    pub copy_backlog: u64,
    pub leader_ns: [u64; 3],
}

#[derive(Serialize, serde::Deserialize)]
pub(crate) struct Transfer {
    pub start_ns: u64,
    pub end_ns: u64,
    pub target: u64,
    pub window: WindowCost,
}

#[derive(Serialize)]
pub struct Mixed {
    pub offers: Vec<Load>,
    pub useful: u64,
    pub duration_ns: u64,
    pub drained_ns: u64,
    pub rate_bps: u64,
    pub peak_backlog: u64,
    pub p50_ns: u64,
    pub p99_ns: u64,
    pub timely: u64,
    pub screen: bool,
    pub overlapped_groups: usize,
    pub isolated_refused: bool,
    pub copied: u64,
    pub repair_bytes: u64,
    pub network: Traffic,
    pub audit: Vec<Sample>,
    pub switch_ns: u64,
    transfers: Vec<Transfer>,
}

pub(crate) fn copy(
    mut worker: Repair,
    clock: Instant,
    progress: Arc<AtomicU64>,
    jobs: mpsc::Receiver<u64>,
) -> Result<(Repair, Vec<Transfer>)> {
    let mut measured = vec![];
    for target in jobs {
        while worker.head()?.slot < target {
            let start_ns = ns(clock);
            if !worker.step(target)? {
                return Err("missing repair window".into());
            }
            let window = worker.history().last().cloned().ok_or("missing transfer")?;
            let end_ns = ns(clock);
            if window.before != progress.swap(window.through.slot, Ordering::AcqRel) {
                return Err("repair gap or duplicate".into());
            }
            measured.push(Transfer {
                start_ns,
                end_ns,
                target,
                window,
            });
        }
    }
    Ok((worker, measured))
}

pub(crate) fn produce(
    clock: Instant,
    sender: mpsc::SyncSender<(u64, u64)>,
    groups: u64,
    period: u64,
) -> Result<()> {
    for id in 0..groups {
        let when = clock + Duration::from_nanos(period * id);
        while let Some(left) = when.checked_duration_since(Instant::now()) {
            thread::park_timeout(left);
        }
        sender
            .try_send((id, ns(clock)))
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn rates(offers: &[Load]) -> (u64, u64, u64) {
    let mut values: Vec<_> = offers.iter().map(|s| s.ack_ns - s.due_ns).collect();
    values.sort_unstable();
    let pct = |p: usize| values[(p * values.len()).div_ceil(100) - 1];
    (
        pct(50),
        pct(99),
        values.iter().filter(|&&t| t <= DEADLINE).count() as u64,
    )
}

pub fn execute(
    mut local: Local,
    root: &Path,
    history: &mut History,
    mut read: impl FnMut(&Local, &History, u64) -> Result<u64>,
) -> Result<(Local, Mixed)> {
    let repair = local.detach()?;
    fs::remove_dir_all(root.join("0")).map_err(|e| e.to_string())?;
    File::open(root)
        .and_then(|f| f.sync_all())
        .map_err(|e| e.to_string())?;
    local.isolate(2)?;
    let refused = local.service().read(0, Read::View(0, None)) == Err(Failure::NoQuorum);
    local.isolate(0)?;
    if !refused || repair.head()?.slot != 0 || local.head().slot != FIRST - 1 {
        return Err("unexpected starting coverage".into());
    }
    let mut audit = local.audit()?;
    let progress = Arc::new(AtomicU64::new(0));
    let (due, receive) = mpsc::sync_channel(GROUPS as usize);
    let (post, jobs) = mpsc::sync_channel(GROUPS as usize + 1);
    let mut offers = vec![];
    let clock = Instant::now();
    let (repair, transfers) = thread::scope(|scope| -> Result<_> {
        let counter = progress.clone();
        let transfer = scope.spawn(move || copy(repair, clock, counter, jobs));
        let send = scope.spawn(move || produce(clock, due, GROUPS, PERIOD));
        let issue = (|| -> Result<()> {
            post.send(FIRST - 1).map_err(|e| e.to_string())?;
            for i in 0..GROUPS {
                let (offer, sent_ns) = receive.recv_timeout(TIMEOUT).map_err(|e| e.to_string())?;
                if offer != i {
                    return Err("missing scheduled input".into());
                }
                let start_ns = ns(clock);
                let before = local.traffic()?;
                let first = FIRST + 4 * i;
                let (tx, group) = script::prepare(local.service(), &history.oracle, first)?;
                let submit_ns = ns(clock);
                let batch = checked(local.service_mut().certify(Mode::Ordered, &tx))?;
                let ack_ns = ns(clock);
                let after = local.traffic()?;
                let learner_at_ack = progress.load(Ordering::Acquire);
                history.accept_group(group, &batch)?;
                let through = local.head().slot;
                if through != first + 3 || learner_at_ack > through {
                    return Err("mixed cut mismatch".into());
                }
                post.send(through).map_err(|e| e.to_string())?;
                audit.publish()?;
                let read_ns = read(&local, history, i)?;
                let accepted_bytes = history.log[(first - 1) as usize..]
                    .iter()
                    .map(|x| x.useful())
                    .sum();
                offers.push(Load {
                    offer,
                    due_ns: i * PERIOD,
                    sent_ns,
                    start_ns,
                    submit_ns,
                    ack_ns,
                    checked_ns: ns(clock),
                    learner_at_ack,
                    through,
                    copy_backlog: through - learner_at_ack,
                    read_ns,
                    accepted_bytes,
                    leader_ns: std::array::from_fn(|k| after.service_ns[k] - before.service_ns[k]),
                });
            }
            Ok(())
        })();
        drop(post);
        let sent = send.join().map_err(|_| "arrival producer failed")?;
        let copied = transfer.join().map_err(|_| "repair worker failed")?;
        issue?;
        sent?;
        copied
    })?;
    let audit = audit.drain(TIMEOUT)?;
    let drained_ns = ns(clock);
    let target = local.head().clone();
    if repair.head()? != target || offers.len() != GROUPS as usize {
        return Err("incomplete online replacement".into());
    }
    let copied = progress.load(Ordering::Acquire);
    let overlapped_groups = offers
        .iter()
        .filter(|offer| {
            transfers
                .iter()
                .any(|copy| offer.start_ns < copy.end_ns && copy.start_ns < offer.ack_ns)
        })
        .count();
    let duration_ns = offers
        .last()
        .ok_or("no offers")?
        .ack_ns
        .max(GROUPS * PERIOD);
    let (p50_ns, p99_ns, timely) = rates(&offers);
    let useful = offers.iter().map(|v| v.accepted_bytes).sum::<u64>();
    let peak_backlog = offers
        .iter()
        .map(|v| v.copy_backlog)
        .max()
        .unwrap()
        .max(FIRST - 1);
    let repair_bytes = transfers.iter().map(|t| t.window.bytes).sum();
    let start = Instant::now();
    let local = local.promote(repair)?;
    let switch_ns = ns(start);
    let network = local.traffic()?;
    let report = Mixed {
        offers,
        useful,
        duration_ns,
        drained_ns,
        rate_bps: useful * 1_000_000_000 / duration_ns,
        peak_backlog,
        p50_ns,
        p99_ns,
        timely,
        screen: timely == GROUPS && drained_ns <= PERIOD * GROUPS,
        overlapped_groups,
        isolated_refused: refused,
        copied,
        repair_bytes,
        network,
        audit,
        switch_ns,
        transfers,
    };
    Ok((local, report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::queries::{self, Pinned};

    #[test]
    fn pinned_service_survives_member_loss_and_active_install() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("authority");
        let mut local = Local::create(&root, [10, 20, 30]).unwrap();
        let previous = local.config();
        let mut h = History::new(previous.domain);
        for s in 1..=8 {
            h.direct(local.service_mut(), s).unwrap();
        }
        let pin = Pinned::start(temp.path(), local.service()).unwrap();
        for s in 9..=10 {
            h.direct(local.service_mut(), s).unwrap();
        }
        for s in [11, 15] {
            script::group(&mut h, local.service_mut(), s).unwrap();
        }
        for s in 19..=24 {
            h.direct(local.service_mut(), s).unwrap();
        }
        let (mut next, measured) = execute(local, &root, &mut h, |db, h, _| {
            let v = qoredb_reference::view(db.service(), 0, 0, None)?;
            let q = queries::query(qoredb::handoff::branches::Select::Latest, Some("red"));
            assert_eq!(
                queries::native(db.service(), &v, &q, None)?.0,
                h.oracle.page(&v, &q)
            );
            Ok(0)
        })
        .unwrap();
        assert_eq!(measured.copied, 72);
        assert_eq!(next.config().generation, 2);
        next.isolate(2).unwrap();
        h.direct(next.service_mut(), 73).unwrap();
        let stream = Pinned::resume(temp.path(), next.service(), &h, &pin).unwrap();
        assert!(stream.following > 0);
        queries::audit(next.service(), &h, 1, 73).unwrap();
    }
}
