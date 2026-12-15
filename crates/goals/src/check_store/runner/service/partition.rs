//! Online sealing of consecutive frame ranges against byte-matched controls.
mod answers;
mod audit;
mod caps;
mod compat;
mod fixture;
mod retry;
mod status;

pub(in crate::check_store) const PARTITION_CHECKS: &[&str] = &[
    "partition.admission",
    "partition.threshold",
    "partition.recovery",
    "partition.window",
    "partition.answers",
    "partition.drain",
    "partition.caps",
    "partition.audit",
    "partition.compat",
    "partition.retry",
];

use super::{Host, Result, Run, check, ensure};
use crate::bench_server::protocol::Partition;
use crate::check_store::partition as evidence;
use fixture::Fixture;
use status::Status;

fn policy(interval_ms: u64) -> Partition {
    Partition {
        rows: evidence::ROWS,
        hot_rows: evidence::HOT_ROWS,
        interval_ms,
    }
}

pub(super) fn exercise(r: &mut Run<'_>) -> Result<()> {
    let fast = policy(evidence::FAST_MS);
    let slow = policy(evidence::SLOW_MS);
    let mut f = check(
        r,
        "partition.admission",
        "readiness echoed the options on byte-identical matched copies",
        |run| admission(run, &fast),
    )?;
    check(
        r,
        "partition.threshold",
        "the first range moved at nine hot rows and another at twelve commits",
        |run| threshold(run, &mut f, &fast),
    )?;
    let (parked, sealed) = check(
        r,
        "partition.recovery",
        "a 60 s window kept all ACKs, then resume moved only the missing suffix",
        |run| recovery(run, &mut f, &fast, &slow),
    )?;
    let status = check(
        r,
        "partition.window",
        "the hot tail stayed at the protected bound in every batch",
        |_run| window(&f, &sealed, &parked),
    )?;
    let answers = check(
        r,
        "partition.answers",
        "pinned points, feed pages and rankings matched replay on both copies",
        |run| answers::exercise(run, &f, &fast),
    )?;
    let drain = check(
        r,
        "partition.drain",
        "zero hot rows and one batch row sealed every frame to the head",
        caps::drain,
    )?;
    let (oversized, decoded_caps) = check(
        r,
        "partition.caps",
        "stored and decoded bounds limited batches without refusing a frame",
        caps::limits,
    )?;
    let restored = check(
        r,
        "partition.audit",
        "audit, index, backup and restore preserved the sealed authority",
        |run| {
            audit::exercise(
                run,
                &f,
                &fast,
                &audit::Facts {
                    sealed: &status,
                    drain: &drain,
                    oversized: &oversized,
                    caps: &decoded_caps,
                    parked: &parked,
                },
            )
        },
    )?;
    check(
        r,
        "partition.compat",
        "the sealed layout served with options disabled and re-sealed in place",
        |run| compat::exercise(run, &restored, &fast, &status, &answers),
    )?;
    check(
        r,
        "partition.retry",
        "retries, outcomes, cursors and consumer pages crossed sealing unchanged",
        |run| retry::exercise(run, &mut f, &fast),
    )
}

fn admission(run: &mut Run<'_>, policy: &Partition) -> Result<Fixture> {
    let f = Fixture::create(run)?;
    let server = Host::partitioned(run, &f.part, f.store, policy, "partition-admission.log")?;
    ensure(
        server.ready().partition.as_ref() == Some(policy),
        "readiness did not echo the requested partition options",
    )?;
    let mut peer = server.connect()?;
    let fresh = Status::read(&mut peer)?;
    fresh.invariants(policy, f.store)?;
    ensure(
        fresh.head == 0
            && fresh.through == 0
            && fresh.partitions == 0
            && fresh.batches == 0
            && fresh.stored_frame_bytes == 0
            && fresh.packed_frame_bytes == 0
            && fresh.directory_bytes == 0
            && !fresh.pending,
        "fresh partitioned store does not start empty",
    )?;
    server.finish(run)?;
    let base = Host::plain(run, &f.base, f.store, "partition-baseline.log")?;
    ensure(
        base.ready().partition.is_none(),
        "a service without partition options echoed options",
    )?;
    let mut peer = base.connect()?;
    let disabled = Status::read(&mut peer)?;
    disabled.disabled(f.store, 0)?;
    base.finish(run)?;
    Ok(f)
}

fn threshold(run: &mut Run<'_>, f: &mut Fixture, policy: &Partition) -> Result<()> {
    let server = Host::partitioned(run, &f.part, f.store, policy, "partition-threshold.log")?;
    let mut peer = server.connect()?;
    for n in 1..=6 {
        f.history.commit(&mut peer, n)?;
    }
    let idle = Status::read(&mut peer)?;
    idle.invariants(policy, f.store)?;
    ensure(
        idle.through == 0 && !idle.pending && idle.batches == 0 && idle.moved_transactions == 0,
        "a batch started below the hot window",
    )?;
    for n in 7..=8 {
        f.history.commit(&mut peer, n)?;
    }
    let almost = Status::read(&mut peer)?;
    almost.invariants(policy, f.store)?;
    ensure(
        almost.head == 8 && almost.through == 0 && !almost.pending,
        "automatic movement started one position early",
    )?;
    f.history.commit(&mut peer, 9)?;
    let rows = evidence::ROWS as u64;
    let first = Status::wait(&mut peer, policy, f.store, rows)?;
    ensure(
        first.batches == 1
            && first.moved_transactions == rows
            && first.max_batch_transactions == rows
            && first.max_batch_bytes <= evidence::DECODED_LIMIT
            && first.partitions == 1
            && first.hot_rows == evidence::HOT_ROWS
            && !first.pending
            && first.directory_bytes > 0,
        "the first automatic batch did not move exactly one bounded range",
    )?;
    let stable = Status::read(&mut peer)?;
    ensure(
        stable.head == first.head
            && stable.packed_frame_bytes == first.packed_frame_bytes
            && stable.directory_bytes == first.directory_bytes,
        "sealed bytes changed without a write",
    )?;
    for n in 10..=12 {
        f.history.commit(&mut peer, n)?;
    }
    let second = Status::wait(&mut peer, policy, f.store, rows * 2)?;
    ensure(
        second.batches == 2
            && second.moved_transactions == rows * 2
            && second.partitions == 2
            && second.hot_rows == evidence::HOT_ROWS
            && !second.pending,
        "the second automatic batch left the protected hot tail wrong",
    )?;
    server.finish(run)
}

fn recovery(
    run: &mut Run<'_>,
    f: &mut Fixture,
    fast: &Partition,
    slow: &Partition,
) -> Result<(Status, Status)> {
    let started = std::time::Instant::now();
    let server = Host::partitioned(run, &f.part, f.store, slow, "partition-pending.log")?;
    let mut peer = server.connect()?;
    let idle = Status::read(&mut peer)?;
    idle.invariants(slow, f.store)?;
    ensure(
        idle.head == 12
            && idle.through == 6
            && idle.hot_rows == evidence::HOT_ROWS
            && !idle.pending
            && idle.batches == 0,
        "the slow interval did not start at the verified prefix",
    )?;
    for n in 13..=15 {
        f.history.commit(&mut peer, n)?;
    }
    let first = Status::wait(&mut peer, slow, f.store, evidence::SEALED_BEFORE_KILL)?;
    ensure(
        first.batches == 1
            && first.moved_transactions == evidence::ROWS as u64
            && first.max_batch_transactions == evidence::ROWS as u64
            && first.hot_rows == evidence::HOT_ROWS
            && !first.pending,
        "the first pending batch was not one bounded range",
    )?;
    for n in 16..=18 {
        f.history.commit(&mut peer, n)?;
        let status = Status::read(&mut peer)?;
        status.invariants(slow, f.store)?;
        ensure(
            status.through == evidence::SEALED_BEFORE_KILL
                && status.batches == 1
                && status.pending
                    == (status.hot_rows >= evidence::HOT_ROWS + evidence::ROWS as u64),
            "a second batch ignored the configured interval",
        )?;
    }
    let parked = Status::read(&mut peer)?;
    parked.invariants(slow, f.store)?;
    ensure(
        parked.head == evidence::HEAD
            && parked.hot_rows == evidence::HOT_ROWS + evidence::ROWS as u64
            && parked.pending
            && parked.batches == 1
            && parked.moved_transactions == evidence::ROWS as u64,
        "the sixty-second interval did not park the next batch",
    )?;
    server.kill()?;
    run.session
        .meter
        .record(started.elapsed().as_millis() as u64);
    let recovered = run.cmd(vec!["recover".into(), f.part.clone()])?.0;
    ensure(
        recovered["info"]["head"] == evidence::HEAD
            && recovered["info"]["stored_frame_bytes"] == parked.stored_frame_bytes,
        "recovery lost an acknowledged write before the parked batch",
    )?;
    let prefix = run
        .cmd(vec!["status".into(), f.part.clone(), "--partitions".into()])?
        .0;
    ensure(
        prefix
            == serde_json::json!({"store_id":f.store,"head":parked.head,"through":parked.through,
            "partitions":parked.partitions,"hot_rows":parked.hot_rows,"stored_frame_bytes":parked.stored_frame_bytes,
            "packed_frame_bytes":parked.packed_frame_bytes,"directory_bytes":parked.directory_bytes}),
        "recovered route does not match the last observed prefix",
    )?;

    let server = Host::partitioned(run, &f.part, f.store, fast, "partition-resume.log")?;
    let mut peer = server.connect()?;
    let first = Status::read(&mut peer)?;
    first.invariants(fast, f.store)?;
    ensure(
        first.head == evidence::HEAD
            && (evidence::SEALED_BEFORE_KILL..=evidence::THROUGH).contains(&first.through)
            && first.moved_transactions + evidence::SEALED_BEFORE_KILL == first.through,
        "restart did not resume at the verified sealed prefix",
    )?;
    let resumed = Status::wait(&mut peer, fast, f.store, evidence::THROUGH)?;
    ensure(
        resumed.moved_transactions == evidence::RESUMED
            && resumed.batches == 1
            && resumed.hot_rows == evidence::HOT_ROWS
            && resumed.partitions == evidence::THROUGH / evidence::ROWS as u64
            && !resumed.pending,
        "resumed work differed from the missing suffix",
    )?;
    let audit = peer.rpc(
        serde_json::json!({"op":"audit","cut":f.history.view.cut(resumed.through),"after":parked.through}),
    )?;
    ensure(
        audit["transactions"] == resumed.moved_transactions
            && audit["decoded_bytes"] == resumed.decoded_bytes
            && audit.get("next") == Some(&serde_json::Value::Null),
        "resume charge differs from the audited suffix",
    )?;
    server.finish(run)?;
    Ok((parked, resumed))
}

fn window(f: &Fixture, status: &Status, parked: &Status) -> Result<Status> {
    let policy = policy(evidence::FAST_MS);
    status.invariants(&policy, f.store)?;
    ensure(
        status.head == evidence::HEAD
            && status.through == evidence::THROUGH
            && status.hot_rows == evidence::HOT_ROWS
            && status.through + status.hot_rows == status.head
            && status.partitions == evidence::THROUGH / evidence::ROWS as u64
            && status.batches == 1
            && status.moved_transactions == evidence::THROUGH - evidence::SEALED_BEFORE_KILL
            && status
                .packed_frame_bytes
                .checked_sub(parked.packed_frame_bytes)
                == Some(status.moved_bytes)
            && status.packed_frame_bytes > 0
            && status.packed_frame_bytes < status.stored_frame_bytes
            && status.directory_bytes > 0
            && status.max_batch_transactions == evidence::ROWS as u64,
        "the drained window observation is inconsistent",
    )?;
    Ok(status.clone())
}
