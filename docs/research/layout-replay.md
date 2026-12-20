# D069 layout replay

Reproduce the finite D069 four-treatment input-layout price comparison from [the protocol](layout-protocol.md) and
[frozen plan](layout-plan.json). Results and decision are in [layout-069.md](layout-069.md) and
[layout-069.json](layout-069.json); this page covers commands, pins, formulas and report fields.
Exit zero or `verified: true` means finite checks passed, not a price decision or qualification.

## Pins and trust boundary

* Plan bytes hash to `cd3dcbfdf8ea9a1a80d1fecf3c95538c882f3e25e1c4730aa317f91e03596a7a` (`plan_sha256`); embedded
  `protocol_sha256` is `9e4b92ead044e350c36a327d6cd54a6baa2cf2bbf5279f6813977b70238d85bd`, matching [layout-protocol.md](layout-protocol.md).
  The plan pins width 8, 4 contexts, 3 windows, 4 repetitions, 262,144 B extra reserve, request/reply caps 384/1280 B,
  view 1,000 ns, complete/slice headers 512/71 B, `qualification_evidence: false`, and all prior digests; digests identify bytes, not provenance or permission.
* `prices_sha256` is `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`, the raw compact D063 finite-prices
  report bytes produced or reused per [finite-replay.md](finite-replay.md); `upstream_sha256` is `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`,
  the raw compact D064 upstream-study report bytes per [upstream-replay.md](upstream-replay.md); the design notes
  `finite-063.json`/`upstream-064.json` are not these inputs. `owner_receipt_sha256` is
  `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70`, the bundled [D066 receipt fixture](../../crates/goals/tests/fixtures/owner-066.receipt.json);
  schema `qoredb-goals/verify-owner/v1`, `verified: true`, matching owner space, false qualification/hardware/deployment flags.
* D068 linkage: `online_space_sha256` is `5f2e83944fdddc9eb6fd34bde045a7828757d905a8b87406bfb54f35d89d6aa0`, the
  deterministic D068 online space recomputed from pinned D063/D064/D066 inputs; `online_receipt_sha256` is
  `c0bfa38cbef24e08cf36b47149ca2dea1527176c55d6cd155597661a1ff45dbf`, the embedded `evidence_sha256` in
  [online-068.json](online-068.json) (`schema` `qoredb-goals/design/v1`). `layout::space` recomputes online space and checks
  that note linkage. It does not replay D068's 36 live histories or validate the decision itself.
* Retained D069 under `/tmp/opencode/qdb-layout.JjF5Tyng`: `space.json` `343fbe2b8ac3024e39d810d72e974d320c15d5eea1f17c24e0be6ae979310eb6`;
  producer `qoredb-reference` `70004677f1b28ec0e95424890ee9554c2d8c3bd2d5c2d3385676ef93e42c2a6b`; `live/report.json`
  `7ce9abee543e14f64bc1755a72340b2c2ca538443b5a72109cd3398f32cf6408`; `verified.json` `16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f`;
  checker `qoredb-goals` `af9f268bf775d3277d0b4c5d08cdd352faab81b13d080187c43d3466c6e47a7e`. Report `binary_sha256` must
  equal the exact binary passed as `--bin`; `clone-proof.json` also hashes to `16d6...`, a fresh verifier output from the
  same inputs and checker. These are local temporary artifacts, not a public archive or attestation.

## Fresh and retained workflows

Examples are identical in Nushell and Bash; replace uppercase placeholders literally, not as environment variables.
`D063_JSON`/`D064_JSON` are fresh outputs if produced, or existing pinned compact reports; skip the two producers when
reusing them. Use a new path for every `--out` and a new `FRESH_LAYOUT` directory. `EXACT_LAYOUT_PRODUCER` is the exact
binary that ran `layout-order` (its hash must equal `report.binary_sha256`); `REPORT_SHA256` is the fresh report digest
printed by the producer. `layout-space` is deterministic and reproduces `343f...`; `verify-layout` has no `--space` flag
and recomputes layout space in `space_sha256` plus D068 online space in `online_space_sha256`. `layout-order --generated`
creates its directory, seed, 96 histories and `wave-000..095.json` traces, then `report.json` (rejects an existing
directory/file or report over 4 MiB). Record its printed `sha256`, check `sha256sum` against it and substitute that new
pin for `REPORT_SHA256`; timed samples change bytes, so never reuse retained `7ce9...` for a fresh run. Both goals outputs
are compact JSON written with `sync_all`; `--out` rejects existing paths. Without `--out`, `--json` prints the full report;
omit both for a pretty summary. For the retained trial run only `verify-layout` with the final checker, retained `live`,
retained `qoredb-reference`, pinned compact D063/D064 reports (hashes above), and the fixture receipt, using a fresh `--out`.

Fresh workflow — commands are identical in Nushell and Bash (no shell-specific syntax):

```sh
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out D063_JSON --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report D063_JSON --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --json
target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices D063_JSON --out D064_JSON --json
target/release/qoredb-goals verify-upstream --plan docs/research/upstream-plan.json --prices D063_JSON --report D064_JSON --sha256 499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d --json
target/release/qoredb-goals layout-space --plan docs/research/layout-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --out FRESH_SPACE.json --json
target/release/qoredb-reference layout-order --generated FRESH_LAYOUT
sha256sum target/release/qoredb-reference FRESH_LAYOUT/report.json
target/release/qoredb-goals verify-layout --plan docs/research/layout-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin EXACT_LAYOUT_PRODUCER --work FRESH_LAYOUT --sha256 REPORT_SHA256 --out FRESH_VERIFY.json --json
```

Retained workflow — commands are identical in Nushell and Bash:

```sh
sha256sum /tmp/opencode/qdb-layout.JjF5Tyng/space.json /tmp/opencode/qdb-layout.JjF5Tyng/qoredb-reference /tmp/opencode/qdb-layout.JjF5Tyng/live/report.json /tmp/opencode/qdb-layout.JjF5Tyng/verified.json /tmp/opencode/qdb-layout.JjF5Tyng/qoredb-goals
/tmp/opencode/qdb-layout.JjF5Tyng/qoredb-goals verify-layout --plan docs/research/layout-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin /tmp/opencode/qdb-layout.JjF5Tyng/qoredb-reference --work /tmp/opencode/qdb-layout.JjF5Tyng/live --sha256 7ce9abee543e14f64bc1755a72340b2c2ca538443b5a72109cd3398f32cf6408 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

The retained final checker reports `verified: true`, `report_sha256=7ce9...`, `space_sha256=343f...`, `binary_sha256=7000...`,
`plan_sha256=cd3d...`, `online_space_sha256=5f2e...`, `online_receipt_sha256=c0bf...`, and false qualification/hardware/representative/deployment
flags; a fresh `--out` from the same inputs and checker reproduces bytes hashing to `16d6...`.

## Formulas and report fields

* Flags are fixed in [usage.rs](../../crates/goals/src/usage.rs) and [order_check.rs](../../crates/goals/src/order_check.rs): `layout-space --plan --prices --upstream --owner [--out] [--json]`; `verify-layout` adds `--bin --work --sha256`; `--json` is a global boolean and any other flag is rejected.
  Inputs are pinned to plan digest fields: `--plan` must hash `cd3d...` (≤64 KiB); `--prices`, `--upstream`, `--owner` match plan pins (≤4 MiB); `--bin` is a regular file ≤256 MiB matching `report.binary_sha256`;
  `--work` must be a real directory and `report.json` canonical bytes ≤4 MiB matching `--sha256`; `--out` rejects existing paths. Producer is [dispatch_order/layout.rs](../../crates/reference/src/dispatch_order/layout.rs) with
  [engine replica/layout.rs](../../crates/engine/src/quorum/replica/layout.rs), [indexed/slices.rs](../../crates/engine/src/quorum/indexed/slices.rs), [service/layout.rs](../../crates/engine/src/quorum/service/layout.rs) and [replica/cut.rs](../../crates/engine/src/quorum/replica/cut.rs).
* Pricing in [layout/rows.rs](../../crates/goals/src/convergence/layout/rows.rs): expand all 224 D068 push rows (4 link/pending groups × 14 owner rows × 2 paths × 2 losses) into 896 rows (× 4 arms); `H=D068 stage/6` (padded input body without the 4 KiB directory).
  Header is 512 B complete (`base`/`grant`) vs 71 B canonical slice (`slices`/`both`); model `ledger=2*(H+8*header)` (two accepting voters, payload plus eight vote headers each), `codec=(3+late)*H` for slice arms else 0, `extra=ledger+codec`, `auth_ns=grants*(1+late)*1000`.
  Joined `Grant` applies only to `grant`/`both`: one early, nine later scalar Reply, two later pending Reply (other labels one; base/slices zero); adds `grants*1760` B and an independently rounded wire delta replacing two 64 B requests + 160 B reply groups (`128+160`) with two 384 B requests + 1280 B reply (`768+1280`).
  `order_bps=ceil(bytes*count*800000000/budget)` prices attempted per-row traffic (including open/abandoned/lost attempts); peaks are pinned `BASE_PEAK=573287379` (`base`/`slices`) and `GRANT_PEAK=595398259` (`grant`/`both`). This charge is a stipulated payload allowance, not physical frame size or measured read size.
* Grid in [layout/cells.rs](../../crates/goals/src/convergence/layout/cells.rs): `booked=checks*check_ns+(turns-checks)*write_ns`; elapsed is `local+count*(caller+wire_ns+2*turns*flight+booked+ceil(work/bytes_ns)+ceil(online/bytes_ns)+auth_ns+ceil(extra/bytes_ns)+step)` and must fit `budget`.
  CPU is `local+count*(caller+4*booked+ceil(work/bytes_ns)+ceil(online/bytes_ns)+auth_ns+ceil(extra/bytes_ns))` and must fit `4*budget`. Cold reprice uses each peak group's worst ordering rate and reserve `9854976 = 9592832 + 262144` B, rechecking D064 frontiers at 50 and 100 Gbit/s; cold fit is shared by base/slices and grant/both per link.
  Axes: check/write 500/1000/2000 ns; bytes/ns 4/8/16/32; flight 500/1000/1500/2000 ns; 9,216 cells (64 cases × 144 points, 14 rows per cell). `max_step_ns` is largest fitting integer step (null if none), `next_ns=max_step_ns+1` must fail (0 must fail when null); `binding` is the worst row.
  `one`/`two` boolean arrays cover step list `[16000,32000,646641]` ns for one/two dependent forces; each fit requires time, CPU and cold fit. Joint requires the same price across early and late for each path and reports per-group counts, max step, added/lost vs base, and `by_step` `both`/`view_only`/`index_only`/`neither` by force, step, link and caller.
* `qoredb-goals/layout-space/v1` in [convergence/layout.rs](../../crates/goals/src/convergence/layout.rs): `schema`, `plan_sha256`, `online_space_sha256`, `online_receipt_sha256`, 896 `rows` (`arm, g, pending, path, late, label, budget, count, checks, turns, caller, local, grants, auth_ns, bytes, wire_ns, order_bps, work, online, ledger, codec, extra`),
  9,216 `cells` (`arm, g, pending, path, late, check_ns, write_ns, bytes_ns, flight_ns, max_step_ns, next_ns, binding, cpu_fit, cold_fit, one, two`), 64-group `summary` (`rows` 896, `groups` 64, `cells` 9216, `steps_ns`, `cold_fit`, `joint` `{requires_both_loss_schedules_same_price, requires_all_14_rows, requires_time_cpu_and_cold, steps_ns, groups, by_step}`, `axes`, requires flags and false flags),
  `cold` (`base_slices`, `grant_both`), `additional_reserved_bytes` 9854976, `step_ns`, false flags and `limits`.
* `qoredb-goals/verify-layout/v1` in [order_check/layout.rs](../../crates/goals/src/order_check/layout.rs): `schema`, `verified`, `report_sha256`, `binary_sha256`, `plan_sha256`, `space_sha256` (recomputed layout space), `online_space_sha256`, `online_receipt_sha256`, `domain`, `genesis_sha256`, `summary`, `model` (layout space summary), 96 `samples`, false flags and `limits`.
  `summary` in [layout/metrics.rs](../../crates/goals/src/order_check/layout/metrics.rs): `histories` 96, `windows` 288, `records` 576, `reopened_values` 4608, `retry_positions` 2304, `prefixes` 2400, `grants` 432, `local_views` 880, `rounds` 2208, `jobs` 6048, `live_fits` 0, `win_order` `["view","prepare","frame_bytes","through_read","complete"]`, and 6 `groups` (3 modes × 2 paths).
  Each group: `mode`, `path` (`View`/`Index`), `arms` (4), `later_pairs` 8, `best_live_fits`, `best_view_fits`. Each arm: `arm`, `first`/`later` window stats (`windows`, `budget_ns`, `rounds`, `grants`, `local_views`, medians for `remote_bytes`/`frame_bytes`/`view_ns`/`local_view_ns`/`observe_ns`/`follow_ns`/`stage_ns`/`bind_ns`/`activate_ns`/`prepare_ns`/`ack_ns`/`through_read_ns`/`drain_ns`/`complete_ns`, `min_view_ns`, `view_fits`, `live_fits`),
  medians `input_bytes`, `payload_bytes`, `ledger_bytes`, `ledger_growth`, `projection_growth`, `cpu_ns`, `reopen_ns`, `audit_ns`, and `vs_base` (five win counts: view, prepare, frame bytes, through-read, complete; null for base).
* Each sample row has `case` (`arm, path, repeat, shape, pending`), `mode`, `records [3]`, `tip`, `input_sha256`, `input_bytes`, `payload_bytes`, `ledger_bytes`, `ledger_growth`, `projection_growth`, `cpu_ns`, `audit_ns`, `reopen_ns`, `windows [3]`;
  each window has `budget_ns, rounds, jobs, remote_bytes, grants, local_views, view_ns, local_view_ns, observe_ns, follow_ns, prepare_ns, stage_ns, bind_ns, activate_ns, ack_ns, through_read_ns, drain_ns, complete_ns, frame_bytes`.
  Live report `qoredb-reference/layout-order/v1` has `plan_sha256`, `binary_sha256`, `qualification: "none"`, `domain`, `genesis_sha256`, 96 samples (`case`, `history` wave sample, `records [3]`, `rounds`, `frames`, `voters`, `readback [2]`, `startup_ns`, `cpu_ns`, `audit_ns`); each `readback` has `member, values` (24), `payload_bytes`, `input_bytes`, `input_sha256`.
  Schedule in [order/layout.rs](../../crates/goals/src/order/layout.rs) is 4 repetitions × 3 workloads (Guarded, scalar Reply, pending Reply) × 2 paths × 4 arms, rotating workload, path order and arm position so each arm occupies each position once.
* Payload vs charge vs measured growth: `readback.payload_bytes` sums 24 stored values on one voter. A `Q69:` vote has 71 B of header plus the original slice; the complete command may exceed the canonical input length by up to 512 B. `input_bytes` sums the canonical inputs.
  `ledger_bytes` counts serialized mutation requests, not stored frames. `frame_bytes` sums the two voter frame deltas through ACK, while `ledger_growth` and `projection_growth` cover both voters through drain. The model charges payload allowances and JSON-envelope passes. Observed growth is reported separately, not fed back into pricing.
* `view_ns` adds each joined broadcast span, the Inspect spans immediately preceding separate Views, and all local View intervals. For a pending group this counts one confirmation and seven individual reads. It is not just `local_view_ns`. Medians of each component are computed separately.
* Fresh Grant vs lease: joined `Grant` names head, actor, branch and a fresh per-config/term nonce; each voter checks its term, selected head, no pending acceptance, policy/current permission, and a majority of matching authorized views is required.
  No cached grant, leader lease, suppressed scalar call or private root; every joined view pays fresh local voter work (the model's `auth_ns` adds 1,000 ns per additional checking voter to time and CPU). Round checks require `local_views+grants = 1` for non-dependent windows and 9 for dependent windows (scalar Reply 9 grants; pending Reply 2 grants + 7 local views), with exact rounds/jobs/barrier counts and compact frame tickets.
* Verification in [order_check/layout.rs](../../crates/goals/src/order_check/layout.rs) pins plan, D063/D064 compact receipts, D066 receipt fixture, exact producer binary and report bytes; recomputes layout and D068 online spaces; checks embedded D068 note schema/evidence linkage;
  validates all 96 histories with wave trace audit under pending/slices/grant options, [waves/storage/layout.rs](../../crates/goals/src/order_check/waves/storage/layout.rs) `layout_ledger` vote/readback/charge agreement, selected records and voters, and window budget `8*useful`/timings;
  requires balanced arm rotation and identical tip/records/input bytes/input digest across arms within each family (Guarded separately from both Reply modes). It makes no decision and does not replay the D063/D064 producers or D068 live study.
* Engine: [indexed/slices.rs](../../crates/engine/src/quorum/indexed/slices.rs) checks every slice boundary, canonical form, domain and padded body digest independently before reuse in the ordinary atomic acceptance write (no separate deposit); votes are `Q69:<verdict>:<sha256>:<slice>` and decode rechecks hash, canonical form, domain and limits.
  The authority remains the durable quorum ledger; the serving directory is term-local. No independent storage, power-loss safety, remote authenticated transport, hardware timing inference, representative workload, qualification or deployment is established; modeled pass allowances are not measured reads or RSS. Stop on changed semantics, incorrect authority, changed results or unpaid work.
