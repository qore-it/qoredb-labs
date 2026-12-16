# One directory, two verified frames: `bench-proof`

Does sharing the proof of a sealed range remove a lookup without
changing what the database reads? Compare the two paths on the same
generated history and then on the **same repaired files**.

Nushell and Bash, from a release build:

```sh
target/release/qoredb-goals bench-proof --bin target/release/qoredb --work ./proof-middle --profile middle --rounds 24 --ranges 12 --sweeps 16 --budget examples/point-heavy.json
target/release/qoredb-goals bench-proof --bin target/release/qoredb --work ./proof-drift --profile drift --rounds 24 --ranges 12 --sweeps 16 --order reverse --budget examples/point-heavy.json --json
```

Use trusted executables and fresh disposable directories. The benchmark
**removes generated shards** for recovery tests. Never supply a real
store or tier. `--tier-work` selects an optional separate fresh parent.
The run has a 15-minute deadline. Choose fewer rounds, a larger repair
page or fewer sweeps on slower systems; keep the inputs identical
between comparisons.

## Inputs and controls

* Use the [demand profiles](demand-benchmark.md#workload) or a strict
  [count-only trace](../examples/demand-trace.json). Here the bound is
  2–255 rounds, default 12. A trace still has the 32 KiB file limit.
  `--trace` excludes `--rounds`, `--profile` and `--payload-bytes`.
* `--order forward` alternates which read policy goes first for each
  layout. `--order reverse` reverses the entire schedule. The report
  records the execution order. New trials use fresh store identities.
* `--ranges` is the repair page size, 1–256 ranges, default 64.
  `--sweeps` is the number of held-out replays per arm, 1–32, default
  one. At most 32,768 replay points per arm are admitted.
* `--budget` uses the [packing budget](packing-benchmark.md#try-a-different-budget).
  The optional [point-heavy example](../examples/point-heavy.json)
  offers 4.1 GB/s of point payload and 750 MB/s per survivor→target
  link. The default stays at 200 MB/s and 400 MB/s respectively.
  These are hypothetical provisions, not measured device rates.

## What the checker requires

1. Restore a common six-commit seed for compact-only, independent,
   greedy temporal, maximum-saving planned and adaptive packing. Run
   each with separate and [shared proof lookups](operator.md#share-a-proof-within-a-lookup).
   The only policy difference in each pair is `--share-proofs`.
2. Use the [three-connection growth protocol](demand-benchmark.md#timing-and-correctness).
   Read the pending range, the hot tail and previously placed versions
   while publishing. Keep the last six commits hot. Measure actual RPC
   overlap, preparation, publication, drain, CPU and point latencies.
   `all_arms_observed_overlap` is a measurement, not a scheduling promise.
3. Verify all public range bytes, offsets, links, placement, per-slot
   charges and exhaustive decisions independently. Check the exact
   `tier_proofs` response against those lengths. No request may skip
   a predecessor to save a lookup. Compare both arms' manifests,
   winners, plans, frames, shard bytes and counts.
4. From fresh bindings, run every external point healthy, under all
   six paired group losses and after all twelve ordered group rebuilds.
   Check the cold counters, the point pass and an exact retry. Complete
   feeds and audits must not consume a sparse proof.
5. Rebind both policies in turn on the **separate arm's** repaired
   catalog and coded files. Replay the held-out mix `--sweeps` times.
   Require identical point answers, shard charges by slot and manifest.
   A cold binding resets process counters, not the OS page cache.

The output is `report.json` (also stdout with `--json`). An operational
failure withholds the comparison. Older operators cannot supply the
new proof counters; use `bench-demand` for the older contract.

`comparison.pairs` reports values in **[separate, shared]** order.
One directory visit costs `116 + 36 × 6 = 332` record bytes. A
dependent point still fetches two verified frames. The budget counts
measured shard spans plus visited proof bytes per requested logical
payload byte. It does not count reused bytes as a second read or
assume saved catalog work also saves device reads. Unchanged packing
and placement must have unchanged fixed traffic and peak repair link.

`separate` and `shared` contain the live arms, independent evidence,
recovery passes and same-catalog replay. CPU is the change in the
server's user plus system ticks, not client time. Replay wall time
includes pinning and verification; the point percentiles exclude the
pin. Unavailable Linux process measurements are null. A model fit is
not a latency guarantee or multi-PB qualification. See [measurements
and counterexamples](verification.md#shared-proof-lookups-and-publication--2026-12-16).
