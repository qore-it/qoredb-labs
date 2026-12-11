# Matched durability and recovery study

`qoredb-recovery-study` is a product-side study of QoreDB's two persisted
recovery modes, `scan` and `allocator-snapshot`. It runs real engine commits
through fresh stores and reopens them after either a clean close or a real
`SIGKILL` delivered while the child still owns the writer. All output on stdout
is one JSON report. The study claims **none**: it is not a 10 TB baseline, a
throughput SLO, a device benchmark or a power-loss proof.

## Exact commands

Build and run the bounded evidence study (1, 8 and 64 MiB logical workloads,
five paired repeats, cleanup of only this invocation's roots):

```sh
cargo build -p qoredb-cli --release --locked --bin qoredb-recovery-study
./target/release/qoredb-recovery-study \
    --sizes 1,8,64 --repeats 5 --base /tmp/opencode --cleanup
```

For the matched 64 KiB-per-batch release profile, run each size separately with
the same seed and two repeats:

```sh
./target/release/qoredb-recovery-study \
    --sizes 1 --batches 16 --entities 16 --repeats 2 \
    --handshake-timeout-ms 90000 \
    --base /tmp/opencode --cleanup
./target/release/qoredb-recovery-study \
    --sizes 8 --batches 128 --entities 16 --repeats 2 \
    --handshake-timeout-ms 90000 \
    --base /tmp/opencode --cleanup
./target/release/qoredb-recovery-study \
    --sizes 64 --batches 1024 --entities 16 --repeats 2 \
    --handshake-timeout-ms 90000 \
    --base /tmp/opencode --cleanup
```

Each command uses the default seed, one mutation per batch and exactly 65,536
payload bytes per batch. `--cleanup` removes only the roots and staged child
executable owned by that invocation.

Or through Cargo:

```sh
cargo run -p qoredb-cli --release --locked --bin qoredb-recovery-study -- \
    --sizes 1,8,64 --repeats 5 --base /tmp/opencode --cleanup
```

Small bounded check (used by `cargo test`):

```sh
cargo test -p qoredb-cli --test recovery_study --locked
# equivalent direct run
cargo run -p qoredb-cli --locked --bin qoredb-recovery-study -- \
    --sizes 1 --batches 8 --entities 8 --repeats 1 --cleanup
```

Defaults are `--sizes 1,8,64`, `--batches 256`, `--entities 32`,
`--seed 104372539625995`, `--repeats 1`, `--base /tmp/opencode`,
`--handshake-timeout-ms 30000`, no cleanup. `--cleanup` removes only roots and
the staged child executable captured by this invocation. Without it, roots and
the staged executable are retained and reported. The study refuses an existing store root and never points
at owner data; the base directory must already exist, and each invocation creates
its own workspace below it. The estimated retained bytes are capped at 10 GiB
but do not reserve disk space. Check available space before choosing a base.

## Matched workload

Each size has one `Spec`: fixed seed, entity count, batch count, one mutation per
batch, exact logical payload byte target, deterministic entity names, event
times, request IDs and payload bytes. The exact same `Spec` is committed to both
recovery modes and to every clean, kill and staging variant. There is no random
workload variation between modes and no mode-dependent request identity.

Mode launch order alternates by repeat inside each clean, kill and staging phase:
even repeats launch `scan` then `allocator-snapshot`; odd repeats launch
`allocator-snapshot` then `scan`. The report records the true order in
`repeat_order` and each repeat's `launch_order`. `variants` is an array in the
true phase launch order, and every variant also carries a stable `name`
(`scan_clean`, `allocator_snapshot_clean`, `scan_kill`,
`allocator_snapshot_kill`, `scan_staging`, `allocator_snapshot_staging`), so
consumers do not have to infer identity from position.

Payloads are generated from a deterministic wide printable-ASCII alphabet at an
exact byte length. They are not a repeated `x` literal and normally fail the
engine's real compression-savings rule, so the workload does not manufacture an
artificial compression win. The engine's `Store::commit` path is unchanged: it
keeps immediate durability and two-phase commit. A child emits its handshake only
after `Store::commit` returns a receipt, so the study adds no implicit
acknowledgement before durable work.

## Fault windows

Every variant uses a fresh store root that the child creates directly with the
selected recovery mode.

* **clean** — the child commits the whole workload, flushes a handshake, drops
  the store (a clean close) and exits successfully. The parent then reopens the
  store and observes backend, schema and repair-callback timing.
* **kill** — the child commits the whole workload, flushes a handshake after
  the final receipt and parks while still holding the store writer. The parent
  sends `SIGKILL`. No clean drop or clean reopen occurs between the final commit
  and the signal. The backend's allocator snapshot therefore cannot describe
  the last committed state, so a `scan` store must run a full repair and an
  `allocator-snapshot` store should load its per-commit snapshot.
* **staging (fresh-prefix negative control)** — the child commits the workload,
  cleanly drops it, then reopens with `Store::open_without_full_repair` (which
  fails if a full repair is required). It starts a new write transaction and
  blocks inside compression encoding *after staging but before commit*. The
  parent sends `SIGKILL`. The clean close wrote a valid allocator snapshot, so
  reopening after this staged-but-uncommitted crash must not invoke a full
  repair, even for `scan`. This is the explicit fault-window control for the
  redb 4.4.0 behaviour where even a scan-mode clean close records an allocator
  snapshot.

Killed children must report signal 9. All handshakes are bounded by
`--handshake-timeout-ms`; a child that does not hand off in time is killed and
the variant is not eligible. The same timeout bounds each child wait. It is a
**per-case** limit, not a whole-study deadline, and is reported in `limits` and
in every variant's `handoff.deadline_ms`. The estimated retained-root budget is
10 GiB and is reported as `limits.retained_root_budget_bytes`. `--cleanup`
only removes identities captured by the
invocation and never removes an unknown directory.

## Measured subphases and bytes

`Store::open_observed` reports:

* `backend_open_ns` — time to open the redb backend, including any full repair;
* `schema_check_ns` — time to inspect QoreDB's schema, metadata and head;
* `full_repair_callbacks` — progress callbacks from the pinned backend's
  full-repair path, not repaired pages.

redb 4.4.0 starts the full-repair callback at progress 0 before scanning. A count
above zero proves the full-repair entry point ran; zero does **not** prove that
no I/O, page scan or power-loss effect occurred. Every variant reports these
fields plus their sum and a descriptive note.

Commit latency is measured per real `Store::commit` receipt inside the child and
reported as `count`, p50, p90, p99, max and total nanoseconds. `file` reports the
authority file length and `st_blocks * 512` allocated bytes. `store` reports the
engine's logical payload bytes and stored frame bytes. The report also states the
ratios. Logical payload is not device bytes; file length is not allocated bytes;
stored frames are not device bytes. No space-amplification claim is made.

`proc_io` is read by the child from `/proc/self/io` after durable work. It is
scoped to that child process only and is labeled as kernel process counters, not
device bytes, and as affected by page cache. The study does not run
`drop_caches`, isolate a disk or control the host page cache. Timings are
descriptive observations over warm and uncontrolled caches, not cold-cache
results.

## Correctness oracle

After every reopen the oracle regenerates the fixed workload and pages the full
committed history and audit views, holding only one page and one expected request
at a time. It checks:

* contiguous sequence numbers, request IDs, event counts, entities, event times
  and operations for every transaction;
* a SHA-256 digest of the exact serialized commit inputs, excluding the store's
  random `store_id`, so matching cannot come from a store identity;
* `feed` transaction and event totals;
* `audit_page` transaction, event and logical-payload totals, with its entity,
  history, event-time and retry-index consistency checks;
* sampled latest point reads for the first, middle and last entities;
* retry of the last committed request — it must deduplicate to the same
  sequence with no new event;
* a new write after recovery — it must receive the next sequence, be visible and
  not alter the recovered history check already performed.

## Controls and ranking

The global controls are:

1. clean close: no full-repair callback, for both modes;
2. killed `scan`: at least one full-repair callback;
3. killed `allocator-snapshot`: zero full-repair callbacks;
4. fresh-prefix staging before any new commit: zero full-repair callbacks;
5. dirty handoffs: signal 9 and a bounded handshake; clean exits are successful;
6. all correctness oracles pass;
7. the reopened store persists the same recovery mode.

A mismatch marks the variant ineligible. A repeat pair is compared only when both
modes and both clean and kill variants are eligible. Size summaries rank the
medians of `backend_open_ns + schema_check_ns` after `SIGKILL` only when every
repeat pair is eligible. If any correctness or recovery control fails, the rank
is withheld; mismatches are never ranked. The ranking is descriptive and applies
only to this workload on this host; it is not an SLO.

## Report and limitations

The report includes `claim: "none"`, `not_an_slo: true`, the explicit method and
fault windows, per-size specs, all variants, per-repeat comparisons, medians,
controls, checks, cleanup and the retained-root base. The `stderr` of each child
is included in its variant for diagnostics.

The study re-executes a private copy of itself staged into the invocation
workspace so a concurrent rebuild cannot invalidate the child path. That copy is
owned by the invocation and is removed by `--cleanup` with an identity check,
alongside the exact roots it created. Cleanup never enumerates or removes unknown
directories: an unexpected entry, changed inode or extra workspace directory is
preserved and reported as refused.

This is bounded product evidence for matched recovery behaviour, index/audit
correctness and retry semantics. It does not qualify the 10 TB baseline, does not
measure physical device causes, and does not turn a small Linux test into a
durability guarantee for owner data.
