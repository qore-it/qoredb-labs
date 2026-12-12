# Audit study — inline vs separate audit worker

## Decision

The next operator decision is narrow: under the **same foreground workload and
the same audit page budget**, can handing the audit lease to the optional
separate `AuditLane` lower foreground completion p99 without auditing less and
without growing unverified debt at the end of the measured window?

`qoredb-audit-study` is the paired, SQL-free local benchmark for that question.
It generates synthetic history, runs one foreground plan against two audit
placements, and reports the resulting store, the lane-independent oracle and the
audit state observed at the end of the window. It makes no device, SLO,
production or multi-PB claim, and it is not a
full media audit.
See the [A03 results](studies/audit-003.md#observed-results)
for the two four-repeat profiles evaluated by the separate goal comparator.

## Matched pairs

Each repeat runs four cells:

| Cell | Recovery mode | Audit placement |
| --- | --- | --- |
| `scan_inline` | `scan` | inline, same foreground owner |
| `scan_separate` | `scan` | separate `AuditLane` worker |
| `allocator_snapshot_inline` | `allocator_snapshot` | inline |
| `allocator_snapshot_separate` | `allocator_snapshot` | separate |

The primary pair is `inline` vs `separate` within one recovery mode. The
secondary pair is `scan` vs `allocator_snapshot` within one placement. The
four-cell launch order rotates with the repeat number, so four repeats put each
arm once in each position. The observed order is recorded.

Every cell in a repeat uses the same deterministic fixture, the same seed, the
same request identities, the same payload bytes and the same offered plan. The
report records one SHA-256 `input_digest` per cell; cells in a repeat must share
it before their pair is comparable.

## Controlled durable-write diagnostic (`--write-diagnostic`)

`--write-diagnostic` is opt-in and replaces the default four-arm matrix with a
six-arm controlled-write diagnostic. The default schema and behavior are
unchanged when the flag is absent. The diagnostic still runs the same synthetic
workload, recovery modes, checkpoints and post-window oracle.

| Cell | Recovery mode | Audit placement |
| --- | --- | --- |
| `scan_inline` / `allocator_snapshot_inline` | both | inline |
| `scan_separate` / `allocator_snapshot_separate` | both | separate |
| `scan_off` / `allocator_snapshot_off` | both | off (negative control) |

The **off** arm is a negative control, not an equivalent maintenance mode. It
takes no `AuditReader` lease and runs no audit page or worker in the measured
window. It records the same monotonically published committed cuts, keeps
`audited_through`, `pages`, `events`, `decoded_bytes` and `service_ns` at zero
with `in_flight: false`, and therefore leaves the entire target unverified. The
debt sampler still runs: the oldest unverified sequence is `1` (a seed row with
the window epoch origin), and the frozen and sampled ages are fully accounted.
After measurement every arm, including off, runs the same lane-independent
post-window oracle.

The report uses a distinct, stable schema:

```json
{
  "schema": "qoredb-write-study/v1",
  "claim": "none",
  "ok": true,
  "promotion_eligible": false,
  "maintenance_equivalent": false,
  "rankable": false,
  "gate": {
    "production_gate_admissible": false,
    "reason": "write diagnostic: audit-off is a negative control, not equivalent maintenance; this schema is not a production gate input"
  },
  "diagnostic": {
    "kind": "controlled_durable_write",
    "negative_control": "audit_off",
    "control_arms": ["scan_off", "allocator_snapshot_off"],
    "write_phases": ["writer_acquire", "durable_commit"]
  },
  "cells": [ /* six arms per repeat */ ],
  "repeats": [ /* launch order and non-rankable comparisons */ ],
  "comparisons": [ /* every pair comparable:false, rankable:false */ ],
  "controls": [ /* work and oracle validity */ ]
}
```

Each cell retains the default study fields plus `audit_lease` (`reader` or
`none`), `audit_worker`, `off_control`, `promotion_eligible: false`,
`maintenance_equivalent: false`, `rankable: false`, the `audit.debt_age`
geometry and the full `client.telemetry` raw/sample summary. The off cells
report `audit_lease: none`, `audit_worker: false`, `off_control: true` and zero
audit pages, events, decoded bytes and service.

`diagnostic.ok` reports **work and oracle validity only**. It does not reward a
low p99 or a small debt; it requires the declared cells and caps, oracle pass,
zero client/audit errors, raw/sample integrity, write-phase completeness, debt
geometry validity and the off-control invariants. Every failure remains in the
report. No comparison is rankable, every cell carries `promotion_eligible:
false`, `maintenance_equivalent: false` and `rankable: false`, and the audit-off
control is never accepted as maintenance equivalence or passed to a production
gate.

The launch order uses three ordered lane groups — inline pair, separate pair,
off pair. Groups rotate by `repeat % 3`; the two recovery modes swap order
inside each pair on odd repeats. The observed `launch_order` is recorded. With
three repeats this places each group and each mode position once.

The three-repeat A04 diagnostic is:

```sh
target/release/qoredb-audit-study --write-diagnostic \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 1024 --paced-interval-us 4000 --audit-rows 32 \
  --audit-interval-us 8000 --repeats 3 --max-evidence-bytes 16777216 \
  --max-wall-ms 98488 --base /tmp/opencode > write-diag.json
```

The four-repeat sync-load study uses the same geometry:

```sh
target/release/qoredb-audit-study --sync-load-diagnostic \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 1024 --paced-interval-us 4000 --audit-rows 32 \
  --audit-interval-us 8000 --repeats 4 --max-evidence-bytes 16777216 \
  --max-wall-ms 98488 --base /tmp/opencode > sync-load.json
```

Raw rows, offer/product stamps, audit-sample instants, write phase-to-receipt
joins, in-memory sample integrity and identity-scoped cleanup are the same as
the default study. `window.start_unix_ns`/`end_unix_ns` additionally report
`unix_span_ns` and the signed `unix_minus_monotonic_ns` as coarse trace-alignment
uncertainty; they never change the horizon, ACK, sample or debt clock.

## Controlled sync-load diagnostic (`--sync-load-diagnostic`)

`--sync-load-diagnostic` is opt-in, mutually exclusive with
`--write-diagnostic`, and replaces the audit matrix with a four-cell causal
load study. Both audit arms are off:

| Cell | Recovery mode | Audit lane | Load arm |
| --- | --- | --- | --- |
| `scan_load_off` | scan | off | off |
| `scan_load_on` | scan | off | on |
| `allocator_snapshot_load_off` | allocator_snapshot | off | off |
| `allocator_snapshot_load_on` | allocator_snapshot | off | on |

All four cells use `LaneKind::Off`: no `AuditReader`, audit page or worker in
the measured window. They retain the same independent post-window oracle and do
not relax durability or ACK semantics. The sidecar file is the only difference
between the paired arms.

Both arms prepare and sync the same owned, pre-sized 64 MiB sidecar on the same
controlled work scratch, outside and before the measured window. The `on` arm
starts one separate thread at the measured epoch. It overwrites one 256 KiB
block in a fixed file ring and calls `sync_data()` on each, on absolute 8 ms
offer slots measured from the window epoch. Slots missed by more than one
interval are skipped, never caught up in a burst. The plan is capped at 2048
offers (512 MiB of payload). Admission stops at the nominal window span or an
earlier foreground terminal. One in-flight sync may finish after admission
stops, but completions after the horizon are reported separately and never
credited as in-window work. The `off` arm starts no writer.

The report uses a distinct stable schema:

```json
{
  "schema": "qoredb-sync-load-study/v1",
  "claim": "none",
  "ok": true,
  "promotion_eligible": false,
  "maintenance_equivalent": false,
  "rankable": false,
  "gate": {
    "production_gate_admissible": false,
    "reason": "sync-load diagnostic: load contrast is not a maintenance or promotion comparison; this schema is not a production gate input"
  },
  "cells": [ /* four cells per repeat */ ],
  "repeats": [ /* launch order and non-rankable comparisons */ ],
  "controls": [ /* work, oracle and load validity */ ]
}
```

Each successful `cell.load` object contains the canonical load keys:

```json
{
  "file": "/abs/or/identically/rooted/load-repeat0-scan_load_on.bin",
  "prepared_file_bytes": 67108864,
  "op_bytes": 262144,
  "interval_us": 8000,
  "planned": 2048,
  "started_in_window": 2048,
  "completed_in_window": 2048,
  "completed_payload_bytes": 536870912,
  "error": null
}
```

Extra keys include `plan`, `initialization`, `started`, `skipped`, `lost`,
`failed`, `start_first_ns`, `start_last_ns`, `write_ns`, `sync_ns`,
`stop_reason`, `accounting_ok`, `control_identity`, `window_start_unix_ns`,
`foreground_terminal_ns` and `edge_uncertainty_ns`.

Load accounting is explicit:

- `planned` is the slot count for the shared window geometry, identical in both
  arms.
- `started + skipped + lost == planned` for an enabled arm.
- `completed_before_window + completed_after_window + failed == started`.
- `completed_payload_bytes == completed_in_window × op_bytes`.
- `skipped` counts slots missed by more than one interval; `lost` counts planned
  slots not started because admission stopped early. Off reports zero actual
  starts, completions, payload, skips, losses and sync work while retaining the
  prepared sidecar identity and plan.

Sync preparation finishes before `window.start_unix_ns`; both arms use the same
monotonic window epoch. The report exposes the coarse SystemTime alignment
(`prepared_unix_ns`, `window_start_unix_ns`) and a tight reported
`edge_uncertainty_ns` so an external trace checker can match in-window sidecar
syscalls. A sidecar `fdatasync` is real work on a shared host; this study makes
no dedicated-device, raw-device, production, maintenance or SLO claim.

The four-cell launch order rotates by `repeat % 4`. `.ok` reports data-work and
oracle validity, including load accounting and the off-zero invariant, not a
low p99 or a promotion. Every comparison is non-rankable, every cell is
`promotion_eligible: false`, `maintenance_equivalent: false` and `rankable:
false`, and no write gate or production gate may consume this report.

## Workload

Each of the configured paced cycles offers four client operations:

1. one write (`Store::commit`),
2. one pinned latest point (`Selector::Latest`),
3. one bounded range page (8 rows),
4. one durable feed page (32 rows).

Each operation has its own wall-clock offered instant (`paced_interval_us`
apart). Completion latency is measured from that instant to the end of the
product call. If the inline audit page or the separate worker's contention
delays the call, the delay is measured; it is not hidden behind a virtual
clock. Verification runs after the product call and is not part of latency, but
it delays later offers, which then appear as queueing.

Client accounting is `offered_ops = cycles * 4`. A cell stopped by a cap counts
its unserved operations as offered but not completed. Audit pages are never
client operations and never enter the p99.

## Timing classes and raw telemetry

Every attempted operation produces exactly one raw NDJSON evidence row. A row
carries no payload and records three monotonic stamps relative to the window
epoch:

- `offered_ns` — the operation's wall-clock offer instant;
- `product_start_ns` — the instant the product call actually began;
- `product_end_ns` — the instant the product call returned.

The row also records `audit_sample_ns`, the actual instant its audit counters
were read at the operation boundary, so the counters bracket the interval
between consecutive rows instead of being attributed to an unstated time.

From those stamps the row also states the separated classes:

- `completion_ns = product_end_ns - offered_ns` (offered-to-end);
- `queue_ns = product_start_ns - offered_ns` (offer-to-product-start: runner
  preparation, verification/bookkeeping after earlier offers and, for the inline
  arm, audit pages that finished first);
- `product_ns = product_end_ns - product_start_ns` (the product call span).

Rows are checked for monotonic stamp regressions and for
`completion_ns == queue_ns + product_ns`. The report summarises one class per
slot under `client.telemetry.classes`, and keeps the legacy `client.counters`,
`client.completion`, `client.samples_dropped` and `client.verification` fields.

A write row additionally binds the engine phase observations to that exact
receipt: `write.sequence`, `write.writer_acquire_ns`,
`write.durable_commit_ns`, `write.timing_present` and `write.ack_ns`. What the
phases mean:

- `writer_acquire` is time in backend writer acquisition and write-transaction
  configuration inside the product commit path;
- `durable_commit` is time in the backend durable commit call, including the
  flush/sync work that call performs. It is **not** a direct `fsync` syscall
  timer, not a filesystem syscall count and not a device-latency claim;
- `queue_ns` is foreground offer-to-product-start. It is not the backend writer
  wait, and moving work into it is queueing, not shorter durability.

A successful window write with neither phase sample refuses cell eligibility.
A retry enters neither phase and therefore carries neither sample.

## Audit debt age

Debt is the gap between the newest published target and the verified audit
cursor. When `target > audited_through` the oldest unverified ACK is
`audited_through + 1`; otherwise there is no debt.

- A seed row (`sequence <= initial_transactions`) was acknowledged before the
  window, so its origin is the window epoch. Its measured age is a **lower
  bound** on the true age.
- A window row uses the recorded instant of its own verified ACK: the write's
  product end that returned the receipt.
- The sample series is taken at the window epoch, after every handled operation
  and at the frozen window end. `audit.debt_age` reports the exact frozen age
  and the peak of those discrete samples. The peak is sampled, not continuous,
  and says nothing about an unsampled interval. Reading the lane's progress
  observes the same state lock as the worker; it never changes the lane budget,
  page interval or scheduling.
- Zero end debt yields `null` age and sequence. A positive debt whose origin
  cannot be established marks the geometry invalid and refuses eligibility
  rather than inventing zero. `samples`, `max_sample_gap_ns` and the peak all
  belong to the same series, and the largest gap and peak cannot exceed
  `window_end_ns`.

Window `start_unix_ns` and `end_unix_ns` are co-sampled `SystemTime` diagnostics
for aligning a separate traced control. They are coarse and are never used for
latency, sampling or debt age; every measured value uses the monotonic `Instant`
clock only.

## The two audit placements

Both arms take **one explicit `AuditReader` lease** from the same live store.
Both start at `audited_through = 0` with the seeded cut as their first publish,
so they receive the same initial audit debt. Every commit ACK publishes its cut.

- **Inline** drives the reader on the foreground thread between offers. It
  mirrors the product lane's published-cut coalescing, the same `PageLimits`
  (row budget), the same minimum interval between page starts, and the same
  progress fields.
- **Separate** hands the reader to `AuditLane::start(reader, budget)`, a single
  dedicated worker. The foreground only calls `publish(cut)`. The worker
  coalesces published cuts and walks bounded pages toward the newest cut.

The study does not add a second worker, a private queue, a second store or an
extra drain before measurement.

## Measurement point

The audit snapshot is taken as the **first action after the last handled client
operation of the configured foreground window**, before evidence flush, lane
stop or the oracle:

- `audit.audited_through`, `pages`, `decoded_bytes`, `service_ns`, `peak_lag`,
  `in_flight`, `error` come from that snapshot;
- `audit.target_head` is the **actual window-end target sequence** last
  published to the lane (0 when no target exists, which refuses the cell), not
  the expected resulting head;
- `audit.target_present` and `audit.target` record the same fact;
- the separately recorded `audit.lag` is `target_head - audited_through`.

After the snapshot no further cut is published. The lane is then stopped. A
`stop()` can finish one in-progress page; that state is retained only as
`audit_post_stop` evidence and is **never credited** to the window. The oracle
runs afterwards and also does not credit audit work.

## Report contract

Top level:

```json
{
  "schema": "qoredb-audit-study/v1",
  "claim": "none",
  "ok": true,
  "config": {
    "initial_transactions": 256,
    "offered_cycles": 192,
    "ops_per_cycle": 4,
    "audit_rows": 32,
    "audit_interval_us": 8000
  },
  "cells": [ /* one object per cell */ ]
}
```

Each `cells` entry contains the gate fields and the constant
`guard: "qoredb-audit-oracle/v1"`, plus additional evidence:

```json
{
  "repeat": 0,
  "recovery_mode": "scan",
  "lane": "inline",
  "guard": "qoredb-audit-oracle/v1",
  "input_digest": "<64 lowercase hex>",
  "offered_ops": 768,
  "completed_ops": 768,
  "committed": 192,
  "error_count": 0,
  "p99_ns": 1234567,
  "final_head": 448,
  "oracle_ok": true,
  "bounded": true,
  "audit": {
    "audited_through": 448,
    "target_head": 448,
    "target_present": true,
    "pages": 14,
    "decoded_bytes": 14680064,
    "peak_lag": 256,
    "error": null,
    "service_ns": 8123456,
    "debt_age": {
      "oldest_unverified_age_ns": null,
      "oldest_unverified_sequence": null,
      "peak_sampled_oldest_ns": 1000000,
      "samples": 770,
      "max_sample_gap_ns": 4200000,
      "window_end_ns": 3075000000
    },
    "debt_age_valid": true
  }
}
```

`final_head` is read from the authoritative post-window `Store::info()` head and
cross-checked against `initial_transactions + committed` and the post-oracle
head. `target_head` is the actual target sequence last published to the lane at
the window-end snapshot (0 and `target_present: false` when no target exists,
which refuses the cell); it is not copied from the expected final head.

`committed` excludes the seed and is `offered_cycles` for a valid cell;
`final_head = initial_transactions + committed`. The audit object additionally
retains `events`, `in_flight`, the last published `target`, `lag` and the
`debt_age` sample object. The cell also retains `audit_at_window_end`,
`audit_post_stop`, client class counters, `client.telemetry` (per-class queue,
product and completion totals, p99 by class, raw-row summary, write-phase
completeness and the
audit sampling series), completion percentiles, read-verification counts, store
head/event totals, oracle checks, seed and window timing (including the optional
Unix diagnostics), and the cleanup result.

The independent goal gate should derive lag from `audit.target_head -
audit.audited_through` and require a meaningful p99 gain **and** comparable or
lower lag. The study itself reports the numbers; it does not convert p99 into a
production claim.

## Correctness and comparison

A cell is eligible only when all of these hold:

- every declared client operation completed;
- `committed == offered_cycles` and the store head equals the resulting head;
- the lane-independent oracle passes;
- the client and audit error counts are zero;
- the audit progress is within the resulting head and its target equals the
  resulting head;
- every successful write carries both writer-acquire and durable-commit phase
  samples;
- raw rows equal the attempted operations with monotonic, derivable stamps and a
  coherent `completion = queue + product` split;
- debt sampling covers at least `completed_ops + 2` boundaries (initial, one per
  handled operation, frozen end), has a nonzero window and sample gap, keeps the
  peak and largest gap within the window, and reports null age and sequence
  exactly when end debt is zero;
- the cell respected its declared seed, window and oracle wall caps and
  operation/byte caps;
- a p99 was sampled.

The post-window oracle is independent of the audit placement. It:

- streams the full committed feed and verifies sequence order, request identity,
  entity, effective time, payload and store identity;
- compares the canonical SHA-256 of the exact encoded input;
- checks every ACK sequence against the committed prefix;
- reads every entity's pinned latest point;
- walks the full bounded range in 8-row pages;
- walks the audit view totals once through `Store::audit_page`.

A pair is `comparable` only when both cells are eligible and share the repeat
digest. Wrong results, backlog, cap stops and audit failures are retained but
not ranked. `p99_gain_ns` is left minus right; `audit_lag_gain` is right minus
left. They are descriptive.

## Caps and deadline arithmetic

The offered plan span is `offered_ops * paced_interval_us`. With defaults,
`768 * 4 ms = 3.072 s` per cell.

`--max-wall-ms` bounds seeding, the foreground window and the oracle
**separately**. If it is not supplied, the default is derived as:

```text
seed allowance   = initial_transactions * 12 ms
plan allowance   = 2 * offered_ops * paced_interval_us / 1000 ms
oracle allowance = initial_transactions * 3 ms + 5 s
default wall     = max(30 s, seed + plan + oracle + 30 s), capped at 3600 s
```

The byte cap (`--max-write-bytes`) must cover the planned window payload and is
checked before work. The operation cap (`--max-client-ops`) must cover
`offered_ops`. Evidence is one raw row per attempted operation and is capped per
cell; a capped, dropped, errored or line-count-mismatched evidence file makes the
cell ineligible and `bounded: false`. The A04 profile passes
`--max-evidence-bytes 16777216`. Without `--no-evidence`, the in-memory latency
series must also admit every served operation without dropping a sample; the
fixture plan is checked against that cap before work. Estimated peak bytes are an
arithmetic study bound (history, cache and fixed overhead), not physical or
device usage, and are checked against a 1 GiB study budget.

Measured cell roots are removed as each cell completes, only while the
directory and sole `store.qdb` identities still match. `--cleanup` removes only
the evidence files and workspace this invocation created, and only while their
identities still match. No owner data and no unknown path is touched.

## Running it

Repository tests (tiny cells only):

```sh
direnv exec . cargo test -p qoredb-cli --bin qoredb-audit-study
direnv exec . cargo test -p qoredb-cli --test audit_study
```

A tiny smoke run:

```sh
direnv exec . cargo run -p qoredb-cli --release --bin qoredb-audit-study -- \
  --initial-transactions 16 --payload-bytes 4096 --entities 4 \
  --paced-cycles 12 --paced-interval-us 4000 --audit-rows 4 \
  --audit-interval-us 2000 --repeats 1 --base /tmp/opencode --cleanup --pretty
```

The declared evidence profiles (192 paced cycles, four matched repeats, fixed
32 KiB payload geometry):

```sh
direnv exec . cargo build --release --locked -p qoredb-cli --bin qoredb-audit-study
lab=$(mktemp -d /tmp/opencode/qoredb-audit.XXXXXX)
target/release/qoredb-audit-study \
  --initial-transactions 256 --payload-bytes 32768 --entities 32 \
  --paced-cycles 192 --repeats 4 --base "$lab/8" > audit-8.json
target/release/qoredb-audit-study \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 192 --repeats 4 --base "$lab/64" > audit-64.json
```

The 8 MiB profile uses 256 seed transactions; the 64 MiB profile uses 2048.
Both use 192 cycles x 4 operations, four repeats and the same audit budget
unless an option overrides it.

The A04 observer profile is 2048 seed transactions x 32 KiB (64 MiB), 1024
paced cycles (4096 offered operations), 4 ms between operations, 32-row audit
pages every 8 ms, four repeats and a 16 MiB evidence bound:

```sh
target/release/qoredb-audit-study \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 1024 --paced-interval-us 4000 --audit-rows 32 \
  --audit-interval-us 8000 --repeats 4 --max-evidence-bytes 16777216 \
  --base "$lab/a04" > audit-a04.json
```

## Limits

- Synthetic wide-ASCII payloads; not the owner's corpus and not a multi-PB
  measurement.
- Uncontrolled OS page cache and filesystem allocation; no cold-cache control.
- No device-level or cgroup I/O byte counters.
- `durable_commit` is the product backend durable phase, including that call's
  flush and sync work. It is not a direct `fsync` syscall timer, not a syscall
  count and not a device barrier measurement. Foreground offer-to-product-start
  queueing is reported separately and is not durability work.
- Audit debt age is a sampled lower bound from discrete operation-boundary
  samples, not a continuous maximum; unsampled intervals are not claimed.
- Window Unix timestamps are coarse alignment diagnostics, never the latency,
  sample or debt clock.
- Raw evidence rows carry no payload or request identity.
- One explicit audit lease and one worker; no parallel maintainers.
- No injected crash, no recovery-mode selection under failure (that is the
  recovery study), no compaction and no device scrub.
- p99 is a local paired observation, not a production latency or SLO.
- The 8 MiB and 64 MiB profiles are bounded evidence points, not a capacity
  curve or a joint qualification of the nine product goals.
