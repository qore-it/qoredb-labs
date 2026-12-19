# D063 finite price replay

Reproduce the finite-price study from [D063](finite-protocol.md). The calculation is deterministic,
not a hardware measurement, representative workload or deployment authorization. Exit zero means
the calculation or verification completed, not that a design qualified.

## Trust boundary

The [plan](finite-plan.json) pins the protocol digest, the frozen capture digest
`67c2f8efdd717e75b9bbbcef343d86611563250e2880ebfe6a2faee50fd6510c` and D062's bundled review digest
`82a6fa2c7be342c19c08c2ae07fa63ec9c05e3cdb71a9d24ae696d8219d1b22c`. The default study uses the
committed [capture](finite-inputs.json), digest-checking its serialized bytes, and reconstructs the
ten D048 records from the scalar history, extracting the committed documents. The code pins the document digest and D062
control receipt. A digest identifies bytes; it does not certify provenance.
[Decision](finite-063.json) binds the report digest in `evidence_sha256`.
Files, source notes and historical advice never supply code, executable paths or
operator permissions.

Physical replay is separate: it recaptures D047 InlineSeal traces and validates the D048 report with
the original pinned binaries. Capture pins are file report
`a138380bef1d064af219f9db2ba510dcba9c012b515d0ef22efcbf6d01184532`, wave report
`3fbf599910810629f131bb62a03813976e7de1072b42f2b797a7ef1bbe50a90f`, file binary
`09737ea604511a33abf7b0d76a79cfb0cb29e7d3e8890cfec7ed69678aa9648d` and wave binary
`2c5a40babd0516dfef62e6895605e0f177fa37321fc14bd72f78f057e16b87de`. A recapture is accepted only
if it reproduces the frozen input bytes exactly; physical replay still reports qualification false,
hardware unverified and deployment unauthorized.

## Deterministic commands

From the repository root, with a fresh report path that does not exist yet. These lines work in
Nushell and Bash. Use the published report digest, not the digest of the decision file.

```sh
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out finite-review.json --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report finite-review.json --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --json
```

`finite-prices --out` prints a `qoredb-goals/finite-receipt/v1` receipt with the report digest, plan
digest, summary and `verified: false`. `verify-prices` checks the stored report digest, recomputes
and requires byte equality, returning `verified: true` and `physical_replay: false`. Any mismatch
is an error.

Optional physical replay uses placeholder paths for existing trial directories and original pinned
binaries; paths must come from the local evidence store:

```sh
target/release/qoredb-goals price-inputs --file FILE_DIR --file-sha256 a138380bef1d064af219f9db2ba510dcba9c012b515d0ef22efcbf6d01184532 --file-bin FILE_BIN --wave WAVE_DIR --wave-bin WAVE_BIN --out fresh-inputs.json --json
target/release/qoredb-goals verify-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --report finite-review.json --sha256 4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322 --file FILE_DIR --file-bin FILE_BIN --wave WAVE_DIR --wave-bin WAVE_BIN --json
```

`price-inputs` writes a fresh capture whose digest must match the frozen capture to be usable by
`finite-prices`. Passing any of `--file`, `--file-bin`, `--wave` or `--wave-bin` to `verify-prices`
performs recapture with the injected file-report pin and requires exact equality with `--inputs`;
pass all four for complete replay.

## Menu units and labels

Menu values are integer choices, not fitted constants: `capacity_pct` is 100–300 in 1% steps
(starting at 100; the prior percentage is the adjacent failure), `owners_per_2pb` is
1–`max_owners_per_2pb`, and `lanes_per_owner` comes from the lanes menu. Capacity is a percentage
of provision; owners scale by `owners * pb / 2`; links are integer Gbit/s. Device ceilings, the
32 µs probe (`probe_device_ns`), the 16 µs caller turn and read cost are integer nanoseconds.
Coordinates are owner-major: index `j` has `owners_per_2pb = 1 + floor(j / lanes.len())` and
`lanes_per_owner = lanes[j % lanes.len()]`.

`control` is the frozen D062 receipt, not new D063 evidence. `shared` and `dedicated` are the two
link assumptions (shared ingress budget versus separate links); `coalesced_shared` and
`coalesced_dedicated` are hypothetical sensitivities removing only consecutive View round trips,
never bytes. `local_device` and `two_force_at_probe` are diagnostic labels/counts.

## Rows, crossings and frontiers

A band is one link assumption for one price. `crossings` has one entry per coordinate, ordered
`[first_capacity_pct, prior_failure_or_cap_failure]`. The first field is the first passing
percentage, or `null` if no capacity through `max_capacity_pct` passes. The second is `null` when
the first pass is 100%; otherwise it is the failure tuple `[calibration, scenario, resource_mask]`,
including the terminal failure when no pass exists. `calibration` is 0 for D029 and 1 for Guarded
pressure; `scenario` indexes `scenarios`; `resource_mask` is the outcome bitmask after clearing the
separately priced decision-lane bit (zero is pass and never stored in a failure tuple). It reports
the first failure in calibration-then-scenario order, not all failing regimes or hidden reasons.
Bits 2, 4, 8, 16 and 32 denote media, transfer, target, selection and stock respectively.
An absent capacity crossing says nothing about a device ceiling. A first pass does not imply
that all larger allocations pass.

`minimal` and `frontier` are per-link nondominated vectors. `minimal` keeps
`[capacity_pct, owners_per_2pb, lanes_per_owner]` not dominated in all three coordinates.
`frontier` keeps `[capacity_pct, owners_per_2pb, lanes_per_owner, max_device_ns]` with device time
maximized; `probe_frontier` is the three-coordinate set for designs where the 32 µs probe fits.
Dominance is exact over the enumerated integer menu and crossings, with adjacent witnesses checked
by the audit.

## Report schema reader

The report is `qoredb-goals/finite-prices/v1`, at most 4 MiB. Top-level fields: `schema`; false
flags `qualification_evidence`, `representative`, `hardware_verified`, `deployment_authorized`;
`plan_sha256`; `plan` (echoed menu); `source` (pins, domain, physical files, gaps, `local_best_ns`,
ten windows); `control` (D062 prior receipt); `calibrations` (D029 then Guarded pressure workload);
`scenarios` (seven in order); `limits` (six levers); `terms` (per-window posting, vocabulary and
literal counts); `rank` (bounded rank probe `qoredb-goals/finite-rank/v1` with shape controls,
meters and traces); `clocks`; `candidates`; `diagnostics`; `summary`; and `limitations`.

`clocks` has one profile per unique serving/term choice: `serving`, `terms`, `ingress_bps` and
`links`; each link has `gbps`, `charges`, `recorded` and `coalesced`. A `Boundary` reports
`ceiling_ns`, `binding` (limiting charge label), `next_ns`, `budget_ns`, `used_ns`, `next_used_ns`,
`probe_fits` and `second_force_ceiling_ns`. A `Charge` reports `label`, `budget_ns`, `count`,
`fixed_ns`, `saved_ns`, `wire_bytes`, `wire_ns`, `index_bytes` and `caller_ns`. `ceiling_ns` is the
largest integer device time that fits: `null` fits nowhere, `0` fits only at zero; `next_ns`
is the adjacent failing integer time.

`candidates` has 60 rows: `id`, `clock` (index into clocks), `bands` (links + 1; band 0 is
dedicated, band k+1 is shared at that link), `audited_phases` and `bands[].shared_gbps`. Each band
has `crossings` and `minimal`. `summary` has `designs`, `coordinates`, `capacity_trials`,
`audited_phases`, field-order arrays `frontier_order`, `probe_frontier_order`, `crossing_order`,
`failure_order`, and `prices`: per link `gbps` plus `shared`, `dedicated`, `coalesced_shared` and
`coalesced_dedicated`. Each priced entry has `cold_designs`, `positive_device`, `probe_designs`,
`two_force_at_probe`, `local_device`, `probe_frontier` and `frontier`.

`diagnostics` reports each candidate's necessary shared-link rate through growth, all separate-link
cold masks at the largest allocation for each term distribution and the first failed workload.
`dedicated_margins` contrasts the cold ledger at each separate-link minimum with the preceding
failed percentage on that workload. The [calculation](finite-063.md) explains why a lower bound
is not a new admitted price.

## Evidence limits

Cold crossings are exact integer outcomes over checked D062 workloads and ten reconstructed records;
they are projections, not a protected device or multi-PB deployment. The rank probe compares all
visible prefixes against exact scan and exercises bounded Side suffixes, missing coverage, withheld
representatives and unavailable dictionaries with authorized exact-scan fallback. Its controls are
diagnostic and bounded: full-scale search, catch-up stability, cost and independence remain
unproved. Both term distributions and all seven operating rows must fit one price; separate links
and coalesced views are sensitivities.
