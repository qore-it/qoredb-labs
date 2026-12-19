# D066 owner replay and report guide

Reproduce the finite D066 owner-round study from [the protocol](owner-protocol.md) and [frozen plan](owner-plan.json).
The prepared replay of D065 fan-outs makes no live decision. Three **separate** generated histories exercise the live quorum.
Results and decision are in [owner-066.md](owner-066.md) and [owner-066.json](owner-066.json); this page covers
commands, pins, formulas and report fields. Exit zero or `verified: true` means finite checks passed, not qualification.

## Pins and trust boundary

* Plan bytes hash to `ccb7ee8ca6da42ca03def6ae36af272d6ae4c886c7c4365f78dd39678b156d50` (`plan_sha256`); embedded `protocol_sha256` is `ba9555ae679f639df1efa87e4a9c3150b6b86f6c7e24a317811e74f60a93b47c`.
  Plan pins 16-byte ticket wire tag, 65536-byte frame, 4096-byte descriptor, 4 contexts, 3 members, 1 active round, 5000 ms timeout, 6 repeats and `qualification_evidence: false`. Digests identify bytes, not provenance or permission.
* `prices_sha256` is `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`, the compact D063 finite-prices report from [finite-replay.md](finite-replay.md); not [finite-063.json](finite-063.json) (`e7de5b87...`).
* `upstream_sha256` is `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`, the compact D064 upstream-study report from [upstream-replay.md](upstream-replay.md); not [upstream-064.json](upstream-064.json) (`a2ff0177...`).
* D065 inputs: deterministic `space.json` is `4a90458659d2f78a1a6ae90dff82d300392c6f88472526bdeea9914321fa40b3` (`dispatch_space_sha256`); retained source `matched/report.json` is `5791318b...`; original dispatch reference binary is `af8e0776...`; verified dispatch receipt is `15158105...`. D065 commands are in [dispatch-replay.md](dispatch-replay.md).
* Retained D066 under `/tmp/opencode/qdb-owner.N6WyK1VE`: `space.json` is `cc3ac3a526854cff1636a9b67116e5bce54ae558f2b12c688bc8646488e9e110`; `measured/report.json` is `61a8ff81812f0e5a83839d818441cdb8b1f0372d36c5098dabc3a8c306b9bf5e`; final `receipt-final.json` is `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70`. Ignore earlier `verified.json`.
* Retained owner producer binary is `/tmp/opencode/qdb-owner.N6WyK1VE/qoredb-reference`, hash `bca4fe267fa9a7596981e7a0c80306252182dcc815ff2a9e48ee0c113ab6ee90`; report `binary_sha256` must equal the exact binary passed as `--bin`. The final checker `goals-final` hashes to `05d6482d5213ebb7f31438a2fc1b714ba6db8c1ef984fb58c23127cc02206f90`. Retained D065 source/bin paths and pins are in `pins.json` beside it. These are local temporary artifacts, not a public archive.

## Fresh and retained workflows

These examples are identical in Nushell and Bash; replace uppercase placeholders literally (not environment variables).
`D063_JSON`/`D064_JSON` are fresh outputs if produced (or existing pinned compact reports); `DISPATCH_DIR` is a complete, separately verified D065 run; `D065_REFERENCE` is its original producer binary; `EXACT_OWNER_PRODUCER` ran `owner-order`.
Use a new path for every `--out` and a new `FRESH_OWNER` directory outside `DISPATCH_DIR`. For a fresh D065 run
follow [its guide](dispatch-replay.md) and substitute its independently captured SHA-256 in all three source arguments below.
Skip the two report producers when reusing pinned D063/D064 inputs.

```sh
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out D063_JSON --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report D063_JSON --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --json
target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices D063_JSON --out D064_JSON --json
target/release/qoredb-goals verify-upstream --plan docs/research/upstream-plan.json --prices D063_JSON --report D064_JSON --sha256 499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d --json
target/release/qoredb-goals verify-dispatch --plan docs/research/dispatch-plan.json --prices D063_JSON --upstream D064_JSON --bin D065_REFERENCE --work DISPATCH_DIR --sha256 5791318b9eaf3cce0a95086677048df4397c36f6cdae9139af37f02249d3234b --out FRESH_DISPATCH_VERIFY.json --json
target/release/qoredb-goals owner-space --plan docs/research/owner-plan.json --prices D063_JSON --upstream D064_JSON --out FRESH_SPACE.json --json
target/release/qoredb-reference owner-order DISPATCH_DIR 5791318b9eaf3cce0a95086677048df4397c36f6cdae9139af37f02249d3234b FRESH_OWNER
sha256sum FRESH_OWNER/report.json
target/release/qoredb-goals verify-owner --plan docs/research/owner-plan.json --prices D063_JSON --upstream D064_JSON --bin EXACT_OWNER_PRODUCER --work FRESH_OWNER --sha256 REPORT_SHA256 --dispatch DISPATCH_DIR --dispatch-bin D065_REFERENCE --dispatch-sha256 5791318b9eaf3cce0a95086677048df4397c36f6cdae9139af37f02249d3234b --out FRESH_VERIFY.json --json
```

Record `owner-order`'s printed `sha256` separately, check `sha256sum` against it and substitute that new pin for
`REPORT_SHA256`; never reuse retained `61a8...` for a fresh run because timed samples change bytes. `owner-space` is
deterministic and reproduces `cc3ac3...`; `verify-owner` has no `--space` flag and recomputes it in `space_sha256`.
Both reject existing or symlinked `--out` paths and write compact bytes with `sync_all`. With `--out` stdout
includes the digest and summary. Without `--out`, `--json` prints the full report; omit both flags for a pretty summary.
`owner-order` creates its directory, genesis, seed, live histories and `report.json`; keep the exact producer binary.
For the retained trial run only `verify-owner` with the final checker, retained `measured`, `/tmp/opencode/qdb-owner.N6WyK1VE/qoredb-reference`,
`DISPATCH_DIR=/tmp/opencode/qdb-voter.GMHXCu2o/matched`, `D065_REFERENCE=/tmp/opencode/qdb-voter.GMHXCu2o/qoredb-reference`, D063/D064 from `pins.json`, fresh `--out`.
Retained final `receipt-final.json` hashes to `0e4c19...` (`verified: true`, `report_sha256=61a8ff...`, `space_sha256=cc3ac3...`, `binary_sha256=bca4fe...`, `dispatch_sha256=5791318b...`, `dispatch_receipt_sha256=15158105...`); earlier `verified.json` is superseded.

## Experiment, schedule, controls and timing

* The owner schedule takes each of D065's 18 `Resident` samples and runs four arms (`Resident`, `Polled`, `Serial`,
  `Ready`) for 72 samples: 6 repeats × 3 modes (`guarded`, scalar `reply`, pending `reply`) × 4 arms. Arm order rotates
  and reverses to balance first order (`[3,3]` per mode). Resident parks a scoped worker per member; Polled uses three
  active peer endpoints, fixed submission/completion credits and one coordinator; Serial sends blocking one by one;
  Ready gives instant local completion after posting, returns in reverse order. Serial and Ready are diagnostics, not
  independent parallel voters. Each source has three 8-position windows and member 2 unavailable; typed decoded
  fan-outs and `frames_sha256` must match D065, and no response can decide anything. No warm-up exclusions, tuning or
  speed-based sampling.
* Each sample records `decode_ns` (prepare), then `startup = ready - decode`, `execution = finish - ready`,
  `shutdown = joined - finish` and total `process_ns`. Execution includes checks between rounds. In raw rounds
  `register_ns` and `copy_ns` are timestamps. Window totals use **durations**: registration = `copy_ns - register_ns`,
  typed packet creation = `probe.span.begin - copy_ns`, dispatch = `probe.span.end - probe.span.begin`.
  Caller and process CPU measurements bracket all three intervals. Only the current round's packets are copied.
  `paid_ns = register_ns + copy_ns + dispatch_ns`; all arms pay registration and typed packet creation, while D065
  dispatch-only remains optimistic. Audit requires positive phase times, ordered spans, jobs inside spans, serial jobs
  forward and ready jobs reverse, process CPU ≥ sum probe CPU, and exact source fanouts/sends per window: guarded
  `[5,5,5]` sends `[13,13,13]`, reply `[5,14,14]` sends `[13,40,40]`, pending `[5,8,8]` sends `[13,22,22]`.
  Retained totals are 216 windows, 1656 rounds, 4536 jobs (24 samples each of 15/33/21 rounds).
* `owner-space` keeps D064's switch, helper, memory and compute charges, all seven scenarios/calendars, both term loads,
  growth, audit and urgent replacement, and re-prices the five listed D064 foreground controls at shared order rate
  `444470339` B/s (previous `442266950`) with `additional_reserved_bytes = 8806400` (D065 stacks/frame buffers plus
  six 4 KiB descriptors). Accepted: direct separate, one-cycle shared-50, two-fixed shared-100 (9 retained fits).
  Rejected max-caps `[300,8,16]`: direct shared-100, one-cycle common-cut (11 retained no-fit). `changed_failures` and
  `changed_frontier_failures` are 0, `terms_equivalent` true. D064 search is not repeated; a failed maximum proves
  only that point, and supplied order is reserved on shared ingress/fabric, not separate ingress.

## Formula and report reader

* Per link (50/100 Gbit/s) and pending flag, each of 14 D065 charge rows gets a conservative 16-byte correlation tag
  per remote frame (session and round preserving member, including unanswered requests): `tag_bytes = 16 * frames`
  (capture sends 13 or 40, retaining 40 even with 22 pending jobs; steady rows `count * 6`), `tag_ns = frames * ceil(128 / gbps)`, rounded separately.
  `wire_bytes = D065 wire_bytes + tag_bytes`; `wire_and_caller_ns = wire_ns + caller_ns`; `local_ns = base_local_ns`.
  The per-row bound is
  `allowance(flight, step) = budget_ns - (wire_and_caller_ns + tag_ns + local_ns + count * (2 * flight * turns + step))`
  (null when negative), with `turns = grouped_rounds` for pending and `rounds_before_grouping` otherwise. `max_round_ns`
  is the floor `allowance / (turns * count)` minimum over rows; `next_ns = max_round_ns + 1` must fail. At flight 1000
  and step 32000 ns this gives 1117/1450 ns per round non-pending and 3079/3750 ns pending at 50/100 Gbit/s.
* Continuous CPU is a separate four-context reservation, not upstream byte-operation capacity.
  `charged_cpu = max(probe_cpu_ns, caller_cpu_ns + idle) + local_ns`, where Polled pays
  `idle = 3 * (budget_ns * 10 / 8)` for three continuously active peer contexts and other arms pay 0. A window fits
  only if `charged_cpu <= 4 * budget_ns` (`LANES = 4`). This makes Polled `continuous_cpu_fits: 0` everywhere despite
  its lower dispatch/paid medians; Resident, Serial and Ready fit 36/36.
* `qoredb-goals/owner-space/v1`: `plan` echo, `plan_sha256`, `prior_sha256` (D065 space), `order_bps`,
  `additional_reserved_bytes`, 4 `links` each with 14 `rows` (`label,count,turns,budget_ns,tag_bytes,tag_ns,
  wire_and_caller_ns,local_ns,order_bps`) and 20 `limits` (flight × step, with `max_round_ns,next_ns,binding,
  last_used_ns,next_used_ns`), `cold` D064 reprice (`schema: qoredb-goals/upstream-owner-reprice/v1`, summary and
  limits), and false hardware/qualification/deployment flags.
* `qoredb-reference/owner-order/v1`: `schema`, `plan_sha256`, `binary_sha256`, `dispatch_sha256`, `qualification:
  "none"`, `descriptor_bytes` (retained 400; must be `1..=4096`), 72 `samples` (`case{source,arm}`, phase times,
  `process_ns`, `credits` and `rounds{register_ns,copy_ns,caller_cpu_ns,probe{span,jobs,frames_sha256,cpu_ns}}`),
  `live_domain`, `live_genesis_sha256`, and 3 `live` histories. Polled/Ready credits must have
  `issued == completed == jobs`, zero cancelled/discarded/outstanding, and Ready `empty_polls == 0`; the producer refuses a fenced owner.
  Resident/Serial must have `credits: null`.
* `qoredb-goals/verify-owner/v1`: `schema`, `verified: true`, `report_sha256`, `plan_sha256`, `space_sha256`,
  `binary_sha256`, `dispatch_sha256`, `dispatch_receipt_sha256`, live domain/genesis, false qualification,
  representative, hardware and deployment flags; `summary` (samples/windows/rounds/jobs, key-order arrays, per-mode
  arms and prices, medians, `first`, `polled_wins`); `live` (3 checks with head, 25 prefixes, 24 retry positions,
  window costs/phases); 72 `observations`; 16 price grid rows (4 links × 4 arms, 36 windows each, 5 flight rows with
  `max_step_ns,next_ns,binding_source_window,all_time_fit,at_32us,finite_step_screen`); and `limits`.
  `win_order` is `[dispatch,paid,process_cpu]`; `fit_order` is `[dispatch,plus_copy,plus_registration]`; `at_32us`
  counts those fits at the row's flight and step 32000; `at_1us_32us` uses flight 1000 in the later-window summaries.
  `all_time_fit` is indexed by `step_order_ns=[0,16000,32000,646641]`;
  `removal_order` is `[registration,packet_copy,dispatch]`, each removed alone. Later statistics use windows 1–2 (12 per arm/mode);
  window 0 is reported separately. Medians sort and take the integer floor midpoint; medians are never subtracted into
  a score. `free_service_fits` tests `paid_ns + wire_and_caller_ns + tag_ns <= budget_ns`; `finite_step_screen`
  requires independent arm, positive flight, cold-funded control, `cpu_fits == 36` and a passing step, so it is false
  for Serial/Ready (not independent) and Polled (CPU). Retained live checks have `live_fit: false` on all 9 windows.

## What verification proves and limits

* [verify-owner](../../crates/goals/src/order_check/owner.rs) pins plan, D063/D064 compact bytes, owner report
  canonical bytes (≤4 MiB), exact producer binary (≤256 MiB) and D065 report/bin/sha; it re-verifies D065 via
  [dispatch verification](../../crates/goals/src/order_check/dispatch.rs), audits all 72 samples against checked
  Resident sources ([audit](../../crates/goals/src/order_check/owner/audit.rs)), checks fan-outs, credits, phase
  order and CPU bounds, audits three generated live owner histories, and recomputes the screen in
  [screen.rs](../../crates/goals/src/order_check/owner/screen.rs) and [owner model](../../crates/goals/src/convergence/owner.rs).
  CLI flags are in [usage.rs](../../crates/goals/src/usage.rs) and [owner.rs](../../crates/goals/src/order_check/owner.rs);
  producer is [owner_order.rs](../../crates/reference/src/owner_order.rs) with [tape owner](../../crates/reference/src/dispatch_order/tape/owner.rs);
  service protocol is [service owner](../../crates/engine/src/quorum/service/owner.rs).
* Unmeasured/unproved: no replay decides, Serial/Ready are not independent parallel voters, local tickets are not
  remote identity proofs, decode/audit are excluded from paid time and dispatch-only is optimistic; replay includes
  known recorded answers as convenience, never live optimization. Timings are in-process local observations, not
  attested hardware time or proof of real flight/storage/service latency, power-cut safety, representative workload,
  independent hardware, purchased CPU or deployment authorization. Four contexts are not upstream byte operations;
  one generated live history per mode is not a timed production comparison or protection evidence. Live check must
  still exercise election, current-term reads, exact indexed outcomes, application, feed, retry and recovery on a
  funded independent transport; it does not rerun D048. Cancellation is not release and no new submission or local
  read passes outstanding debt; stop on changed answer or unpaid work, and pivot if prepared ownership cannot fit.
