# Replaying the bounded live handoff

[Decision protocol](handoff-live-protocol.md) ·
[Prior fixed-rate control](backfill.md) ·
[Generated workload and store checks](backfill-replay.md)

This comparison uses **a private test executable**, not an operator
mode. There is no handoff flag on `qoredb serve`. The ordinary Labs CLI
builds the seed and runs backup, restore and closed-store audits. The
same optimized engine test executable serves both arms. Use the Labs
checkout only. Do not provide an installation or any live store.

## Build and identify

Run from the Labs root. Commands are identical in Nushell and Bash.
Build the two tools and the engine library test harness:

```sh
cargo build --locked --offline --release -p qoredb-goals --bin qoredb-goals -p qoredb-cli --bin qoredb
cargo test --locked --offline --release -p qoredb --lib --no-run --message-format json
```

Use the unique `compiler-artifact` for target `qoredb` with
`profile.test: true` and a non-null `executable` in the second
command's output. Keep that file as `LAB_SERVER`. Keep separate trusted
SHA-256 pins for it (`SERVER_PIN`), `target/release/qoredb` (`CLI_PIN`)
and the runner. Avoid rebuilding in place while a comparison is active.

`bench-handoff` invokes exactly the ignored engine fixture
`service::maintenance::handoff_lab::serve_trial`. Do not launch it by
hand. The runner passes a single JSON object via private stdin, checks
the ready marker, server PID, socket, store, cache and options, and
requires successful shutdown and socket removal. The fixture checks the
private work directory, expected arm, generated plan, seed ID, head,
events, payload and partial coverage before serving. Its one-shot
selection and timing hook are under `cfg(test)`. Neither the operator
readiness message nor `maintenance` gains any fields.

## Measure

Use separate short, absolute, nonexistent paths under an owned `0700`
parent on a disposable Linux volume, outside both checkouts. Observe
the [space and timeout rules](backfill-replay.md#run). Use a 4 s smoke
run first and preserve failures. Example, in Nushell or Bash:

```sh
target/release/qoredb-goals bench-handoff --bin target/release/qoredb --bin-sha256 CLI_PIN --test-server LAB_SERVER --server-sha256 SERVER_PIN --work FRESH --seconds 4 --pattern wave --order forward --json
```

The full runs take `--seconds 32`, `--pattern wave|pairs`, `--order
forward|reverse`. Use the [predeclared sequence](handoff-live-protocol.md#held-out-load)
and new work paths. Do not run arms concurrently. `fast` is the 16/1
control; `refresh` is the same worker with one bounded replacement
per eligible batch. Both pay for observing the writer head. The normal
three-arm `bench-backfill` contract is separate and unchanged.

The measurement command checks correctness and records data. Its zero
exit alone is **not** the comparison verdict. Keep the original compact
JSON stdout with its LF (identical to `report.json`) and retain its
digest independently. The new `NAME-work.json` file for each arm
supplements `NAME-calls.json`, `NAME-samples.json` and `plan.json`.
Keep all of them private.

## Verify without opening a store

```sh
target/release/qoredb-goals verify-handoff --work DIR --sha256 REPORT_PIN --json
```

The verifier replays scheduled arrivals including ties, coverage, replies,
refusals and the full ordered digest. It checks the sidecar by following
each prepared snapshot and installed prefix, independent row and byte
bounds, exact refresh eligibility and worker counter totals. A residual
drain after the horizon cannot establish online coverage.

* `outside_prepare_ns` counts all first-pass analyses, including
  `discarded_prepare_ns`. `writer_wait_ns` starts after that work.
  `writer_hold_ns` is measured from guard acquisition through release.
  It **includes** selection, replacement analysis, discarding the
  superseded candidate, installation and service accounting. Do not
  add `refresh_select_ns` or `install_ns` to it again.
* `installed_bytes` are decoded bytes installed once; `analyzed_bytes`
  also charges discarded analysis. Counters are for text batches over
  the complete process, including startup and any final drain. Detailed
  events are buffered in memory and written after the service exits.
* `closed_at` is a transaction position, not a timestamp. A current
  search pinned beyond this closing position must already be covered.
  A search pinned earlier may use the index or be refused. Report refusals
  separately; indexed success at one pin does not imply other pins
  were covered. The sampled suffix and subsequent publications decide
  whether the handoff occurred during continuing arrivals.
  In particular, the last **background** head need not equal the last
  **store** head: once coverage is complete, later transactions advance
  the index atomically without creating more background batches.
  Replay matches every sample's worker cursor, installed rows, bytes
  and preparation time against the corresponding event prefix. Before
  closure that prefix sets the watermark; afterwards the store head does.
  It bounds current pins by completed ACKs and issued slots and checks
  pre-search coverage against surrounding observations. Those bounds do
  not identify the exact instant of a concurrent publication.
* `comparison.useful_handoff` is a **per-pair** experimental discriminator.
  Inspect `reasons`, `uninterrupted_reads`, `joint_service`, queueing,
  lock tails and both arm orders. A smoke run never qualifies. No
  result is a change to an installation, source selection or field gate.
