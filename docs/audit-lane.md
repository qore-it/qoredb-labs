# Optional background audit lane

`AuditLane` is an opt-in worker that walks bounded transaction-audit pages from a
single `AuditReader` lease. No foreground path or default operator command
starts it. The worker shares the live store's health state: discovery of
corruption or a storage failure can poison the store and require recovery.

It is **not** a device scrub, a media-integrity certificate, a full repair, a
backup verification replacement, an MVCC snapshot, or a throughput/SLO claim.
It verifies the same authority, index and retry agreement as `Store::audit_page`
for the pages it actually reads. Bytes and index entries it never visits remain
outside the claim.
The [A03 comparison](studies/audit-003.md) kept this lane opt-in after testing
foreground latency and audit debt together.
The [100 GB shared-host comparison](research/lookout.md) also kept
it opt-in. The lane kept up with acknowledged writes in both host
conditions, even when the writer itself fell behind. Report both
the published cut and the scheduled target; a small difference
between the audit cursor and the former need not imply prompt replies.

## API

```rust
pub struct AuditBudget {
    pub limits: PageLimits,
    pub interval: std::time::Duration,
}

pub struct AuditProgress {
    pub target: Option<Cut>,
    pub audited_through: u64,
    pub pages: u64,
    pub events: u64,
    pub decoded_bytes: u64,
    pub service_ns: u64,
    pub peak_lag: u64,
    pub in_flight: bool,
    pub failure: Option<String>,
}

impl AuditLane {
    pub fn start(reader: AuditReader, budget: AuditBudget) -> Result<AuditLane>;
    pub fn publish(&self, cut: Cut) -> Result<()>;
    pub fn progress(&self) -> AuditProgress;
    pub fn stop(self) -> Result<AuditProgress>;
}
```

`AuditProgress` implements `Debug`, `Clone` and `Serialize`. `AuditBudget` is
`Copy`; `PageLimits` keeps the existing rows, bytes and examined-work caps.
`AuditBudget::interval` must be in `1 ns..=1 h`; `start` returns `Invalid` for
zero, oversized, or overflow-sized durations instead of spawning a worker.

A store permits one attached `AuditReader` lease at a time. `start` takes that
lease by value and the worker owns it until the lane stops or is dropped. Keep
the originating `Store` alive: the reader holds a weak backend reference, so a
closed store fails the next page with `Invalid("audit source is closed")` rather
than resurrecting it.

## Target publication and coalescing

`publish` only records the newest committed cut; it performs no I/O and never
waits for a page. The target can move forward while a page is in flight. The
worker snapshots one `(target, after)` pair per page, so an older page can finish
against its original pinned cut but can never replace a newer published target.
There is a capacity-one queue in effect: repeated publishes of the same cut are
no-ops, and intermediate cuts are superseded by the latest one.

The lane refuses before changing state when:

- the cut belongs to another store (`Invalid`);
- the cut is below the current target (`Invalid`), so published cuts are
  monotonic;
- the worker has already failed (`Invalid`).

A cut above the store head is not detected by `publish`, which has no head
accessor; the worker's first page reports the backend's future-cut refusal and
the lane fails. Publishing a valid cut after a failure is refused.

With no target, or after the audited cursor reaches the target, the worker waits
on a condition variable. It does not spin or poll. A new publication wakes it.

## Paging and pacing

The base cursor is `audited_through = 0`. A page starts only when
`audited_through < target.sequence`. `audit_page` returns `next = None` when the
cut is exhausted; the lane then credits the full target sequence. Otherwise the
verified `next` cursor becomes the new `audited_through`.

Progress advances only after a successful, fully verified page. A page is
rejected without credit if it reports another cut, another `after` cursor, or a
cursor that does not advance inside its target. It must also cover exactly the
sequence interval it claims, report decoded frame bytes, and carry at least one
event per transaction. A rejected page is a worker failure, not silent progress.
The lane never holds a transaction or snapshot between calls; each page opens and
closes its own read view through the reader.

`interval` must be nonzero and at most one hour; `start` refuses other values
before spawning a worker (`Invalid`). The one-hour cap keeps pacing bounded and
avoids overflow-sized waits. `interval` is the minimum wall-clock spacing between
page **starts**. The first page may start immediately; if a page runs longer than
the interval, the next starts as soon as the previous call returns. Page sizes
remain bounded by `limits` throughout.

Pacing is only a page-start cadence. It is **not** a CPU throttle, an I/O
bandwidth cap, a device scheduler, or a completion-time promise. A page call can
use substantial CPU or block in the filesystem for an unbounded time regardless
of the interval, and a long page delays the next page naturally.

`service_ns` accumulates wall-clock time spent inside `audit_page` calls, and
`in_flight` marks a dispatched page that has not returned. `decoded_bytes` and
`events` count successful pages only. `peak_lag` records the largest
`target.sequence - audited_through` observed at publication, including the
initial debt when the first cut covers an unaudited prefix.

## Failure, stop and drop

The first worker error is stored in `failure`, the worker returns, and no later
page starts. `progress` continues to expose the error and the last verified
counters. `publish` then refuses. `stop` returns the final snapshot; a worker
failure is reported in `AuditProgress::failure`. An unwinding worker panic is
visible in `progress()` and also makes `stop` return `Err`. Callers must inspect
both the `Result` and the returned `failure` field.

`stop` consumes the lane; `Drop` provides the same cancellation path. Both set
the stop flag, wake the idle wait or pacing wait, and join the worker. They wait
for one in-progress `audit_page` call to return. That call can block in the
filesystem, so cancellation is at a page boundary and this API makes **no
wall-clock bound** for stop or drop, and none for audit completion. A slow
filesystem can make a single page, and therefore `stop`, take arbitrarily long.

## Measuring a window

`progress()` is a lock-consistent snapshot at the instant it is taken. An
operator measuring a window should capture progress immediately before the
window and again immediately before requesting shutdown, then treat
`stop()`'s returned snapshot as the post-stop values. Do not merge pre-window
counters with post-stop counters silently: a page that completes while `stop`
is waiting belongs to the stop transition, and its verified work is credited in
the final snapshot.

All counters are lane-local and start at zero. They are not persisted, are not
part of `StoreInfo`, and do not survive process restart.

## Example

```rust
use std::time::Duration;
use qoredb::{AuditBudget, AuditLane, PageLimits};

let cut = store.pin(None)?;
let reader = store.audit_reader()?;
let lane = AuditLane::start(
    reader,
    AuditBudget {
        limits: PageLimits { rows: 64, ..PageLimits::default() },
        interval: Duration::from_millis(50),
    },
)?;
lane.publish(cut)?;
// Poll or sample lane.progress() as your operator policy requires.
let final_progress = lane.stop()?;
if let Some(failure) = &final_progress.failure {
    // Surface the halted audit; do not report it as a completed pass.
}
```

Keep the `Store` alive for the duration. The example is a bounded page walk, not
a promise that the lane reaches `cut` before `stop`.
