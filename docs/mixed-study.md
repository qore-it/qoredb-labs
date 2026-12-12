# MS01 — bounded mixed serving matrix

## Decision

The operator needs a serving path that keeps one writable store responsive while
writes, pinned reads, paged reads, durable feed consumers and bounded
maintenance work share one owner. Before choosing a recovery mode or a
maintenance policy for the local reference, compare the four combinations
on the same fixed-size initial history and the same deterministic offered plan.

`qoredb-mixed-study` is that bounded matrix. It is not a capacity, SLO,
device-cause or production claim. It reads no owner data and creates only fresh
scratch stores under `/tmp/opencode` (or a declared base).

## Predeclared matrix

| Cell | Recovery mode | Maintenance |
| --- | --- | --- |
| `scan_maintenance_off` | `scan` | off |
| `scan_maintenance_on` | `scan` | on |
| `allocator_snapshot_maintenance_off` | `allocator_snapshot` | off |
| `allocator_snapshot_maintenance_on` | `allocator_snapshot` | on |

Every repeat uses one fixture, one seed, one initial byte target, one write
payload size and one arrival plan for all four cells. The launch order rotates
with the repeat number, and the report records the true launch order. A stable
cell name travels with each cell so a rotated matrix cannot masquerade as a
different arm.

## One owner and the offered schedule

One process owns one writable `Store`. All product calls are serialized through
that owner. The study emulates a **queued** load plan; it does not claim network
clients, concurrent readers or parallel read scalability.

Each cycle offers:

1. a cut pin (`Store::pin`),
2. one write (`Store::commit`),
3. a pinned latest point (`Selector::Latest`),
4. a pinned effective-time point (`Selector::EventTime`),
5. one paged range page,
6. one durable feed catch-up page.

The plan is deterministic. `offered_at` is virtual model time. The executor runs
the owner continuously without sleeping: it offers every operation whose arrival
time is at or below `model_now`, services the FIFO front, and advances
`model_now` only by the measured service duration. Therefore:

- `queued = model_now - offered_at`,
- `completion = queued + actual service`,
- an idle gap advances the model clock without a real sleep.

The **paced segment** supplies the declared operation goals. Its queue is bounded
only by the bounded plan, so a single slow operation cannot silently convert a
pace goal into an overflow refusal; its peak backlog and queue latency are
reported. The **burst segment** feeds the same virtual queue at a tighter
interval and enforces the `--max-backlog` overflow cap. Burst refusals do not
change paced goals.

Expected-workload generation is timed as `window.harness_ns`. Evidence encoding
and the harness's own calls run in the same process, so their wall time is
inside `window.wall_ns`; neither is counted as product service time.

During the burst segment, a due offer above the cap is counted as offered but
refused; it is never attempted and never retried. If a wall or write-volume cap
stops the run, queued offers are reported as abandoned and plan entries never
reached are reported as not offered. No work is moved outside the measurement
window without a separate label: seeding and the post-window oracle are timed
separately.

## Maintenance lane

With maintenance on, one bounded `audit_page` runs per cycle in the same owner
between offered operations. It validates entity, history, effective-time and
retry index entries against the authority. It is a serialized audit/scrub-style
page walk, **not** a device scrub; the study runs no compaction and makes no
parallel-lane claim. The report records maintenance ticks, pages, transactions,
events, completed passes, cursor, target head, lag and lag maximum.

## Metrics that stay distinct

The report separates:

- **offered** / **attempted** / **completed** / **errored** / **refused** /
  **abandoned** / **not offered** per operation class;
- **queued**, **service** and **completion** percentiles per class and per
  paced/burst segment;
- **committed** writes and write payload bytes;
- durable feed cursor and lag before each catch-up page, pages and catch-up
  rounds that reached zero lag;
- read verification counts and mismatches for latest, temporal, range and feed;
- logical payload bytes, engine frame bytes, file length and filesystem
  allocated bytes. Device-level and cgroup I/O bytes are **missing** and are
  reported as `null`, never fabricated.

Every operation is written to a capped NDJSON evidence file with its cell,
repeat, cycle, operation class, segment, offered time, queue time, service time,
completion time and numeric expected/observed details. Percentile-only
reporting is therefore backed by retained per-operation rows.

## Correctness and ranking

The post-window oracle:

- checks the persisted recovery mode, head, event count and logical byte count;
- streams the full committed feed and compares every transaction and request
  identity against the regenerated expected workload;
- compares the SHA-256 digest of the exact encoded input prefix;
- walks the audit view once and matches its totals;
- samples exact latest/temporal point responses and a two-page range walk;
- retries the last mixed request and checks deduplication does not advance the
  head.

A cell is eligible for comparison only when its oracle, read verification,
accounting identities, paced goals and declared bounds all pass. A pair with a
correctness mismatch is **not ranked**; the failure is retained. Rankings are
descriptive and use completed client operations per owner service second, with
maintenance service included in the denominator so an on cell cannot gain from
its own maintenance pages.

## Caps

Defaults are sized for a small local run:

- initial history 8 MiB / 512 commits / 32 entities,
- 192 paced and 24 burst cycles,
- 10,000 µs paced and 50 µs burst offer intervals,
- burst backlog cap 64 operations (the paced queue is bounded by its plan),
- 512-byte mixed write payloads,
- 120 s wall per cell (applied to seeding and to the measured load window),
  64 MiB committed write volume,
- 16 MiB evidence per cell, 50,000 retained samples per latency series,
- 64 MiB engine cache.

The 8 MiB default peaks around 152 MiB estimated (initial history, cache and
fixed overhead) and is well under the 512 MiB declared study estimate cap and
the 1 GiB local budget. Measured cell roots are removed as each cell completes,
so peak disk is one cell plus retained evidence. An option-level estimate
refuses configurations above the declared study budget.
`--cleanup` removes only the evidence files and workspace this invocation
created, and only while their file identities still match.

## Running it

Repository tests (small cells only):

```sh
cargo test -p qoredb-cli --bin qoredb-mixed-study
cargo test -p qoredb-cli --test mixed_study
```

A small realistic run:

```sh
cargo run -p qoredb-cli --release --bin qoredb-mixed-study -- \
  --initial-mib 1 --initial-batches 64 --entities 8 \
  --paced-cycles 16 --burst-cycles 4 --repeats 2 \
  --base /tmp/opencode --cleanup --pretty
```

The measured local matrix, repeated for counterbalance:

```sh
cargo build --release --locked -p qoredb-cli --bin qoredb-mixed-study
lab=$(mktemp -d /tmp/opencode/qoredb-mixed.XXXXXX)
target/release/qoredb-mixed-study \
  --initial-mib 8 --initial-batches 512 --entities 32 \
  --paced-cycles 192 --burst-cycles 24 --repeats 4 \
  --base "$lab" > "$lab/mixed-8.json"
target/release/qoredb-mixed-study \
  --initial-mib 64 --initial-batches 2048 --entities 32 \
  --paced-cycles 192 --burst-cycles 24 --repeats 4 \
  --base "$lab" > "$lab/mixed-64.json"
```

For a larger authorized profile, keep the same per-cell caps and raise
`--initial-mib`/`--initial-batches` only within the estimated peak budget, or
raise the paced interval if the owner cannot meet paced goals. Do not reuse
owner data in this study as written; a future profile can be expressed as an
authorized export fixture, but no owner export is read now.

## Local smoke observations

These are small local verification runs, not the release matrix. One Linux host,
uncontrolled OS/filesystem cache, one or four repeats as noted. All cells were
eligible, every oracle and control passed (`ok: true`), and measured cell roots
were removed.

| Profile | Wall | Peak RSS | Cleanup | Result |
|---|---:|---:|---|---|
| 8 MiB / 512 batches, 192 paced + 24 burst, defaults | 26.4 s | 15.0 MiB | roots per cell + workspace removed | 4/4 eligible; head 716; 72 burst refusals per cell; paced backlog peak 1–2 |
| 8 MiB / 512 batches, defaults, 4 repeats | 107.5 s | 21.5 MiB | roots per cell + workspace removed | 16/16 cells eligible; each cell once in each launch position; all controls pass |
| 64 MiB / 2048 batches, 16 paced + 4 burst, 20 ms pace | 75.2 s | 52.8 MiB | roots per cell + workspace removed | 4/4 eligible; head 2068; logical 67,119,104 B; file allocated ≈134.9 MB |

The 64 MiB smoke cells reported 185.6 MB file length in `Scan` and 202.4 MB in
`AllocatorSnapshot`, with filesystem allocation about 134.9 MB in both. Those
are filesystem and engine views, not device bytes. The separately pinned
[P02 release matrix](studies/pilot-002.md#mixed-service-observations) fixes seed payload per
commit, reports both recovery modes with audit on/off, and keeps the operation
evidence.

## Limits

- Synthetic wide-ASCII payload profile, not a multi-PB measurement and not the
  owner's corpus.
- Uncontrolled OS page cache and filesystem allocation; no cold-cache control.
- No device-level or cgroup byte counters.
- No injected crash: recovery-mode selection under failure is measured by
  `qoredb-recovery-study`, not here.
- No network clients, concurrent readers, compaction or parallel maintenance.
- The queue is an offered-plan model, not a kernel or network scheduler.
