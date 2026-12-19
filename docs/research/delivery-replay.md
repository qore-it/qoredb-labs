# D067 delivery replay

Reproduce the finite D067 push-versus-fetch delivery study from [the protocol](delivery-protocol.md) and [frozen plan](delivery-plan.json).
Results and decision are in [delivery-067.md](delivery-067.md) and [delivery-067.json](delivery-067.json); this page covers commands, pins,
formulas and report fields. Exit zero or `verified: true` means finite checks passed, not qualification.

## Pins and trust boundary

* Plan bytes hash to `179d5aab9faf76ff213fa86d74babec70735ebbd51ee279ecf26b2e2eeea8de0` (`plan_sha256`); embedded `protocol_sha256` is `b81fa04bd973c9211124dcd9bc741cafa47dde6ebbf7e2594fac0c1f2cf753e6`, the protocol digest. The plan pins 64 B checks, 160 B replies, 104 B notices, 16 B tags, 65536 B body limit, 4 contexts, 4 repetitions, `qualification_evidence: false`, and all prior digests. Digests identify bytes, not provenance or permission.
* `prices_sha256` is `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322`, the compact D063 finite-prices report from [finite-replay.md](finite-replay.md); `upstream_sha256` is `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d`, the compact D064 upstream-study report from [upstream-replay.md](upstream-replay.md). Neither is a decision file.
* `owner_space_sha256` is `cc3ac3a526854cff1636a9b67116e5bce54ae558f2b12c688bc8646488e9e110`, the deterministic D066 owner space computed from the pinned D063/D064 inputs; `owner_receipt_sha256` is `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70`, the exact generated D066 receipt frozen as [owner-066.receipt.json](../../crates/goals/tests/fixtures/owner-066.receipt.json). The receipt schema is `qoredb-goals/verify-owner/v1` with `verified: true`, matching owner space, and false qualification/hardware/deployment flags.
* Retained D067 under `/tmp/opencode/qdb-transfer.STvQqlXg`: `space.json` is `d0cd0305c0cd269f7953a52c6c25bfff5984f7e7de93445208a32b43247a9265`; producer `qoredb-reference` is `895b7a546f8a0f376036e9dd923988d7b860e11c6431863fb7dbeb5397b857de`; `live/report.json` is `0aec7a86b88a2b6024263e9231e165697451c56ce67ea2742edf20be67673a59`; `verified.json` is `8307b9bc3aceabadbf402aa014dec2125fc49d5670dbfa0cc62d8cf7f5fc9bf9`; final checker `goals-final` is `81af5bf6d57412373e3b4b9e2d3cd5ebbdab9fc755a86f7b338a26589eba8515`. Report `binary_sha256` must equal the exact binary passed as `--bin`. These are local temporary artifacts, not a public archive or attestation.

## Fresh and retained workflows

Examples are identical in Nushell and Bash; replace uppercase placeholders literally, not as environment variables. `D063_JSON`/`D064_JSON` are fresh outputs if produced, or existing pinned compact reports; skip the two producers when reusing them. Use a new path for every `--out` and a new `FRESH_DELIVERY` directory. `EXACT_DELIVERY_PRODUCER` is the exact binary that ran `delivery-order` (its hash must equal `report.binary_sha256`); `REPORT_SHA256` is the fresh report digest printed by the producer. `delivery-space` is deterministic and reproduces `d0cd03...`; `verify-delivery` has no `--space` flag and recomputes it in `space_sha256`.

```sh
cargo build --release --locked -p qoredb-reference --bin qoredb-reference
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out D063_JSON --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report D063_JSON --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --json
target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices D063_JSON --out D064_JSON --json
target/release/qoredb-goals verify-upstream --plan docs/research/upstream-plan.json --prices D063_JSON --report D064_JSON --sha256 499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d --json
target/release/qoredb-goals delivery-space --plan docs/research/delivery-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --out FRESH_SPACE.json --json
target/release/qoredb-reference delivery-order --generated FRESH_DELIVERY
sha256sum target/release/qoredb-reference FRESH_DELIVERY/report.json
target/release/qoredb-goals verify-delivery --plan docs/research/delivery-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin EXACT_DELIVERY_PRODUCER --work FRESH_DELIVERY --sha256 REPORT_SHA256 --out FRESH_VERIFY.json --json
```

`delivery-order --generated` creates its directory, generated genesis and 48 histories, and `report.json` (rejects an existing path or report over 4 MiB). Record its printed `sha256`, check `sha256sum` against it and substitute that new pin for `REPORT_SHA256`; timed samples change bytes, so never reuse retained `0aec7a...` for a fresh run. Both command outputs are compact JSON written with `sync_all`; `--out` rejects existing or symlinked paths. Without `--out`, `--json` prints the full report; omit both for a pretty summary. For the retained trial run only `verify-delivery` with the final checker, retained `live`, retained `qoredb-reference`, D063/D064 pinned compact reports (hashes above), and the fixture receipt, using a fresh `--out`:

```sh
sha256sum /tmp/opencode/qdb-transfer.STvQqlXg/space.json /tmp/opencode/qdb-transfer.STvQqlXg/qoredb-reference /tmp/opencode/qdb-transfer.STvQqlXg/live/report.json /tmp/opencode/qdb-transfer.STvQqlXg/goals-final
/tmp/opencode/qdb-transfer.STvQqlXg/goals-final verify-delivery --plan docs/research/delivery-plan.json --prices D063_JSON --upstream D064_JSON --owner crates/goals/tests/fixtures/owner-066.receipt.json --bin /tmp/opencode/qdb-transfer.STvQqlXg/qoredb-reference --work /tmp/opencode/qdb-transfer.STvQqlXg/live --sha256 0aec7a86b88a2b6024263e9231e165697451c56ce67ea2742edf20be67673a59 --out FRESH_VERIFY.json --json
sha256sum FRESH_VERIFY.json
```

The retained final checker reports `verified: true`, `report_sha256=0aec7a...`, `space_sha256=d0cd03...`, `binary_sha256=895b7a...`,
`owner_receipt_sha256=0e4c19...`, `plan_sha256=179d5a...`, and false qualification/hardware/deployment flags; a fresh `--out` from the
same inputs and checker reproduces the bytes hashing to `8307b9...`.

## Formula and report reader

* Flags are fixed in [usage.rs](../../crates/goals/src/usage.rs) and [order_check.rs](../../crates/goals/src/order_check.rs):
  `delivery-space --plan --prices --upstream --owner [--out] [--json]`; `verify-delivery` adds `--bin --work --sha256`. `--json` is a
  global boolean; any other flag is rejected. Inputs are pinned to plan digests; `--bin` must be a regular file ≤256 MiB matching
  `report.binary_sha256`; `report.json` must be canonical bytes ≤4 MiB matching `--sha256`; work must be a real directory. Producer is
  [dispatch_order/delivery.rs](../../crates/reference/src/dispatch_order/delivery.rs) with [parcel](../../crates/engine/src/quorum/parcel.rs).
* Traffic price per row in [delivery/rows.rs](../../crates/goals/src/convergence/delivery/rows.rs): each inspection charges `2*64 + 160` B;
  Offer reserves the larger indexed record `B` for each delivered body, including lost push. Push sends `2*(104+B)` B; fetch sends two
  notices then `k*104` request and `k*(104+B)` data bytes, `k=1` early or `2` late. Offer reply and Publish/LearnRun call+reply each add
  a 16 B tag. Each group rounds up at the link rate. There are 224 rows: 4 link/pending groups × 14 owner rows × 2 arms × 2 loss flags.
  `work = B * (2 source passes + remote copies + 1 local copy + 2 * checked targets)`; remote copies are 2 for push (both loss flags), 1 for FetchEarly, 2 for FetchLate; checked targets are 2 when `late` is false and 3 when true (the live Push screen uses `late=true`). Push has 3 write rounds, fetch 4; `checks = base_turns - 3`; sustained rows use the Guarded:2
  capture row and `local = max(old local, count * Guarded:2 local)`. Peak order rate per arm is `ceil(bytes*count*800000000/budget)`.
* Time versus CPU in [delivery/cells.rs](../../crates/goals/src/convergence/delivery/cells.rs): `booked = checks*check_ns + writes*write_ns`,
  with check/write each 500, 1000 or 2000 ns and passes at 4, 8, 16 or 32 B/ns. Elapsed time per row is
  `local + count*(caller + wire_ns + 2*turns*flight + booked + ceil(work/bytes_ns) + step)` with flight 500/1000/1500/2000 ns and
  protected step 16000/32000/646641 ns; it must fit `budget` for all 14 rows, and the joint screen requires matching early and late cells at the same price. CPU per row is
  `local + count*(caller + 4*booked + ceil(work/bytes_ns))`; it must fit `4*budget` (four contexts, no continuous progress workers).
  Each cell also requires cold reprice fit under the arm's peak order rate and `additional_reserved_bytes = 9068544` (D066 plus four 65536 B materializations). `max_step_ns` is the largest fitting integer step (null if none), `next_ns = max_step_ns+1` must fail (0 must fail when null), and `fits` is `[16us, 32us, 646641ns]`; 2304 cells total.
* `qoredb-goals/delivery-space/v1` fields: `schema`, `plan_sha256`, `owner_space_sha256`, `owner_receipt_sha256`, 224 `rows`
  (`g, pending, arm, late, label, count, checks, writes, bytes, order_bps, wire_ns, turns, work, budget, caller, local`), 2304 `cells`
  (`g, pending, arm, late, check_ns, write_ns, bytes_ns, flight_ns, max_step_ns, next_ns, binding, cpu_fit, cold_fit, fits`), `cold`
  `{push, fetch}` (`qoredb-goals/upstream-owner-reprice/v1`), `summary` (`rows, groups, cells, steps_ns, cold_fit, joint.by_step`),
  `additional_reserved_bytes`, `summary.axes`, false flags and `limits`. Retained summary: 224 rows, 16 groups, 2304 cells; joint fits at
  16 µs are push 152 / fetch 112 (pending push 85 / fetch 60; serial push 67 / fetch 52); at 32 µs push 6 / fetch 2; at 646641 ns zero;
  cold fits true for both arms at 50 and 100 Gbit/s.
* `qoredb-goals/verify-delivery/v1` in [order_check/delivery.rs](../../crates/goals/src/order_check/delivery.rs): `schema`,
  `verified`, `plan_sha256`, `report_sha256`, `binary_sha256`, `genesis_sha256`, `domain`, `space_sha256`, `owner_receipt_sha256`,
  `summary`, `model`, 48 `samples`, false flags and `limits`. `summary` has `histories` 48, `windows` 144, `rounds` 1104,
  `attempts` 3024, `compact_rounds` 612, `bodies` 108, `prefixes` 1200, `retry_positions` 1152,
  `live_fits` 0, `codec_step_ns` `[16000,32000]`, `win_order` `[push_vs_resident, early_vs_push, late_vs_push]`; each mode
  (`guarded`, `reply`, `pending`) has four arms (`Resident`, `Push`, `FetchEarly`, `FetchLate`) with `first` and `later` medians of
  remote/logical bytes, body bytes, offer/confirmation/outside/ack/complete times, codec times, `live_fits`, `optimistic_codec_fits`,
  `median_cpu_ns`, and `paired` (`later_pairs` 8, `live_wins`, `oracle_codec_fits_at_16us`). Retained `live_fits` is 0 everywhere;
  paired later `live_wins` are guarded `[7,1,3]`, reply `[2,3,3]`, pending `[6,5,3]`, and the 16 µs oracle is 0 in all modes. Each
  sample has `arm, mode, repeat, cpu_ns, through_drain_ns, startup_ns, election_ns, reopen_ns, records, fanouts_sha256, windows`; each
  window has `rounds, checks, attempts, compact, logical_remote_bytes, remote_bytes, body_bytes, offer_ns, confirmation_ns,
  offer_codec_ns, confirmation_codec_ns, outside_ns, budget_ns, ack_ns, complete_ns, optimistic_codec_fits`. The live report
  `qoredb-reference/delivery-order/v1` has `plan_sha256`, `binary_sha256`, `qualification: "none"`, `domain`, `genesis_sha256`, 48
  samples and 0–27 `frames` per sample (`session, sequence, digest, body_sha256, body_bytes, copied, requested, retired, before_ns,
  after_ns`); Resident samples have no compact frames. `space_sha256` in verification is recomputed, not read from `space.json`.
  All four D067 paths start the live timer before per-member construction, unlike D065/D066 scatter timing. The final
  integration change preserves the older commands' boundary; it does not change the D067 interval. For verification of the
  retained report use the pinned producer, not a rebuilt binary.

## What verification proves and limits

* [verify-delivery](../../crates/goals/src/order_check/delivery.rs) pins the plan, D063/D064 compact bytes, D066 receipt fixture,
  exact producer binary and report bytes; uses D065's logical audit on all 48 new samples (generated histories,
  25 prefixes, 24 retry positions), recomputes the delivery space and screen, checks compact frame digests and masks in
  [frame.rs](../../crates/goals/src/order_check/delivery/frame.rs), session/sequence tickets, timing gaps, attempts/byte accounting, paired
  byte relations, same records/cuts/retries/fanouts within each matched quartet, and all three windows. It makes no decision.
* Live local non-voting body receipt is not real publication: the [Courier](../../crates/engine/src/quorum/parcel.rs) wraps a trusted
  local `Link` and Resident transport with two real Complete voters and absent member 2. [Source](../../crates/engine/src/quorum/parcel/source.rs)
  stages, copies and decodes the Offer body in local memory and checks its digest; this local body receipt is not a vote, durable
  acceptance, real publication, remote network I/O, independent storage, power-cut safety or a deployment. The isolated replay is a
  Resident logical check; only live intervals measure the delivery path, and timings are in-process local observations, not attested
  hardware or remote qualification.
* A missing logical trace attempt is not a physical transfer: in FetchEarly member 2 never asks (`requests` false), so no compact frame copies the body to member 2 (`copied`/`requested` masks exclude it). The logical trace still records the attempted destination (`Observer::missed`), and the verifier counts `logical_remote_bytes` for all attempted destinations; compact `remote_bytes` follows copied/requested masks and body copies, while Frame-less exchanges add logical request/reply bytes plus 16 B modeled tags—never a delivered body. FetchLate takes and checks the body at member 2 but returns no vote; Push sends before learning loss. Verified invariants are `late.remote_bytes = push.remote_bytes + 416`, `early.remote_bytes + push.body_bytes = push.remote_bytes + 208`, and equal logical bytes across arms.
* Retained/verification limits: local trusted endpoints and generated histories only; no hardware protection or remote timing
  inference; remote bytes include modeled 16 B tags and a logged missing attempt is not a delivered body; the isolated replay is a
  Resident logical check and only live intervals measure the delivery path; the optimistic codec screen omits dispatch and charges the
  fastest 500 ns one-way flight (1,000 ns round trip), so it cannot promote a transport. Qualification, representative, hardware and deployment flags are false;
  stop on changed semantics or unpaid work.
