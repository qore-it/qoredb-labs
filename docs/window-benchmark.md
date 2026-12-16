# Coded placement with a backlog: `bench-window`

How much does a scheduler gain by seeing **already sealed** ranges?
What did it cost to have that many unprotected local objects? Compare
the same generated history with `balanced`, `online` and `window`.
Only the last policy sees more than the next object. The product never
pauses for visibility. The benchmark deliberately can.

Nushell and Bash, from a release build:

```sh
target/release/qoredb-goals bench-window --bin target/release/qoredb --work ./staged --sizes examples/placement-sizes.json --ranges 6
target/release/qoredb-goals bench-window --bin target/release/qoredb --work ./immediate --sizes examples/placement-sizes.json --ranges 6 --backlog 1 --seed-package ./staged/package --order reverse
target/release/qoredb-goals bench-window --bin target/release/qoredb --work ./nine --sizes examples/placement-sizes.json --ranges 6 --backlog 9 --protection-ms 5000 --seed-package ./staged/package
```

Use only trusted binaries, fresh disposable work directories and
generated six-position seeds. This runner hides directories and
deletes generated shards during repair. The [workload and seed
rules](placement-benchmark.md#workload) are the same as `bench-placement`,
including `--profile`, `--rounds`, `--payload-bytes`, `--small-bytes`,
`--sizes` and `--seed-package`. A new identity can change the exact
lengths as well as digests. For comparisons, match the seed digest,
request fingerprint and sealed manifest. `--tier-work` optionally
selects a separate fresh root. Each run has a 15-minute deadline.

## Timing and evidence

* Hold the partition width and hot suffix at six positions each. Use
  compact-only, independent and planned encoding controls. Verify the
  planned winner with the exhaustive packing oracle. Give all three
  measured arms that representation, the same seed, shared frame
  proofs, foreground writes and concurrent point requests. Count
  actual RPC overlap, not just the existence of a reader thread.
  `--order reverse` reverses the policy order, not the history.
* `--backlog 1` runs with protection active, observing each installed
  prefix before offering the next round. `--backlog N` (2 through
  the range count, default the full count) seals at most N ranges
  with transfers paused, then closes and reopens for active drain.
  Repeat with the next N; the last group may be short. This is an
  intervention, not a recommendation to turn off protection.
* For each newly eligible range, time from **before** the commit
  that clears the hot-row threshold until first observed coverage.
  Include the commit, sealing, deliberate accumulation, shutdown,
  restart, coding, publication and observation lag. This bounds time
  from eligibility, not from the first write of a hot range. A single
  poll can confirm several ranges. `--protection-ms` (1–900000,
  default 5000) tests the maximum of these local observations.
  Preserve `growth.protection_us`, `epochs`, per-bind planning and
  writer times and process CPU ticks where available. Ticks are
  sampled before shutdown, not a device or cluster energy measure.
* Replay each assignment independently from the control's actual
  encoded lengths and the known release schedule. Compare live
  prefix reports, decision counts, preview work, mask census and
  all four role files. Demand unchanged identity, padding, parity,
  proof coverage and reads. A one-object window must reproduce
  `online`. See [the policy](architecture.md#d033--replan-only-the-sealed-backlog).
* Run `code_replay` across the entire protected prefix. Check every
  cursor, count, pending suffix, proof size and the absence of shard
  reads. Check all six two-group outages and all twelve ordered
  rebuilds as in the [placement protocol](placement-benchmark.md#evidence).
  Verify the complete inventory again after each rebuild. `--ranges`
  bounds both catalog replay and repair pages (1–256, default 32).

## Price the same work

Use the [packing budget](packing-benchmark.md#try-a-different-budget)
or supply `--budget FILE`. No new limit changes the qualification
profile. Charge the **actual external logical payload**, excluding
the hot tail. A uniform, independently checked point pass has the
same byte rate as the fourfold held-out control. Check both shard
and proof bytes before using the one-pass denominator.

Include the [placement marker charges](placement-benchmark.md#price-and-bounds)
at 108 or 172 B. In addition:

* For growth, count the full encoded length of every newly previewed
  later object. No cache benefit after a restart. The measured
  preview count is zero for single-step growth; on a fully staged
  epoch it is N−1 for `window`. Each arm must write and read back
  exactly four half-pieces per range with no relocation.
* Account for extra service starts. The first drain reads the first
  and last local boundary. Each later epoch opens twice with prior
  external history: charge the first and prior last objects at two
  rounded halves per open, plus the last local boundary on drain.
  Model sixteen route visits per extra start, at 112 B for the first
  local route and 268 B plus the placement wrapper thereafter. Include
  seven proof-record visits per pair of later starts. These are
  explicit byte allowances, not a count of physical device requests.
* In addition to ordinary audit traffic, charge a separate paged
  assignment replay at the observed record length (332 B per six
  positions), the full route per page, and reserve one maximum
  horizon suffix for a partial audit from zero. On a drained prefix
  the paged verifier itself must read no additional records. Preserve
  `unshared_preview_control_bytes`: the sum of all later visible
  records priced repeatedly at each decision. Do not charge both.

`report.json` and `--json` use `qoredb-goals/bench-window/v1`. Failure
withholds `comparison`. `passed` means the observations agreed, not
that a policy fit. Inspect `fits_model_only`, `protection_within_screen`
and `fits_both_and_delay` separately. `width_sweep_model_only` varies
visibility from 1 to 9 for the chosen backlog. `backlog_sweep_model_only`
varies staged group size through min(32, history length) with visibility
capped at nine. Neither sweep supplies timing observations. See the
[measured crossovers and misses](verification.md#sealed-window-placement--2026-12-16).
