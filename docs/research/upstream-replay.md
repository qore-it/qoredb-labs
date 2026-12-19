# D064 upstream replay

Reproduce the finite D064 study from [the protocol](upstream-protocol.md) and [frozen plan](upstream-plan.json). It is deterministic integer
projection over D063's checked workloads, not a hardware measurement, representative workload, discrete packet-stability proof or deployment
authorization. The verdict and decision belong in [upstream-064.md](upstream-064.md) and [upstream-064.json](upstream-064.json); this guide covers reproduction and report reading.

## Trust boundary and pins

* D063 receipt `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322` is `prices_sha256` in the plan and `evidence_sha256` in [the D063 decision](finite-063.json); `--prices` must be the compact D063 finite-prices report with those bytes, not the decision file.
* D064 receipt `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d` is the exact compact report digest checked by `verify-upstream --sha256`.

The plan's `protocol_sha256` is `b213b66a7781d7a324aeb89097466fc5abff45d5bc15a5c55f35efd3684769bd` and the plan bytes hash to
`9aa2c789cc1aeb32afa47960ecf4f7ffeb9f1345514ed7425a3a5e5bfc18814e` (reported as `plan_sha256`). [The CLI](../../crates/goals/src/converge_cli/upstream.rs)
and [the study module](../../crates/goals/src/convergence/upstream.rs) check inputs and recompute the report, requiring frozen plan bytes, schema,
false flags, D063 plan/evidence digests, echoed D063 menu, both calibrations and all seven scenarios. A digest identifies bytes; it does not
certify provenance or grant permissions.

## Deterministic commands

From the repository root, with `finite-review.json` a D063 report matching the D063 pin (produced by [the D063 replay guide](finite-replay.md)) and a fresh, non-existent `upstream-review.json`. These lines work unchanged in Nushell and Bash:

```sh
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices finite-review.json --out upstream-review.json --json
target/release/qoredb-goals verify-upstream --plan docs/research/upstream-plan.json --prices finite-review.json --report upstream-review.json --sha256 499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d --json
```

`upstream-study --out` rejects an existing path or symlink, writes compact bytes, and emits a compact `qoredb-goals/upstream-receipt/v1` receipt with report
`sha256`, `plan_sha256`, `prices_sha256`, summary, false qualification/hardware flags and `verified: false`. `verify-upstream` checks the stored digest
against `--sha256` before replay, recomputes the study, requires byte equality with `--report`, and returns `verified: true` with the same false flags.
Mismatched hashes, changed menu/plan, non-compact inputs or reports over 4 MiB are errors; exit zero means calculation and verification completed, not qualification.

Documented runtime checks:

```sh
cargo test --locked --release -p qoredb-goals --test upstream_repair -- --nocapture
cargo test --locked --all-features -p qoredb --lib quorum::tests::cohort -- --nocapture
```

The first runs [the repair suite](../../crates/goals/tests/upstream_repair.rs): all ordered loss/withdrawal pairs on a canonical Array8 stripe across
direct, one-combiner and split-two routes and six rotations, checking exact recovery against original and D019 direct rows, packet/byte/operation/scratch/SHA
meters, source immutability, authorization, corruption, retry, stale/revoked state and manifest controls. The second runs [the quorum cohort tests](../../crates/engine/src/quorum/tests/cohort.rs):
already-pending views may share an Inspect exchange without changing scalar/grouped transcripts or replay, while malformed, unconfirmed, stale, term-changed,
new-head and policy-changed groups fail or require fresh authorized confirmation. `--nocapture` displays their diagnostic lines.

## Report reader

The report is `qoredb-goals/upstream-study/v1`, at most 4 MiB, compact JSON. Top-level fields: `schema`, `plan_sha256`, `plan`, `qualification_evidence`,
`hardware_verified`, `representative`, `deployment_authorized`, `control`, `scenarios`, `terms`, `ordering_bps`, `clocks`, `services`, `routes`, `prices`, `summary`,
`limits`. All four flags are false. `control` is the prior D063 summary; `scenarios` has seven scenarios in canonical order; `terms` echoes D063's two calibrations;
`ordering_bps` is D063's scan order rate. None is new D064 evidence.

### Topology and traffic

`routes` is ordered `direct`, `one-fixed`, `one-cycle`, `two-fixed`, `two-cycle`; each has `cycle` (packet graph) and `traffic` (seven scenario
bills). Nodes 0–5 are surviving helpers and node 6 is the lost-node target. For a six-step cycle, `PACKET = 4096`, `FRAME = 4160` (4 KiB
payload plus 64 B framing), `UNIT = 16 * PACKET = 64 KiB` and `CYCLE = 6 * UNIT`. Fixed routes pin roles; cyclic routes use
`node(role) = (step + role) % 6`.

* `direct` sends every helper's contribution to target 6.
* `one-fixed`/`one-cycle`: five helpers send 8 packets each to one leader, which sends 16 packets to the target; fixed pins role 0, cyclic rotates it.
* `two-fixed`/`two-cycle`: two leaders (roles 0 and 3) run groups of three; four non-leaders send 8 packets inside their group, and each leader sends 16 packets to the target.

`cycle.route` is `{groups, rotate}`; `cycle.packets` is the 6×7 source-to-destination packet matrix over the cycle; `cycle.operations[7]` charges
dense scaled-byte operations plus framing on both ends and target unit work; `cycle.scratch_bytes` is `(5 + groups) * CYCLE + 2 * FRAME * packet_count`
(inputs, hop ends, partials, output and readback). `traffic` has `block` (D062 repair block), `cycles = ceil(cold_repair / CYCLE)`,
`retry_cycles = ceil(cycles / retry_every)`, `extra_target = count * CYCLE - cold_repair` (derive `count = cycles + retry_cycles`), `donor[6]`, `tx[6]`,
`rx[6]`, `cpu[7]`, `ingress` and `fabric`. Whole cycles are billed with one retry per `retry_every` cycles or fraction; hot traffic is
`ceil(hot_repair / 2)` separately on endpoints 0/1 and target 6; donor base is `CYCLE / 2 * count`. `fabric` equals sum of `tx` and must equal
`ingress + sum(rx)`; [conservation](../../crates/goals/src/convergence/upstream/conservation.rs) independently re-derives packets, operations, scratch and traffic.

### Services, cells, frontiers and witnesses

`services` has ten entries in fixed order: 0 `separate` (no shared target port); 1–7 `shared` at each `plan.links_gbps` rate; 8 `common-cut`
(shared helper rate, fabric narrowed by `plan.narrow_gbps`); 9 `compute` (shared helper rate, endpoint CPU reduced to `plan.stress_bps`). Each
carries `case`, `shared_gbps`, `fabric_gbps` and `cpu_bps`.

Top-level `prices` has ten candidate rows: route × priority, in route order and `foreground` then `recovery` priority per route; `foreground` serves
foreground demand before repair, `recovery` reserves capacity for repair first. Each has `route`, `priority`, `bands[10]` (indexed by service) and
`phase_checks`. A band has `service`, `cells`, `minima` and `witnesses`. `cells` has
40 coordinates in owner-major order: `j -> [capacity_pct, 1 + floor(j / lanes.len()), lanes[j % lanes.len()]]`, with capacity 100 through
`plan.max_capacity_pct`, owners 1 through `plan.max_owners_per_2pb` and lanes from `plan.lanes`. A cell is `[first_pass_pct_or_null, failure_or_null]`;
failure is `[scenario_index, resource_mask, reason]` for the first failing scenario in scenario order. The cleared decision-lane mask keeps bits
for pool/source (2), helper/transfer/fabric/compute (4), target (8), selector (16) and stock (32); `reason` names the first late or over-limit
resource. `minima` is the nondominated integer frontier, sorted lexicographically by `[capacity_pct, owners_per_2pb, lanes]`, deduplicated, and
reduced so no earlier/equal capacity point has both no more owners and no more lanes. First pass at 100% has no prior failure tuple; null first
pass records the first failure at the cap.

`witnesses` are appended after scanning in `cells` order (j ascending, owner-major), only where a failure tuple exists and the point is retained in `minima`,
plus the final coordinate with `passed: null` when `minima` is empty. Each has `point`, `passed` (observation at `point` for that failure scenario, or null),
`failed_at` (preceding percentage, or cap if no pass), `failed` observation, `scenario` id and `reservation` (first phase quote for the failure). Validation replays every
retained passing point over all seven scenarios and rechecks each retained failure's mask and reason. `summary` has `designs`, `coordinates`, `trials`,
`audited_phases`, `frontier_order` (`["capacity_pct","owners_per_2pb","lanes"]`) and `prices`. `trials` sums sequential capacity attempts through each cell's
pass or cap; `phase_checks` counts four phase checks per checked allocation, summed into `audited_phases` within a bounded ratio to `trials`. `summary.prices`
aggregates rows per service/clock: `service`, `case`, `gbps`, `cold_fits` (`route:priority` rows with nonempty minima), `frontier` (nondominated union of their minima),
`recorded_device_ns`/`submitted_device_ns` (max device time or null with no cold fit) and `recorded_at_probe`/`submitted_at_probe` (fitting cold row count
when that probe fits, else zero). Separate emits all clocks; shared services match their own clock, so common-cut and compute emit the helper-rate clock.

### Clocks and integer boundaries

`clocks` has one entry per `plan.links_gbps` rate, with `gbps`, `recorded`, `submitted`, `min_prefix`, `schedules_at_probe` and `by_saved_rounds[0..=6]`.
D063 scan charges are kept; only dependent `Reply:1`/`Reply:2` rows have `saved_ns = 24000` and `caller_ns = 16000`, and saving `r` shared
rounds removes `4000 * r` fixed ns only there (`r = 0..6`). Every row must satisfy `fixed_ns + count * ns <= budget_ns`; `max_ns` is the largest
fitting integer (binary search; `null` fits nowhere, `0` only at zero), `next_ns` is the adjacent failing integer, `next_used_ns` its used budget
on the binding row, `binding` that row's label, `probe` tests `plan.probe_device_ns`, and `two_force_ns = max_ns / 2` (floor). `recorded` is
`by_saved_rounds[0]`; `submitted` is `by_saved_rounds[6]` (all seven submitted). `min_prefix` is the first 1-based by-saved-rounds index whose
schedule passes the probe (`null` if none). `schedules_at_probe` counts the 64 adjacency masks whose saved rounds (`6 - popcount(mask)`) fit.
[Clock code](../../crates/goals/src/convergence/upstream/clock.rs) checks both limit endpoints. Recorded scalar callers earn zero shared rounds;
submitted and by-saved-rounds schedules are hypothetical arrival-contract sensitivities, never credited to the recorded path.

### Demand, capacities and cost displacement

[Ports](../../crates/goals/src/convergence/upstream/ports.rs) and [sweep](../../crates/goals/src/convergence/upstream/sweep.rs) generate witnesses.
`ports::prepare` keeps D062 demand and adds route repair charges: `target = 2 * extra_target + attempts * metadata_bytes` (writes/readback/metadata), donor/pool reads,
private slots, source, extra pack attempts `ceil(extra_target / pack_bytes)`, selection step `max(selector_ns, ceil((prepare_ns + selector_ns) / lanes))`, and half-step
charge `ceil(step * attempts / 2)`. Scheduled cost per phase is `foreground * span` plus `ceil(repair_charge * new_due_bytes / repair_unit_bytes)`;
use the **increment** in cumulative due bytes, not the cumulative amount. Actual paid repair uses the restored bytes in that phase.

Restored capacity per second is the floor `capacity * block / work`. Port, compute and switch checks require `n * work <= capacity * block <
(n + 1) * work` and `ceil(paid * work / block) <= span * capacity`. Bandwidth is `gbps * 100_000_000` bytes/s; helper ports pay `tx + rx`,
capped by `min(simulation cap, bandwidth(helper_gbps))`, with member 5 taking simulation capacity index 4 (the slow/quarter-rate helper);
compute capacity is `cpu_bps * 4 / 5` (floor, 20% reserve) over seven endpoints; fabric capacity is `bandwidth(fabric_gbps) - shared_order`;
target ingress is the scaled model cap limited by any shared port; `shared_order` is `ordering_bps` for shared services and zero for separate
services, charged as target foreground and reserved from shared fabric. Separate ingress pays its separate ordering path. `ports::run` installs
capacities into the four D062 phases, runs the model and [independent audit](../../crates/goals/src/convergence/audit.rs), verifies every quote,
derives queue milliseconds by `ceil(debt * 1000 / rate)`, and reports `mask`, `reason`, `queue_ms`, `urgent`, `week`, `month`, `memory_bytes`,
`pool_bytes`, `target_ingress_bytes`, `all_hop_bytes` and `delivered[4]` (burst, 900 s urgent, seven-day week and 30-day month restoration).

Grouping displaces work: direct sends all fan-in to the target; one leader moves traffic into helper ingress/egress and leader compute;
two leaders add group aggregation and scratch/memory while reducing target fan-in. Rotation spreads leader cost over roles without
reducing aggregate accounting; fixed leaders concentrate it. Every hop pays sender tx and receiver rx; all-hop bytes include shared
ordering; hot repair, retries, metadata, selection, volatile working sets and readback remain charged. `common-cut` and `compute` show where a
narrower fabric or lower endpoint CPU displaces the limit; neither earns credit.

## Limits

The report `limits` array records: projected rates are not purchased capacity, power-cut evidence or deployment; recorded scalar callers earn zero shared
rounds and submitted cohorts change the arrival contract; scan prices agree across both term calibrations while representativeness and full-scale search
remain unproved; and an upstream helper must be independently authorized for source, operation and destination. Integer rate-block projections are not
hardware measurements, discrete queue stability or catch-up proofs. Reject unexplained bytes, failed neighbours marked as passes, authority shortcuts,
changed actions or inconsistent replay; stop before physical deployment if no complete joint price survives, and do not train a policy to pick a nonexistent survivor.
