use super::super::scratch;
use super::archive::{Gate, Overlay, Tip};
use super::*;
use crate::backup::restore;
use std::fs;
use std::sync::{
    atomic::{AtomicU64, Ordering},
    mpsc,
};
use std::thread;
use std::time::{Duration, Instant};

const N: u64 = 512;
const PERIOD: Duration = Duration::from_millis(16);

struct Clock {
    due: Instant,
    issued: Instant,
    replied: Instant,
}

fn p99(mut values: Vec<u128>) -> u128 {
    values.sort_unstable();
    values[(99 * values.len()).div_ceil(100) - 1]
}

fn schedule(
    db: &mut Store,
    old: Cut,
    limit: u64,
    gate: &mut Gate,
    index: Overlay,
    transfer: Instant,
) -> Result<serde_json::Value> {
    let applied = AtomicU64::new(0);
    thread::scope(|scope| {
        let (out, rx) = mpsc::sync_channel::<Tip>(LIMIT as usize);
        let queue = gate.queue.clone();
        let counter = &applied;
        let worker = scope.spawn(move || -> Result<Vec<Instant>> {
            let mut history = vec![];
            let mut index = index;
            for tip in rx {
                index.fold(&queue, &tip, false)?;
                counter.store(tip.n, Ordering::Release);
                history.push(Instant::now());
            }
            Ok(history)
        });
        let start = Instant::now();
        let end = start + PERIOD * limit as u32;
        let mut clocks = Vec::new();
        let mut peak = 0;
        for i in 0..limit {
            let due = start + PERIOD * i as u32;
            thread::sleep(due.saturating_duration_since(Instant::now()));
            let issued = Instant::now();
            let folded = applied.load(Ordering::Acquire);
            let tip = gate.submit(db, old, limit, folded)?;
            let replied = Instant::now();
            peak = peak.max(tip.n - folded);
            clocks.push(Clock {
                due,
                issued,
                replied,
            });
            // Leave two protected, not yet indexed, at the loss boundary.
            if i + 2 < limit {
                out.send(tip).map_err(|_| BAD)?;
            }
        }
        drop(out);
        let done = worker.join().unwrap()?;
        let replies = clocks.iter().filter(|c| c.replied <= end).count();
        let folded = done.iter().filter(|t| **t <= end).count();
        let during = done
            .iter()
            .filter(|t| **t < clocks.last().unwrap().issued)
            .count();
        let overlap_end = clocks.last().unwrap().replied;
        ensure(done.len() as u64 == limit - 2 && peak <= LIMIT, BAD)?;
        Ok(json!({
            "offered":limit,"issued":clocks.iter().filter(|c|c.issued<=end).count(),
            "replied":replies,"applied":folded,"late_replies":limit-replies as u64,
            "applied_after_window":done.len()-folded,"debt_high_bound":peak,
            "applied_before_last_issue":during,"total_applied":done.len(),
            "schedule_to_reply_p99_us":p99(clocks.iter().map(|c|(c.replied-c.due).as_micros()).collect()),
            "issue_to_reply_p99_us":p99(clocks.iter().map(|c|(c.replied-c.issued).as_micros()).collect()),
            "max_issue_lateness_us":clocks.iter().map(|c|(c.issued-c.due).as_micros()).max(),
            "next_offer_overlaps":clocks.windows(2).filter(|pair|pair[0].replied>pair[1].due).count(),
            "span_us":(overlap_end-start).as_micros(),
            "reply_times":clocks.iter().map(|c|c.replied.duration_since(transfer).as_micros()).collect::<Vec<_>>()
        }))
    })
}

pub(super) fn exercise(root: &Path, base: &Report, limit: u64) -> Result<serde_json::Value> {
    let source = root.join("source");
    let package = root.join("protected");
    let private = root.join("incoming");
    let mut db = Store::open(&source, CACHE)?;
    ensure(db.info()? == base.store, BAD)?;
    let old = db.pin(Some(base.store.head - 1))?;
    let mut gate = Gate::new(root, &base.sha256)?;
    let index = Overlay::new(root, gate.tip.clone())?;
    let (mut times, duration, overlap) = thread::scope(|scope| -> Result<_> {
        let (tx, rx) = mpsc::channel();
        let (input, target) = (&package, &private);
        let transfer = scope.spawn(move || -> Result<_> {
            let began = Instant::now();
            tx.send(began).map_err(|_| BAD)?;
            let copy = restore(input, target, BackupOptions::default())?;
            let finish = Instant::now();
            ensure(copy == *base, BAD)?;
            Ok(finish)
        });
        let began = rx.recv_timeout(Duration::from_secs(20)).map_err(|_| BAD)?;
        let mut times = schedule(&mut db, old, limit, &mut gate, index, began)?;
        let duration = (transfer.join().unwrap()? - began).as_micros();
        let overlap = times["reply_times"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|v| u128::from(v.as_u64().unwrap()) < duration)
            .count();
        times.as_object_mut().unwrap().remove("reply_times");
        Ok((times, duration, overlap))
    })?;
    let finished = db.info()?;
    let status = db.subscriber(LANE)?.status()?;
    // Preserve the last acknowledged boundary independently for the loss test.
    // This is outside the reply measurement, not a second hardware witness.
    let receipt = serde_json::to_value(&gate.tip).unwrap();
    scratch::record(root, "held.json", &receipt);
    drop(db);
    let mut details = json!({
        "base_bytes":base.physical_bytes,"journal_bytes":gate.bytes,"max_record":gate.peak_bytes,
        "witness_bytes":gate.witness_bytes,"protected":gate.tip.n,
        "source_bytes":source.join(crate::STORE_FILE).metadata()?.len(),
        "overlay_bytes":root.join("overlay").metadata()?.len()
    });
    times["transfer_us"] = json!(duration);
    times["during_transfer"] = json!(overlap);
    details["clock"] = times;
    // Only the generated source has been lost. No recovery reads from it.
    ensure(
        source.join(crate::STORE_FILE).is_file() && gate.tip.n == limit,
        BAD,
    )?;
    fs::remove_dir_all(&source)?;
    let retained: Tip = serde_json::from_value(scratch::load(root, "held.json")).unwrap();
    let (index, replayed) = Overlay::recover(root, &base.sha256, &retained)?;
    ensure(replayed == 2, BAD)?;
    let count = index.materialize(&private)?;
    details["overlay_rows"] = json!(count);
    details["replayed"] = json!(replayed);
    let mut recovered = Store::open(&private, CACHE)?;
    ensure(
        recovered.info()? == finished && recovered.subscriber(LANE)?.status()? == status,
        BAD,
    )?;
    compare_replies(&mut recovered, base.store, &gate.replies)?;
    let cut = recovered.pin(None)?;
    let audit = recovered.audit_page(
        cut,
        base.store.head,
        PageLimits {
            rows: 256,
            ..Default::default()
        },
    )?;
    ensure(
        audit.next.is_none() && audit.events as u64 == finished.events - base.store.events,
        BAD,
    )?;
    drop(recovered);
    details["head"] = json!(finished.head);
    details["events"] = json!(finished.events);
    details["retained"] = json!(finished.logical_payload_bytes);
    details["consumer"] = json!(status.acknowledged);
    details["pending"] = json!(status.pending_through);
    Ok(details)
}

#[test]
#[ignore = "new 100 GB release fixture with only the load stages completed"]
fn copy_under_load() -> Result<()> {
    let root = scratch::directory();
    let prefix = scratch::load(&root, &format!("prefix-{}.json", scratch::COUNT));
    let info: StoreInfo = serde_json::from_value(prefix).unwrap();
    assert_eq!(info.logical_payload_bytes, scratch::BYTES);
    assert_eq!(info.head, scratch::COUNT);
    assert_eq!(info.events, scratch::COUNT * 4);
    assert_eq!(
        json!(info.store_id),
        scratch::load(&root, "genesis.json")["store_id"]
    );
    let base = provision(&root, info)?;
    let before = scratch::check_space(&root);
    let mut details = exercise(&root, &base, N)?;
    let after = scratch::check_space(&root);
    details["before"] = json!(before);
    details["after"] = json!(after);
    details["protocol"] = json!(digest(PLAN));
    let clock = &details["clock"];
    let met = clock["applied_before_last_issue"].as_u64().unwrap() >= 16
        && clock["during_transfer"].as_u64().unwrap() > LIMIT
        && clock["replied"] == N
        && clock["issued"] == N
        && clock["applied"] == N - 2;
    details["window_met"] = json!(met);
    details["store_id"] = json!(info.store_id);
    scratch::record(&root, "mooring.json", &details);
    details.as_object_mut().unwrap().remove("store_id");
    println!("\nMooring detail: {details}");
    Ok(())
}
