# D065 dispatch replay and report guide

Reproduce the finite dispatch study from [the protocol](dispatch-protocol.md) and [frozen plan](dispatch-plan.json). It
tests local dispatch under D047 InlineSeal. It does not establish production service capacity, independent hardware,
representative demand or deployment approval. Results and decision are in [dispatch-065.md](dispatch-065.md) and
[dispatch-065.json](dispatch-065.json); this page covers commands, pins and checks.

## Pins and trust boundary

* Plan bytes hash to `ecdb287613b260733ddc74edc83286096a4846cf1482a3241ad304ce52b77171` (reported `plan_sha256`); embedded
  `protocol_sha256` is `affacd45620137926d7a28fc9b4a4075f0c4ede91f30ee8baae03c41048254a9`.
* `prices_sha256` is `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`, the compact D063 finite-prices
  report from [finite-replay.md](finite-replay.md) (also `evidence_sha256` in [finite-063.json](finite-063.json)); not
  decision or summary bytes.
* `upstream_sha256` is `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`, the compact D064 upstream-study
  report from [upstream-replay.md](upstream-replay.md); not [upstream-064.json](upstream-064.json) or summary bytes.
* Retained D065 run: `matched/report.json` is `5791318b9eaf3cce0a95086677048df4397c36f6cdae9139af37f02249d3234b` (36
  `matched/wave-NNN.json`); deterministic `space.json` is
  `4a90458659d2f78a1a6ae90dff82d300392c6f88472526bdeea9914321fa40b3`; final `receipts.json` (`verify-dispatch/v1`,
  `verified: true`) is `15158105f3af20d900e73851f8ef6a267ca5857f6a81d092e81b0e45c1913a8f`, with
  `report_sha256=5791318b...`, `space_sha256=4a904586...`. Digests identify bytes, not provenance or permission.
* The retained reference binary was `af8e0776080e3485f98588d2a715d2bc352127339f85e05ac51134c1adfdf4b4`
  and the final checker `c633d6906761fb4161fa664c7854dc7895d83647f9bfc4b1db2c2b64ba28e7f3`.
* [Receipt validation](../../crates/goals/src/convergence/dispatch/receipt.rs) checks both prior reports, embedded
  plans/protocols, linked clocks, scan rows, false flags and route joins;
  [the CLI](../../crates/goals/src/order_check/dispatch.rs) and [usage text](../../crates/goals/src/usage.rs) define the flags.

## Recompute the envelope and run a fresh experiment

Replace uppercase placeholders literally (not environment variables). `PRICES_JSON` and `UPSTREAM_JSON` are the pinned
compact reports above; `FRESH_RUN`, `FRESH_SPACE.json` and `FRESH_VERIFY.json` are separate fresh non-existent paths.
These lines are identical in Nushell and Bash:

```sh
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals dispatch-space --plan docs/research/dispatch-plan.json --prices PRICES_JSON --upstream UPSTREAM_JSON --out FRESH_SPACE.json --json
target/release/qoredb-reference dispatch-order --generated FRESH_RUN
sha256sum FRESH_RUN/report.json
target/release/qoredb-goals verify-dispatch --plan docs/research/dispatch-plan.json --prices PRICES_JSON --upstream UPSTREAM_JSON --bin target/release/qoredb-reference --work FRESH_RUN --sha256 REPORT_SHA256 --out FRESH_VERIFY.json --json
```

Record the producer's digest separately, check `sha256sum FRESH_RUN/report.json` against it and substitute that pin for `REPORT_SHA256`. Never reuse retained `5791318b...` for a
fresh run because timed samples change bytes. `dispatch-space` is deterministic and must reproduce `4a904586...`;
`verify-dispatch` has no `--space` flag, recomputes it and reports `space_sha256`. Both commands reject existing or
symlinked `--out` paths and write compact bytes with `sync_all`; with `--out`, stdout is a short result carrying output
`sha256`; without `--out`, `--json` prints the full report. Keep the run binary for verification: `--bin` (<=256 MiB) is
pinned to report `binary_sha256`. `dispatch-order --generated` creates its directory, genesis, seed, histories, wave
traces and `qoredb-reference/dispatch-order/v1` report. Exit zero/`verified: true` means calculation or verification
completed, not qualification.

For an existing trial skip `dispatch-order`. In the verification command use the retained directory, original
executable and independently saved pin, with a fresh output path. The verifier reads the pinned evidence but
does not run the producer, write to its stores or issue client requests.

## Schedule, measured phases and clocks

* `dispatch::schedule()` creates 36 trials: six repeats × three modes (`Guarded`, scalar `Reply`, pending `Reply`) × two
  arms (`Scoped`, `Resident`). Modes rotate left each repeat; odd repeats reverse arm order. Each trial elects term 2 with
  two local Complete voters (member 2 unavailable), runs three eight-position InlineSeal windows (25 cuts) and reopens at
  term 3, checking cuts, head and views. Adjacent samples are matched pairs with equal records, fanout digest, mode and
  repeat, and opposite arms.
* Guarded keeps early local calls; scalar Reply never groups its caller. Later pending Reply windows keep the caller's
  Observe/View pattern, while the seven starts after Observe share Inspect; pricing removes six shared rounds only for
  `Reply:1`/`Reply:2`.
* Live fanouts are metered around `Network::scatter`; the
  [independent audit](../../crates/goals/src/order_check/dispatch/audit/live.rs) binds spans to windows. `live_scatter_ns` sums live
  fanout spans; `outside_peers_ns` sums gaps from span begin to first exchange and latest finish to span end; `replay_ns`
  and `replay_cpu_ns` sum probe spans and CPU. `phases` reports `inspect_ns` (sum Inspect spans), `offer_ns`,
  `publish_ns`, `apply_ns` (LearnRun), `longest_ledger_ns` (longest publish ledger interval) and probe-entry/exit gaps.
  Audit requires `offer+publish+apply+inspect == live_scatter_ns`, `publish >= longest_ledger > 0`, entry+exit `<=
  replay_ns`, and no phase overlap.
* Window times use previous window end (initially `history.start_ns`): `late_inputs = inputs - from`, `preparation =
  launched - inputs`, `acceptance_and_apply = ack - release`, `through_ack = ack - from`, `through_read = read - from`,
  `drain = flushed - read`, `complete = end - from`. Trials report `setup = ready - launch`, `election = elected - ready`,
  `early_inputs = start - elected`, `through_drain = drained - start`, `reopen_ns`, `probe_setup = replay_ready -
  replay_begin` (decoding/prepare and resident startup), `probe_wall = replay_end - replay_ready` (replay and worker
  join).
* Wall time uses monotonic `Instant` per link and replay. Process CPU uses `CLOCK_PROCESS_CPUTIME_ID` once around live
  execution (before first window start through drain) and once around each probe scatter. These are in-process
  observations, not attested hardware time. Audit requires ordered phases within 120,000,000,000 ns and CPU samples in
  `1..=128 * LIMIT` ns.

## Replay, pricing, early/late summaries and links

* [Tape replay](../../crates/reference/src/dispatch_order/tape.rs) decodes live exchange strings into typed
  packets/responses (exact JSON roundtrip, member agreement, member 2 absent), orders members ascending and runs each
  fanout through the same Scoped or Resident path. `Wire` returns each already-available response once; replay adds no
  service, storage, latency or useful ACK and never feeds a live decision. Its `frames_sha256` must equal the sorted live
  frame digest; each member gets one job inside its probe span (`begin < end`); probe spans are strictly ordered. This
  optimistic slice is not a hardware lower bound or additive decomposition of live time.
* Per window, `budget_ns = useful * 8` from the oracle image, label `"{shape:?}:{ordinal}"`; live `rounds` must equal
  `turns` (grouped rounds for pending, otherwise before grouping), `useful`/framed bytes are checked and peak frame `<=
  65536`. At 50 and 100 Gbit/s: `wire_and_caller = wire_ns + caller_ns`; `free_service = replay_ns + wire_and_caller`;
  `fixed = free_service + base_local_ns`; `original = fixed + 4000 * turns + 32000`; `shorter_flight = fixed + 2000 *
  turns + 32000`; `remaining_device = budget - (fixed + 4000 * turns)` when nonnegative else null. These fitted quotes are
  not an additive live decomposition.
* All three windows remain in `samples`; `later` summaries and paired wins use windows 1–2 only, giving 12 windows per
  arm (six repeats × two), while window 0 stays visible as the early window. `median_early_input_ns` is trial
  election-to-start latency; `median_late_inputs_ns` is between-window input delay. Medians sort and take the integer
  floor midpoint of central values (`u64::midpoint`; indices 5 and 6 for 12 windows), and medians are never subtracted
  into a new score.
* Each arm's later `links` array has 50 and 100 Gbit/s entries counting windows where `free_service`, `original` and
  `one_us_flight` (`shorter_flight`) fit budget. `replay_alone_fits` counts `replay_ns <= budget`; `replay_cpu_fits`
  counts `ceil(replay_cpu_ns / budget_ns) <= 4`; `live_read_fits` and `through_drain_fits` test `through_read` and
  `complete`; global `live_fits` tests `complete <= budget`. Paired resident strictly-lower wins over 12 later windows are
  ordered `[replay, outside_peers, through_read, complete]`, ties ignored, requiring first-arm counts `[3,3]` per mode.
* Retained `receipts.json`: 36 histories, 108 windows, 828 rounds, 10,030,152 framed bytes, 1,495,296 useful bytes, peak
  frame 19,148, `live_fits: 0`. Resident faster later counts: guarded `[12,12,11,9]`, reply `[12,12,12,10]`, pending
  `[12,12,8,9]`; every `first` is `[3,3]`. Resident later `replay_alone_fits/replay_cpu_fits`: guarded 10/12, reply 0/12,
  pending 12/12; Scoped 0/0 for all. Resident free-service fits at 50/100: guarded 8/10, reply 0/0, pending 4/12;
  `original` and `one_us_flight` fit zero everywhere.

## Deterministic space, CPU/memory calculations and reservations

* `dispatch-space` emits `qoredb-goals/dispatch-space/v1`: plan echo, `plan_sha256`, five D064 cold route/service
  `controls`, linked `clocks` (`dispatch-envelope/v1`), false qualification/hardware/deployment flags, assumptions,
  `additional_cpu_contexts: 4` (caller plus three lanes) and `additional_reserved_bytes: 4 * 2097152 + 6 * 65536 =
  8781824` (four 2 MiB stacks, six 64 KiB frame buffers; excludes allocator/kernel memory). Plan pins 3 workers, 1
  admitted round, 6 repeats, 2 MiB stacks and 64 KiB frames.
* Controls join five D064 foreground paths (direct separate/shared-100, one-cycle shared-50, two-fixed shared-100,
  one-cycle common-cut). Per retained D064 frontier point `[capacity_pct, owners, lanes]`, `cold_peak_memory_bytes` is max
  over seven scenarios of model memory plus `owners * lanes * scratch_bytes`; `combined_memory_bytes` adds the
  reservation; `memory_fits` compares it with the inherited resident budget; `max_endpoint_work_per_rate_block` is the
  largest D064 endpoint traffic CPU operation count. Empty allocations are explicit; endpoint byte work is not CPU
  nanoseconds.
* Envelope axes: schedules `scalar`/`group7`, flight 0/500/1000/1500/2000 ns, device 0/16000/32000/646641 ns, local
  0/50/100%, original round 4000 ns, 6 grouped saved rounds. Its 14 scan rows are the ten captures (`Open:0..2`,
  `Guarded:0..2`, `Reply:0..2`, `Abandon:0`) plus `steady:0:0`, `steady:0:1000`, `steady:1:0`, `steady:1:1000`. Only
  dependent `Reply:1`/`Reply:2` have `saved_ns: 24000`, `caller_ns: 16000`. `base_local_ns = fixed_ns - (wire_ns +
  caller_ns + 4000 * rounds_before_grouping * count)` and `local_ns(pct) = ceil(base_local_ns * pct / 100)`.
* Per rate, 30 persistence, 24 flight and 120 dispatch entries solve `base + unit * x <= budget_ns` over all rows:
  persistence bounds device time (unit `count`), flight bounds one-way flight (unit `2 * rounds * count`) and dispatch
  bounds added work per round (unit `rounds * count`). Each reports integer maximum, `next_ns = max + 1` failing
  neighbour, `first_failing_row` and witness; `null` means infeasible even at zero. `recorded`/`submitted` cross-check
  D063 ceilings and D064 clocks; zero-work cases are hypothetical flags.

## Safety, what verification proves, and limits

* The [resident service](../../crates/engine/src/quorum/service/resident.rs) has an admission mutex with `try_lock`, three
  one-slot lanes with scoped workers, and joins on drop. Concurrent scatter returns `Failure::Unavailable`; busy `send`
  returns no response; a disconnected reply channel makes scatter `Unavailable`. An absent peer is a distinct empty slot.
  No second caller queues and no dropped
  answer is reused. Grouping in [interactive service](../../crates/engine/src/quorum/service/interactive.rs) closes
  membership at entry, requires identical views, returns no partial vector and keeps each checked read.
* `verify-dispatch` requires canonical report bytes (<=4 MiB) at the pin, matching binary pin, exact 36-case schedule, 36
  wave traces pinned to `history.wire_sha256` (<=2 MiB each), oracle histories/cuts/records/useful bytes, independent
  trace/round/replay audits, paired-arm equality, balanced first order, frame cap and price arithmetic, and recomputes the
  deterministic space. Caps include 64 KiB plan, 4 MiB prior reports, 256 KiB envelope and 4 MiB result.
* It cannot prove trustworthy hardware/processes, unperturbed clocks, power-cut safety, representative workload,
  independent hardware, real flight/storage/service latency or deployment authorization. Only live histories decide;
  replay excludes decoding, startup, local reads, voter work and storage and is not a hardware lower bound. All four
  qualification/representative/hardware/deployment flags stay false; `verified: true` proves only these finite consistency
  and safety checks passed.
