//! Run admission, crash and eager-control checks on identical generated source bytes.
mod fixture;

use super::{Host, Local, Peer, Result, Run, Selection, check, ensure, invalid, model};
use crate::bench_server::protocol::Maintenance;
use crate::check_store::maintenance::{Observation, ROWS, Work};
use fixture::Fixture;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    path::Path,
    time::{Duration, Instant},
};

pub(in crate::check_store) const MAINTENANCE_CHECKS: &[&str] = &[
    "index.auto_admission",
    "index.auto_trigger",
    "index.online_writes",
    "index.auto_resume",
    "search.auto_equivalence",
    "index.eager_control",
    "audit.auto_recovery",
];

#[derive(Deserialize)]
struct Status {
    store_id: [u8; 16],
    head: u64,
    options: Maintenance,
    text: Option<Text>,
    time: Value,
    text_pending: bool,
    time_pending: bool,
    selective_scans: u64,
    selective_scan_bytes: u64,
    text_batches: u64,
    time_batches: u64,
    text_transactions: u64,
    time_transactions: u64,
    decoded_bytes: u64,
    max_batch_transactions: u64,
    max_batch_bytes: u64,
    prepare_us: u64,
    writer_us: u64,
    max_writer_us: u64,
}

#[derive(Deserialize, PartialEq, Eq)]
struct Text {
    through: u64,
    head: u64,
    complete: bool,
    versions: u64,
    postings: u64,
    buckets: u64,
}

impl Status {
    fn work(&self) -> Work {
        Work {
            transactions: self.text_transactions,
            batches: self.text_batches,
            decoded_bytes: self.decoded_bytes,
            max_batch_bytes: self.max_batch_bytes,
            max_batch_transactions: self.max_batch_transactions,
            prepare_us: self.prepare_us,
            writer_us: self.writer_us,
            max_writer_us: self.max_writer_us,
        }
    }

    fn index(&self) -> Result<&Text> {
        self.text
            .as_ref()
            .ok_or_else(|| invalid("text index not installed"))
    }
}

fn status(peer: &mut Peer, f: &Fixture, policy: &Maintenance, head: u64) -> Result<Status> {
    let s: Status = serde_json::from_value(peer.rpc(json!({"op":"maintenance"}))?)?;
    let timed = f
        .view
        .plan
        .commits
        .iter()
        .take(head as usize)
        .flat_map(|c| &c.mutations)
        .filter(|m| m.event_time.is_some())
        .count();
    ensure(
        s.options == *policy
            && s.head == head
            && s.store_id == f.view.store
            && s.time_batches == 0
            && s.time_transactions == 0
            && !s.time_pending
            && s.time == json!({"head":head,"through":head,"complete":true,"timed":timed}),
        "maintenance changed the head or reprocessed complete event-time coverage",
    )?;
    if let Some(t) = &s.text {
        let count = f
            .view
            .plan
            .commits
            .iter()
            .take(t.through as usize)
            .map(|c| c.mutations.len() as u64)
            .sum::<u64>();
        ensure(
            t.through <= head
                && t.head == head
                && t.complete == (t.through == head)
                && t.complete != s.text_pending
                && t.versions == count
                && t.buckets <= t.postings,
            "incorrect text coverage or pending flag",
        )?;
    }
    Ok(s)
}

fn wait_for(
    peer: &mut Peer,
    f: &Fixture,
    policy: &Maintenance,
    head: u64,
    target: u64,
) -> Result<Status> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut last = 0;
    loop {
        let s = status(peer, f, policy, head)?;
        let through = s.text.as_ref().map_or(0, |t| t.through);
        ensure(
            through >= last && through <= target,
            "index skipped or rewound a bounded checkpoint",
        )?;
        if through == target {
            return Ok(s);
        }
        ensure(
            s.text_pending && Instant::now() < end,
            "online maintenance did not reach its target",
        )?;
        last = through;
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn policy(mode: &str, interval_ms: u64) -> Maintenance {
    Maintenance {
        mode: mode.into(),
        rows: ROWS as usize,
        interval_ms,
    }
}

fn admission(f: &Fixture, peer: &mut Peer, options: &Maintenance) -> Result<Value> {
    let cut = f.view.cut(f.initial);
    let dense = peer.rpc(json!({"op":"search","cut":cut,"text":"qzdense","options":{"rows":1}}))?;
    ensure(
        dense["total_hits"].as_u64().is_some_and(|n| n >= 20) && dense["path"] == "scan",
        "missing dense control",
    )?;
    f.search(peer, f.initial, Selection::EventTime(700), "scan", false)?;
    let scan = f.search(peer, f.initial, Selection::Latest, "scan", true)?;
    let idle = status(peer, f, options, f.initial)?;
    ensure(
        idle.selective_scans == 0
            && idle.selective_scan_bytes == 0
            && idle.text.is_none()
            && !idle.text_pending
            && idle.decoded_bytes == 0
            && idle.text_batches == 0,
        "automatic build triggered on ineligible traffic",
    )?;
    let first = peer.rpc(json!({"op":"search","cut":cut,"text":f.sparse,"options":{"rows":1}}))?;
    ensure(
        first["path"] == "scan"
            && first["items"] == json!([scan["items"][0]])
            && first["next"].is_string(),
        "initial scan page not resumable",
    )?;
    let second = peer
        .rpc(json!({"op":"search","cut":cut,"text":f.sparse,"options":{"after":first["next"]}}))?;
    ensure(
        second["items"] == json!([scan["items"][1]]) && second.get("next") == Some(&Value::Null),
        "scan continuation differed from oracle",
    )?;
    f.search(peer, f.initial, Selection::Latest, "scan", false)?;
    let idle = status(peer, f, options, f.initial)?;
    ensure(
        idle.selective_scans == 2
            && idle.text.is_none()
            && !idle.text_pending
            && idle.text_batches == 0,
        "automatic build triggered too early or counted a continuation",
    )?;
    Ok(first["next"].clone())
}

fn verify_ready(
    f: &mut Fixture,
    peer: &mut Peer,
    options: &Maintenance,
    cursor: &Value,
) -> Result<(u64, u64)> {
    let n = f.initial;
    let scan = f.search(peer, n, Selection::Latest, "scan", true)?;
    let indexed = f.search(peer, n, Selection::Latest, "index", false)?;
    let continuation = peer.rpc(
        json!({"op":"search","cut":f.view.cut(n),"text":f.sparse,"options":{"after":cursor}}),
    )?;
    ensure(
        continuation["path"] == "index"
            && continuation["items"] == json!([scan["items"][1]])
            && continuation.get("next") == Some(&Value::Null),
        "pre-build cursor changed across restart or path switch",
    )?;
    for selection in [Selection::Latest, Selection::Oldest, Selection::All] {
        f.search(peer, n + 1, selection, "index", false)?;
    }
    f.search(peer, n + 1, Selection::EventTime(700), "scan", false)?;
    let finished = status(peer, f, options, n + 1)?;
    f.after(peer)?;
    let updated = status(peer, f, options, n + 2)?;
    ensure(
        updated.index()?.complete && updated.work() == finished.work(),
        "synchronous index maintenance left debt",
    )?;
    f.search(peer, n + 2, Selection::Latest, "index", false)?;
    f.search(peer, n + 2, Selection::Latest, "scan", true)?;
    let bytes = |v: &Value| {
        v["decoded_bytes"]
            .as_u64()
            .ok_or_else(|| invalid("missing search work"))
    };
    let pair = (bytes(&scan)?, bytes(&indexed)?);
    ensure(
        pair.1 > 0 && pair.1 < pair.0,
        "indexed sparse lookup failed to reduce frame decoding",
    )?;
    Ok(pair)
}

fn file_bytes(root: &str) -> Result<u64> {
    Ok(std::fs::metadata(Path::new(root).join("store.qdb"))?.len())
}

pub(super) fn exercise(run: &mut Run<'_>) -> Result<()> {
    let slow = policy("auto", 60_000);
    let automatic = policy("auto", 2);
    let eager = policy("eager", 2);
    let (mut f, server, mut reader, cursor, started) = check(
        run,
        "index.auto_admission",
        "forced, dense, temporal and continuation reads did not start an index",
        |r| {
            let f = Fixture::create(r)?;
            let started = Instant::now();
            let server = Host::managed(r, &f.auto, f.view.store, &slow, "admission.log")?;
            let mut reader = server.connect()?;
            let cursor = admission(&f, &mut reader, &slow)?;
            Ok((f, server, reader, cursor, started))
        },
    )?;
    let partial = check(
        run,
        "index.auto_trigger",
        "third selective scan started one bounded durable batch",
        |_| {
            f.search(&mut reader, f.initial, Selection::Latest, "scan", false)?;
            let s = wait_for(&mut reader, &f, &slow, f.initial, ROWS)?;
            ensure(
                s.selective_scans == 3
                    && s.selective_scan_bytes > 0
                    && s.work().valid(ROWS)
                    && s.text_batches == 1,
                "wrong scan trigger or batch budget",
            )?;
            Ok(s)
        },
    )?;
    let through = f.initial + 1;
    check(
        run,
        "index.online_writes",
        "writer advanced during backfill; partial coverage served no stale results",
        |r| {
            f.during(&mut server.connect()?, r)?;
            f.search(&mut reader, through, Selection::Latest, "scan", false)?;
            f.search(&mut reader, ROWS, Selection::All, "index", false)?;
            let current = status(&mut reader, &f, &slow, through)?;
            ensure(
                current.work() == partial.work() && current.index()?.through == ROWS,
                "writer skipped the incomplete prefix",
            )?;
            server.kill()?;
            r.session.meter.record(started.elapsed().as_millis() as u64);
            let recovered = r.cmd(vec!["recover".into(), f.auto.clone()])?.0;
            ensure(
                recovered["info"]["head"] == through,
                "lost an acknowledged write during backfill",
            )?;
            let index = r
                .cmd(vec!["index".into(), f.auto.clone(), "--status".into()])?
                .0;
            ensure(
                index["through"] == ROWS && index["complete"] == false,
                "lost or extended the durable prefix during recovery",
            )
        },
    )?;
    let (resumed, auto_server, mut auto, started) = check(
        run,
        "index.auto_resume",
        "resumed the exact unfinished suffix without new search demand",
        |r| {
            let started = Instant::now();
            let server = Host::managed(r, &f.auto, f.view.store, &automatic, "resume.log")?;
            let mut peer = server.connect()?;
            let s = wait_for(&mut peer, &f, &automatic, through, through)?;
            ensure(
                s.selective_scans == 0 && s.work().valid(through - ROWS),
                "resumed work differs from missing suffix",
            )?;
            Ok((s, server, peer, started))
        },
    )?;
    let (scan_bytes, index_bytes) = check(
        run,
        "search.auto_equivalence",
        "restored scan cursor, rankings and live main edits matched replay",
        |r| {
            let pair = verify_ready(&mut f, &mut auto, &automatic, &cursor)?;
            auto_server.stop()?;
            r.session.meter.record(started.elapsed().as_millis() as u64);
            Ok(pair)
        },
    )?;
    let control = check(
        run,
        "index.eager_control",
        "eager build on identical frames charged the same complete history",
        |r| {
            let started = Instant::now();
            let server = Host::managed(r, &f.eager, f.view.store, &eager, "eager.log")?;
            let mut client = server.connect()?;
            let ready = wait_for(&mut client, &f, &eager, through, through)?;
            ensure(
                ready.selective_scans == 0
                    && ready.work().valid(through)
                    && ready.index()? == resumed.index()?
                    && ready.decoded_bytes == partial.decoded_bytes + resumed.decoded_bytes,
                "eager and resumed builds disagree",
            )?;
            ensure(
                verify_ready(&mut f, &mut client, &eager, &cursor)? == (scan_bytes, index_bytes),
                "control changed query costs",
            )?;
            server.stop()?;
            r.session.meter.record(started.elapsed().as_millis() as u64);
            Ok(ready)
        },
    )?;
    check(
        run,
        "audit.auto_recovery",
        "both verified histories and durable indexes survived reopen",
        |r| {
            let mut previous = None;
            for root in [&f.auto, &f.eager] {
                let audit = r
                    .cmd(vec!["audit".into(), root.clone(), "--rows=256".into()])?
                    .0;
                let info = r.cmd(vec!["status".into(), root.clone()])?.0;
                let text = r
                    .cmd(vec!["index".into(), root.clone(), "--status".into()])?
                    .0;
                ensure(
                    audit["transactions"] == through + 1
                        && audit.get("next") == Some(&Value::Null)
                        && info["head"] == through + 1
                        && text["through"] == through + 1
                        && text["complete"] == true,
                    "incomplete maintenance audit",
                )?;
                let observed = (audit, info, text);
                ensure(
                    previous.as_ref().is_none_or(|old| old == &observed),
                    "different final control history or statistics",
                )?;
                previous = Some(observed);
            }
            let observation = Observation {
                built_through: through,
                trigger_scans: partial.selective_scans,
                selective_scan_bytes: partial.selective_scan_bytes,
                before_kill: partial.work(),
                resumed: resumed.work(),
                eager: control.work(),
                scan_bytes,
                index_bytes,
                caught_up_postings: control.index()?.postings,
                loaded_file_bytes: f.initial_bytes,
                auto_file_bytes: file_bytes(&f.auto)?,
                eager_file_bytes: file_bytes(&f.eager)?,
            };
            crate::check_store::maintenance::validate(true, Some(observation))?;
            r.session.maintenance = Some(observation);
            Ok(())
        },
    )
}
