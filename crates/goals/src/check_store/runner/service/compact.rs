//! Seal an identical history twice; compare answers, charges and restart behavior.
use super::transport::{Host, Peer};
use super::{
    Result, Run, check, ensure,
    history::{Answers, History},
};
use crate::bench_server::placement::Status as Sealed;
use crate::bench_server::process::SocketDir;
use crate::bench_server::protocol::Partition;
use crate::check_store::compact as evidence;
use crate::check_store::runner::support::{self, path_string};
use qoredb_goals::GoalError;
use serde_json::json;
use std::path::Path;
use std::time::{Duration, Instant};

pub(in crate::check_store) const CHECKS: &[&str] = &[
    "compact.admission",
    "compact.control",
    "compact.conversion",
    "compact.accounting",
    "compact.replay",
    "compact.recovery",
    "compact.audit",
];

fn policy() -> Partition {
    Partition {
        rows: evidence::ROWS,
        hot_rows: evidence::HOT_ROWS,
        interval_ms: 2,
    }
}

struct Fixture {
    history: History,
    store: [u8; 16],
    root: String,
    base: String,
    probe: String,
}

struct Control {
    stored: u64,
    moved: u64,
    decoded: u64,
    answers: Answers,
}

struct Converted {
    before_stored: u64,
    status: evidence::Status,
    moved: u64,
    decoded: u64,
    server: Host,
}

struct Recovery {
    resumed: evidence::Status,
    reopened_stored: u64,
    disabled_stored: u64,
    disabled_layout: bool,
    restored: evidence::Status,
    restored_stored: u64,
}

fn create(run: &mut Run<'_>) -> Result<Fixture> {
    let mut history = History::create(run, "compact", "qzcompact")?;
    let work = Path::new(&run.session.work);
    let root = path_string(&work.join("compact"))?;
    let base = path_string(&work.join("compact-base"))?;
    let probe = path_string(&work.join("compact-probe"))?;
    let store = history.store;
    let server = Host::plain(run, &root, store, "compact-write.log")?;
    let mut peer = server.connect()?;
    for n in 1..=evidence::HEAD {
        history.commit(&mut peer, n)?;
    }
    server.finish(run)?;
    history.copies(run, &[&base, &probe])?;
    Ok(Fixture {
        history,
        store,
        root,
        base,
        probe,
    })
}

fn stored(run: &mut Run<'_>, root: &str, id: [u8; 16]) -> Result<u64> {
    let value = run.cmd(vec!["status".into(), root.into()])?.0;
    let info = value.get("info").unwrap_or(&value);
    ensure(
        info["store_id"] == json!(id) && info["head"] == evidence::HEAD,
        "unexpected compact store identity",
    )?;
    support::u64_of(info, "stored_frame_bytes").map_err(GoalError::Invalid)
}

fn seal(peer: &mut Peer, store: [u8; 16], target: u64) -> Result<Sealed> {
    let end = Instant::now() + Duration::from_secs(20);
    let mut last = 0;
    loop {
        let status = Sealed::parse(peer.rpc(json!({"op":"partitions"}))?)?;
        ensure(
            status.store_id == store
                && status.head == target
                && status.through >= last
                && status.options.as_ref() == Some(&policy()),
            "the sealed prefix rewound or names another store",
        )?;
        last = status.through;
        if status.through == target {
            ensure(
                !status.pending
                    && status.batches == evidence::BATCHES
                    && status.partitions == status.batches
                    && status.moved_transactions == target
                    && status.max_batch_transactions == evidence::ROWS as u64
                    && status.moved_bytes == status.packed_frame_bytes
                    && status.packed_frame_bytes == status.stored_frame_bytes,
                "sealing changed the expected range widths or byte counts",
            )?;
            return Ok(status);
        }
        ensure(
            status.through < target && Instant::now() < end,
            "compact sealing did not reach the head",
        )?;
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn compaction(peer: &mut Peer, f: &Fixture) -> Result<evidence::Status> {
    let status = evidence::Status::parse(peer.compaction()?)?;
    ensure(
        status.store_id == f.store && status.head == evidence::HEAD,
        "compaction reply names a different history",
    )?;
    Ok(status)
}

fn admission(run: &mut Run<'_>) -> Result<Fixture> {
    let f = create(run)?;
    let policy = Partition {
        hot_rows: evidence::HEAD,
        ..policy()
    };
    let server = Host::compacting(run, &f.probe, f.store, &policy, "compact-probe.log")?;
    ensure(
        server.ready().compact_frames == Some(true)
            && server.ready().partition.as_ref() == Some(&policy),
        "readiness did not echo the partition rows and compact opt-in",
    )?;
    let mut peer = server.connect()?;
    let idle = compaction(&mut peer, &f)?;
    ensure(
        idle.enabled
            && !idle.compact_layout
            && idle.head == evidence::HEAD
            && idle.through == 0
            && idle.batches == 0,
        "a fresh compact binding did not start local",
    )?;
    server.finish(run)?;

    let plain = Host::plain(run, &f.base, f.store, "compact-plain.log")?;
    ensure(
        plain.ready().compact_frames == Some(false),
        "a service without the opt-in echoed compact frames",
    )?;
    let mut peer = plain.connect()?;
    let off = compaction(&mut peer, &f)?;
    ensure(
        !off.enabled && !off.compact_layout && off.head == evidence::HEAD && off.through == 0,
        "the strict control reported a compact representation",
    )?;
    plain.finish(run)?;

    let sockets = SocketDir::create(Path::new(&run.session.work))?;
    let socket = sockets.socket("refuse")?;
    run.refused_usage(
        vec![
            "serve".into(),
            f.probe.clone(),
            "--socket".into(),
            path_string(&socket)?,
            "--compact-frames".into(),
        ],
        "--compact-frames requires an explicit --partition-rows",
    )?;
    ensure(
        !socket.exists(),
        "invalid compact invocation published a socket",
    )?;
    Ok(f)
}

fn control(run: &mut Run<'_>, f: &Fixture) -> Result<Control> {
    let server = Host::partitioned(run, &f.base, f.store, &policy(), "compact-control.log")?;
    let mut peer = server.connect()?;
    let parts = seal(&mut peer, f.store, evidence::HEAD)?;
    let status = compaction(&mut peer, f)?;
    ensure(
        !status.enabled && !status.compact_layout && status.through == parts.through,
        "the control sealed frames through the compact counters",
    )?;
    let answers = f.history.capture(&mut peer)?;
    ensure(
        answers.len() == evidence::REPLAY_CHECKS as usize,
        "the control did not exercise the matched answer set",
    )?;
    server.finish(run)?;
    let stored = stored(run, &f.base, f.store)?;
    ensure(
        stored == parts.stored_frame_bytes
            && parts.moved_bytes == parts.stored_frame_bytes
            && parts.decoded_bytes > 0,
        "the control did not keep the original representation",
    )?;
    Ok(Control {
        stored,
        moved: parts.moved_bytes,
        decoded: parts.decoded_bytes,
        answers,
    })
}

fn conversion(run: &mut Run<'_>, f: &Fixture) -> Result<Converted> {
    let before_stored = stored(run, &f.root, f.store)?;
    let server = Host::compacting(run, &f.root, f.store, &policy(), "compact-convert.log")?;
    let mut peer = server.connect()?;
    let parts = seal(&mut peer, f.store, evidence::HEAD)?;
    let status = compaction(&mut peer, f)?;
    ensure(
        status.enabled
            && status.compact_layout
            && status.head == evidence::HEAD
            && status.through == evidence::HEAD
            && status.batches == parts.batches
            && status.output_bytes == parts.stored_frame_bytes
            && status.transactions == evidence::HEAD
            && status.compacted == evidence::HEAD,
        "compact batches did not cover every sealed transaction",
    )?;
    Ok(Converted {
        before_stored,
        status,
        server,
        moved: parts.moved_bytes,
        decoded: parts.decoded_bytes,
    })
}

fn accounting(c: &Control, x: &Converted) -> Result<()> {
    ensure(
        x.before_stored == c.stored
            && x.status.input_bytes == c.stored
            && x.status.output_bytes == evidence::OUTPUT_BYTES
            && x.status.input_bytes.checked_sub(x.status.output_bytes)
                == Some(x.status.saved_bytes)
            && x.status.output_bytes < x.before_stored,
        "the compact counters do not account for the whole stored prefix",
    )?;
    ensure(
        c.moved == c.stored
            && x.moved == x.status.output_bytes
            && x.decoded == c.decoded
            && x.decoded.checked_add(evidence::HEAD * 41) == Some(c.stored),
        "sealed movement did not report the compact bodies or decoded bytes changed",
    )
}

fn recovery(run: &mut Run<'_>, f: &Fixture, x: Converted, answers: &Answers) -> Result<Recovery> {
    x.server.kill_counted(run)?;
    let recovered = run.cmd(vec!["recover".into(), f.root.clone()])?.0;
    ensure(
        recovered["info"]["head"] == evidence::HEAD
            && recovered["info"]["store_id"] == json!(f.store)
            && recovered["info"]["stored_frame_bytes"] == x.status.output_bytes,
        "recovery changed the committed history",
    )?;
    let server = Host::compacting(run, &f.root, f.store, &policy(), "compact-resume.log")?;
    let mut peer = server.connect()?;
    let resumed = compaction(&mut peer, f)?;
    ensure(
        resumed.enabled
            && resumed.compact_layout
            && resumed.head == evidence::HEAD
            && resumed.through == evidence::HEAD
            && resumed.batches == 0
            && resumed.compacted == 0,
        "the reopened layout did not persist or its counters did not reset",
    )?;
    server.finish(run)?;
    let reopened_stored = stored(run, &f.root, f.store)?;
    ensure(
        reopened_stored == x.status.output_bytes,
        "the reopened compact layout changed its stored bytes",
    )?;

    let plain = Host::plain(run, &f.root, f.store, "compact-disabled.log")?;
    let mut peer = plain.connect()?;
    let off = compaction(&mut peer, f)?;
    ensure(
        !off.enabled && off.compact_layout && off.through == evidence::HEAD,
        "the persisted layout was not served with the option disabled",
    )?;
    answers.compare(&mut peer, evidence::HEAD)?;
    plain.finish(run)?;
    let disabled_stored = stored(run, &f.root, f.store)?;
    ensure(
        disabled_stored == reopened_stored,
        "the disabled policy rewrote the layout",
    )?;
    let dest = path_string(&Path::new(&run.session.work).join("compact-restored"))?;
    f.history.copies_named(run, "sealed", &[&dest])?;
    let copy = Host::plain(run, &dest, f.store, "compact-restored.log")?;
    let mut peer = copy.connect()?;
    let restored = compaction(&mut peer, f)?;
    ensure(
        restored == off,
        "a portable backup lost the layout or changed counters",
    )?;
    f.history.replay(&mut peer)?;
    answers.compare(&mut peer, evidence::HEAD)?;
    copy.finish(run)?;
    let restored_stored = stored(run, &dest, f.store)?;
    Ok(Recovery {
        resumed,
        reopened_stored,
        disabled_stored,
        disabled_layout: off.compact_layout,
        restored,
        restored_stored,
    })
}

fn audit(
    c: &Control,
    x: evidence::Status,
    recovery: Recovery,
    moved: u64,
    decoded: u64,
    matches: u64,
) -> Result<evidence::Observation> {
    let observation = evidence::Observation {
        rows: evidence::ROWS,
        hot_rows: evidence::HOT_ROWS,
        head: x.head,
        through: x.through,
        control_stored: c.stored,
        control_moved: c.moved,
        control_decoded: c.decoded,
        enabled: x.enabled,
        layout: x.compact_layout,
        batches: x.batches,
        transactions: x.transactions,
        compacted: x.compacted,
        preserved: x.preserved,
        input_bytes: x.input_bytes,
        output_bytes: x.output_bytes,
        saved_bytes: x.saved_bytes,
        stored: x.output_bytes,
        moved_bytes: moved,
        decoded_bytes: decoded,
        replay_checks: c.answers.len() as u64,
        replay_matches: matches,
        restored_head: recovery.restored.head,
        restored_stored: recovery.restored_stored,
        restored_layout: recovery.restored.compact_layout,
        reopened_batches: recovery.resumed.batches,
        reopened_compacted: recovery.resumed.compacted,
        reopened_stored: recovery.reopened_stored,
        disabled_stored: recovery.disabled_stored,
        disabled_layout: recovery.disabled_layout,
        refusals: 1,
    };
    evidence::validate(true, Some(observation))?;
    Ok(observation)
}

pub(super) fn exercise(r: &mut Run<'_>) -> Result<()> {
    let f = check(
        r,
        "compact.admission",
        "readiness echoed the opt-in only with partition rows; the strict control stayed off",
        admission,
    )?;
    let control = check(
        r,
        "compact.control",
        "an identical copy sealed the original representation and answered exactly",
        |run| control(run, &f),
    )?;
    let converted = check(
        r,
        "compact.conversion",
        "four batches converted the complete prefix to smaller frames",
        |run| conversion(run, &f),
    )?;
    check(
        r,
        "compact.accounting",
        "input, output and saved bytes matched the stored prefix and the sealed movement",
        |_run| accounting(&control, &converted),
    )?;
    let matches = check(
        r,
        "compact.replay",
        "points, feeds, rankings and exact retries matched the original history",
        |_run| {
            let mut peer = converted.server.connect()?;
            f.history.replay(&mut peer)?;
            control.answers.compare(&mut peer, evidence::HEAD)?;
            Ok(control.answers.len() as u64)
        },
    )?;
    let (status, moved, decoded) = (converted.status, converted.moved, converted.decoded);
    let recovery = check(
        r,
        "compact.recovery",
        "crash recovery, a disabled rebind and portable restore preserved answers and reset counters",
        |run| recovery(run, &f, converted, &control.answers),
    )?;
    let observation = check(
        r,
        "compact.audit",
        "the complete compact control, conversion and recovery evidence was recorded",
        |run| {
            let mut pages = Vec::new();
            for path in [&f.base, &f.root] {
                let page = run.cmd(vec!["audit".into(), path.clone()])?.0;
                ensure(
                    page["transactions"] == evidence::HEAD
                        && page["events"] == evidence::HEAD
                        && page["decoded_bytes"] == decoded
                        && page.get("next") == Some(&serde_json::Value::Null),
                    "wrong compact audit",
                )?;
                pages.push(page);
            }
            ensure(pages[0] == pages[1], "compact audit differs from control")?;
            audit(&control, status, recovery, moved, decoded, matches)
        },
    )?;
    r.session.compact = Some(observation);
    Ok(())
}
