# D068 online replay

Reproduce the finite D068 online indexed serving versus materialized view comparison from [the protocol](online-protocol.md)
and [frozen plan](online-plan.json). Results and decision are in [online-068.md](online-068.md) and [online-068.json](online-068.json);
this page covers commands, pins, formulas and report fields. Exit zero or `verified: true` means finite checks passed, not qualification.

## Pins and trust boundary

* Plan bytes hash to `9c595669ada9a33b943e1319fdabaefa8dac5899aa3d05556468f5483d061423` (`plan_sha256`); embedded `protocol_sha256` is
  `4aadf7c10ba3c4d9a786619cb85e51b8fe5a6f20d1296d631687f2ac7940b655`, matching [online-protocol.md](online-protocol.md). The plan pins 4
  contexts, width 8, 4096 B page, 3 windows, 6 repetitions, 524288 B extra reserve, `qualification_evidence: false`, and all prior digests.
  Digests identify bytes, not provenance or permission.
* `prices_sha256` is `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`, the compact D063 finite-prices report produced or reused
  per [finite-replay.md](finite-replay.md); `upstream_sha256` is `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`, the compact
  D064 upstream-study report produced or reused per [upstream-replay.md](upstream-replay.md). Neither is a D068 decision file.
* `owner_receipt_sha256` is `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70`, the bundled [D066 receipt fixture](../../crates/goals/tests/fixtures/owner-066.receipt.json);
  schema `qoredb-goals/verify-owner/v1`, `verified: true`, matching owner space, and false qualification/hardware/deployment flags.
* D067 linkage: `delivery_space_sha256` is `d0cd0305c0cd269f7953a52c6c25bfff5984f7e7de93445208a32b43247a9265`, the deterministic D067 delivery space
  recomputed from pinned D063/D064/D066 inputs; `delivery_receipt_sha256` is `8307b9bc3aceabadbf402aa014dec2125fc49d5670dbfa0cc62d8cf7f5fc9bf9`, the D067
  verification evidence pin. `online::space` recomputes the delivery space and checks embedded [delivery-067.json](delivery-067.json) `schema`
  `qoredb-goals/design/v1` and `evidence_sha256 == delivery_receipt_sha256`. This checks note linkage; it does not replay D067.
* Retained D068 under `/tmp/opencode/qdb-online.xw25Op59`: `space.json` `5f2e83944fdddc9eb6fd34bde045a7828757d905a8b87406bfb54f35d89d6aa0`; producer
  `qoredb-reference` `9bcfe866b3aca695c6d828df3b46010c0f40b4a05e78b21d8edd95bd3868c95d`; `live/report.json` `68eadac24c1ab64114f3788f46515d7f217b29431f48d773c16722c3009b6880`;
  `verified.json` `c0bfa38cbef24e08cf36b47149ca2dea1527176c55d6cd155597661a1ff45dbf`; checker `qoredb-goals` `1017024a3e1e21334d871e16ee624a5a802908111041165d5bd8a14f6037bfd6`.
  Report `binary_sha256` must equal the exact binary passed as `--bin`. These are local temporary artifacts, not a public archive or attestation.

## Fresh and retained workflows

Examples are identical in Nushell and Bash; replace uppercase placeholders literally, not as environment variables. `D063_JSON`/`D064_JSON` are
fresh outputs if produced, or existing pinned compact reports; skip the two producers when reusing them. Use a new path for every `--out` and a new
`FRESH_ONLINE` directory. `EXACT_ONLINE_PRODUCER` is the exact binary that ran `online-order` (its hash must equal `report.binary_sha256`);
`REPORT_SHA256` is the fresh report digest printed by the producer. `online-space` is deterministic and reproduces `5f2e...`; `verify-online` has no
`--space` flag and recomputes online and D067 delivery space in `space_sha256`/`delivery_space_sha256`. `online-order --generated` creates its
directory, genesis and 36 histories, then `report.json` (rejects an existing directory or report over 4 MiB). Record its printed `sha256`, check
`sha256sum` against it and substitute that new pin for `REPORT_SHA256`; timed samples change bytes, so never reuse retained `68ea...` for a fresh run.
Both goals outputs are compact JSON written with `sync_all`; `--out` rejects existing paths. Without `--out`, `--json` prints the full report; omit both
for a pretty summary. For the retained trial run only `verify-online` with the final checker, retained `live`, retained `qoredb-reference`, D063/D064
pinned compact reports (hashes above), and the fixture receipt, using a fresh `--out`.

Fresh workflow — commands are identical in Nushell and Bash (no shell-specific syntax):

```sh
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out D063_JSON --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report D063_JSON --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --json
target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices D063_JSON --out D064_JSON --json
target/release/qoredb-goals verify-upstream --plan docs/research/upstream-plan.json --prices D063_JSON --report D064_JSON --sha256 499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d --json
target/release/qoredb-goals online-space --plan docs/research/online-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --out FRESH_SPACE.json --json
target/release/qoredb-reference online-order --generated FRESH_ONLINE
sha256sum target/release/qoredb-reference FRESH_ONLINE/report.json
target/release/qoredb-goals verify-online --plan docs/research/online-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin EXACT_ONLINE_PRODUCER --work FRESH_ONLINE --sha256 REPORT_SHA256 --out FRESH_VERIFY.json --json
```

Retained workflow — commands are identical in Nushell and Bash:

```sh
sha256sum /tmp/opencode/qdb-online.xw25Op59/space.json /tmp/opencode/qdb-online.xw25Op59/qoredb-reference /tmp/opencode/qdb-online.xw25Op59/live/report.json /tmp/opencode/qdb-online.xw25Op59/verified.json /tmp/opencode/qdb-online.xw25Op59/qoredb-goals
/tmp/opencode/qdb-online.xw25Op59/qoredb-goals verify-online --plan docs/research/online-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin /tmp/opencode/qdb-online.xw25Op59/qoredb-reference --work /tmp/opencode/qdb-online.xw25Op59/live --sha256 68eadac24c1ab64114f3788f46515d7f217b29431f48d773c16722c3009b6880 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

The retained final checker reports `verified: true`, `report_sha256=68ea...`, `space_sha256=5f2e...`, `binary_sha256=9bcf...`, `plan_sha256=9c59...`,
`delivery_space_sha256=d0cd...`, `delivery_receipt_sha256=8307...`, and false qualification/hardware/representative/deployment flags; a fresh `--out` from the
same inputs and checker reproduces bytes hashing to `c0bf...`.

## Formula and report reader

* Flags are fixed in [usage.rs](../../crates/goals/src/usage.rs) and [order_check.rs](../../crates/goals/src/order_check.rs): `online-space --plan --prices --upstream --owner [--out] [--json]`;
  `verify-online` adds `--bin --work --sha256`. `--json` is a global boolean; any other flag is rejected. Inputs are pinned to plan digest fields: `--plan` must
  hash `9c59...`; `--prices`, `--upstream`, `--owner` match plan pins (≤4 MiB); `--bin` is a regular file ≤256 MiB matching `report.binary_sha256`; `--work` must be a real directory and
  `report.json` canonical bytes ≤4 MiB matching `--sha256`; `--out` rejects existing paths. Producer is [dispatch_order/online.rs](../../crates/reference/src/dispatch_order/online.rs) with [engine indexed/online.rs](../../crates/engine/src/quorum/indexed/online.rs).
* Traffic price per row in [online/rows.rs](../../crates/goals/src/convergence/online/rows.rs): `B` is the record, `H=B-4096`, `U` useful application bytes. Add stage `6H`, bind `4*4096=16384`,
  exact retry `2H`, feed `U` plus 472 B on later Reply, plus path extra: View `2U`; Index `2H` plus `2*20480` B for the prior body on later Reply. These are conservative pass allowances,
  not measured read sizes. `new_bytes` is their sum, rounded up separately at the same B/ns and charged to elapsed and CPU in addition to D067 transport passes. The 112 D067 push rows expand
  to 224 online rows: 4 link/pending groups × 14 owner rows × 2 paths × 2 loss flags.
* Grid checks in [online/cells.rs](../../crates/goals/src/convergence/online/cells.rs): `booked=checks*check_ns+writes*write_ns`; elapsed is
  `local+count*(caller+wire_ns+2*turns*flight+booked+ceil(work/bytes_ns)+ceil(new_bytes/bytes_ns)+step)` and must fit `budget`; CPU is
  `local+count*(caller+4*booked+ceil(work/bytes_ns)+ceil(new_bytes/bytes_ns))` and must fit `4*budget`. Cold reprice uses push peak `573287379` B/s and reserve `9068544+524288=9592832` B,
  rechecking frontiers at 50 and 100 Gbit/s. Axes: check/write 500/1000/2000 ns; bytes/ns 4/8/16/32; flight 500/1000/1500/2000 ns; 2304 cells. `max_step_ns` is largest fitting integer step
  (null if none), `next_ns=max_step_ns+1` must fail (0 must fail when null). `one`/`two` boolean arrays cover step list `[16000,32000,646641]` ns for one/two dependent forces; each fit requires
  time, CPU and cold fit. Joint requires the same price across early and late for each path and reports `both`/`view_only`/`index_only`/`neither` by force, step, link and caller.
* `qoredb-goals/online-space/v1` in [convergence/online.rs](../../crates/goals/src/convergence/online.rs): `schema`, `plan_sha256`, `delivery_space_sha256`, `delivery_receipt_sha256`, 224 `rows`
  (`g, pending, arm, late, label, count, checks, writes, bytes, order_bps, wire_ns, turns, work, budget, caller, local, path, stage, bind, retry, returned, extra, new_bytes`), 2304 `cells`
  (`g, pending, late, path, check_ns, write_ns, bytes_ns, flight_ns, max_step_ns, next_ns, binding, cpu_fit, cold_fit, one, two`), `cold` (`qoredb-goals/upstream-owner-reprice/v1`), `summary`
  (`rows` 224, `groups` 16, `cells` 2304, `steps_ns`, `cold_fit`, `joint`, `axes`, requires flags and false flags), `additional_reserved_bytes`, `step_ns`, false flags and `limits`.
* `qoredb-goals/verify-online/v1` in [order_check/online.rs](../../crates/goals/src/order_check/online.rs): `schema`, `verified`, `report_sha256`, `binary_sha256`, `plan_sha256`, `domain`, `genesis_sha256`, `space_sha256` (recomputed online space),
  `delivery_space_sha256`, `delivery_receipt_sha256`, `summary`, `model` (online space summary), 36 `samples`, false flags and `limits`. `summary` in [online/metrics.rs](../../crates/goals/src/order_check/online/metrics.rs):
  `histories` 36, `windows` 108, `compared_records` 216, `record_bytes_both_voters`, `prefixes` 900, `retry_positions` 864, `rounds`, `attempts`, `direct_points`, `direct_follows`, `direct_point_bytes`,
  `direct_feed_bytes`, `live_fits`, `win_order` `["observe","follow","data","through_read","complete"]`, and `modes` guarded/reply/pending. Each mode has `arms` View and Index with `first`/`later`
  stats, `median_cpu_ns`, `median_reopen_ns`; stats have `windows`, `budget_ns`, medians for stage/bind/activate/build/observe/follow/data/local_calls/outside_rounds/ack/read/drain/complete,
  `min_build_ns`, `build_fits`, `data_fits`, `live_fits`; mode adds `first_index_view` `[3,3]`, `index_wins` (5 counts), `pairs` 12, `best_live_fits`, `best_outside_rounds_fits`.
* Each sample has `mode, path, repeat, tip, frames_sha256, records [3], cpu_ns, startup_ns, reopen_ns, windows [3]`; each window has `rounds, jobs, remote_bytes, record_bytes, direct_point_bytes,
  direct_feed_bytes, stage_ns, bind_ns, activate_ns, observe_ns, follow_ns, local_calls_ns, outside_rounds_ns, through_ack_ns, through_read_ns, drain_ns, complete_ns, budget_ns`. Live report
  `qoredb-reference/online-order/v1` has `plan_sha256`, `binary_sha256`, `qualification: "none"`, `domain`, `genesis_sha256`, 36 samples (`path`, D067 `delivery` sample, two voters × three stamps);
  each stamp has `member, offered_at, accepted_through, applied_through, body_bytes, body_sha256, page_sha256, record_sha256, stage_ns, bind_ns, activate_ns, points, follows, point_bytes, follow_bytes`.
  Retained verification has 36 histories, 108 windows, `live_fits` 0; `index_wins` guarded `[0,9,9,3,5]`, reply `[12,11,12,3,3]`, pending `[12,10,12,5,3]`, and both `best_*_fits` 0.

## What verification proves and limits

* [verify-online](../../crates/goals/src/order_check/online.rs) pins the plan, D063/D064 compact bytes, D066 receipt fixture, exact producer binary and report bytes; recomputes D068 online space and
  D067 delivery space; and checks embedded [delivery-067.json](delivery-067.json) note schema/evidence linkage. It does not replay the prior D067 live study or verify its 48-sample report. It uses
  D067 logical trace audit and delivery accounting on all 36 samples, checks paired `frames_sha256`, `records`, `cuts`, `retry`, `tip`, requires pending records to match the scalar Reply record set,
  and checks stage/bind/activate fit within live work and local call/follow/observe accounting. It makes no decision.
* [Engine indexed/online.rs](../../crates/engine/src/quorum/indexed/online.rs) is an applied term-local projection of a bounded accepted prefix, not durable authority, voting, storage, publication
  or a new ACK basis. Points and Follow are served only while covered and while term/head/config remain unchanged, with fresh majority read barrier and majority application before ACK preserved in both
  arms. Unsupported histories retain the materialized view and corrupt evidence fails closed; the online directory does not confer authority. Both arms pay normal branch application. No independent
  storage, power-loss safety, remote network or hardware timing inference, representative workload, qualification or deployment is established. Point/Follow intervals include local tracing;
  per-phase maximum voter times are inside live measurements, not additional; modeled pass allowances are not measured read sizes or RSS. Stop on changed semantics, incorrect authority, changed
  results or unpaid work.
