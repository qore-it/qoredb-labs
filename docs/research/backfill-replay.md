# Replaying the populated-store comparison

This is a Labs-only, generated black-box screen. `bench-backfill` runs
the ordinary `qoredb` binary as a subprocess on fresh local stores.
It does **not** attach to an installation, use a peer build, or change
service defaults. Read the [decision protocol](backfill-protocol.md)
before running. The older [maintenance benchmark](../maintenance-benchmark.md)
is a separate small, closed-loop test.

## Run

Use a trusted Linux builder, a private test volume and a short absolute
path. The parent of each `FRESH` must already exist, be canonical,
owned by the current UID and mode `0700`. Keep all stores and results
outside both checkouts. Provide an independently retained SHA-256 pin
for the built product as `PIN`. The tool starts one service at a time
and requires its store identity and maintenance settings to match.
Commands from the Labs root are the same in Nushell and Bash:

```sh
cargo build --locked --offline --release -p qoredb-cli --bin qoredb -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals bench-backfill --bin target/release/qoredb --bin-sha256 PIN --work FRESH --rate 600 --seconds 2 --json
```

Use the two-second run to check the harness, not to decide the policy.
For the experiment use a **different** new path for each combination of
`--rate 600` and `--rate 1200` with `--order forward` and `--order reverse`.
`--seconds` defaults to 24 (allowed: 2–32). Do not run them in parallel
on a shared volume. The trial budget is 1,800 s per invocation, including
up to 360 s per final drain. Allow shutdown and process cleanup outside
this budget. Admission requires 32 GiB free plus 18 times the logical
bytes of one completed arm. This is a safety check, not a sizing claim.

## What happens

One prefix of 4,096 transactions (204,800,000 logical bytes) is ingested,
indexed through 16, audited, backed up and verified. Every arm restores
the same snapshot, including store ID, and checks its physical hash
before opening. Coverage can advance between service startup and the
first sample. See the actual `initial_debt`; never interpret the
offline control's prebuild time as concurrent work.

The generator rotates two-put payloads of 1, 2, 3, 6, 12, 24, 96 and
256 decimal kB with eight distinct writer namespaces. Every fifth
request reuses a hot set of 32 pairs per writer; every seventh event
timestamp is 600 seconds late. The mean is exactly 50 kB per transaction
over each group of eight. Payloads contain deterministic alphanumeric
padding and markers, not representative documents.

At time zero the client has already opened and checked its connections.
Live write number `i` is due at `floor(i × 1,000,000 / rate)` µs.
Each writer issues one request at a time, so backpressure appears in
scheduled-to-issue delay. A point reader checks a recent acknowledged
pair member at its exact cut 20 times/s. A second reader alternates a
historical cut (16) and a fresh main pin, two queries/s each, for a
fixed marker in the first pair. The ranking is over **all** versions,
not just latest state. Even an early hit requires full corpus counts.
Only the specific decoded-byte or examined-work limits while uncovered
count as expected search refusals. They are not valid answers.

After offered work ends, finish the same slots, separately observe the
residual drain, replay one request per writer, and require exact indexed
answers at the historical, prefix and final cuts. Stop the child
cleanly. Rebuild the independent feed digest including version links
and compare it with a full closed-store `release-audit`.

## Inspect

* `plan.json`, `seed.json` and `report.json` bind the experimental
  inputs, seed audit, policies, timing and final audits. Keep their raw
  bytes, including final LF, and private artifact pins. An exit of zero
  means the screen completed, **not** that any policy caught up.
* For each arm `NAME`, `NAME-calls.json` records the durable receipt
  sequence for every input slot and scheduled/issued/completed times
  in µs, plus read cuts and outcomes. `NAME-N.ndjson` retains individual
  writer receipts. `NAME-samples.json` includes maintenance counters,
  per-sample RSS and process high-water RSS, and observed publication and
  text watermarks. The sampling target is every 250 ms. Delayed samples
  are not interpolated. The report pins both JSON traces.
* `load.caller` charges all delay from the scheduled slot through ACK;
  `load.commit` starts at issue. `kept_up` is the engineering write test.
  `online_catch_up` also needs a suffix of observations with no index
  debt, spanning the final second with new publications. It is null for
  the already covered arm. `reads.current` reports whether the queries
  actually succeeded on time. Read timings include refusals and queueing.
  Never infer continuous coverage between samples.
* `boundary_debt` is measured **after** joining all clients, not exactly
  at the last scheduled slot. Compare it with `last_active_debt`,
  `last_active_combined_debt`, `outstanding_at_horizon` and `last_ack_us`.
  `drain_us` starts only at the separate final drain. Use the last sample
  timestamp for time through observed coverage, not just that duration.
* A correctness failure is an error. Preserve `failure.json`, logs and
  partial data, including failed and uncertain attempts. Never reuse a
  work path or resubmit an ambiguous commit. No field qualification,
  physical durability test or authorization follows from this command.

## Check the retained evidence without running the store

Keep the `report.json` pin independently. With `--json`, the raw
benchmark stdout including LF has the same bytes. From Labs, in
Nushell or Bash:

```sh
target/release/qoredb-goals verify-backfill --work DIR --sha256 REPORT_PIN --json
```

The replay uses `report.json`, `plan.json` and the two pinned JSON traces
per arm. It checks the offer inventory, ACK order, work and read clocks,
service identity and coverage, measured and queued debt, and recomputes
the expected ordered feed from the inputs. It compares that digest to
the retained audit, not to an open database. The runner performed the
answer comparisons; the timing trace does not contain every payload.
Neither a hash nor the replay authenticates the recorder.

Keep three questions separate:

1. `kept_up`: did the **scheduled** writes meet the experiment's ACK
   fraction and tail limits? `outstanding` includes work not yet issued.
2. `coverage_confirmed`: did the zero-debt suffix include subsequent
   publication, at least one observation a second before the end and
   another within the final half-second? The replay additionally requires
   zero text debt at the first observation on or after the horizon and no
   observation gap over 500 ms touching the final second. This is a
   conservative **sampled** check, not a new measurement or continuous
   observation. Times are sampled after each status reply. The main cache
   size is requested at launch, not echoed by the readiness protocol.
3. `all_reads_available`: did **every** scheduled point, historical and
   current query finish by the horizon without refusal? `joint_service`
   requires all three checks. The covered control may provide service but
   cannot demonstrate catch-up.

A successful verification means the trace reconciled. A negative outcome
is a valid observation; inspect the separate verdicts.
