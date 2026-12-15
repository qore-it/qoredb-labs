# Sealed representation and repair: `bench-layout`

Does a smaller frame save allocated space? Does it put less load on
the busiest repair link **after** the new digests choose new slots?
Compare two layouts of the same acknowledged history and two real
repair policies on each layout. No existing database is an input.

Nushell and Bash, from the repository with trusted release binaries:

```sh
target/release/qoredb-goals bench-layout --bin target/release/qoredb --work ./layout-cost --operations 96 --partition-rows 4 --payload-bytes 4096 --ranges 9 --json
```

| Input | Default | Meaning |
|---|---:|---|
| `--operations` | 128 | 16–256 transactions **per namespace**: N seeded and N live |
| `--payload-bytes` | 2048 | 1–8192 generated ASCII payload bytes per put |
| `--partition-rows` | 16 | 1–N, with zero protected hot rows |
| `--ranges` | 16 | 1–256 catalog entries per recovery command |
| `--tier-work` | under `--work` | Optional separate fresh directory with an existing parent |

Use fresh paths. The runner creates private stores and eight slots per
layout, renames slot directories during outages and **deletes generated
copies** before each rebuild. Use `report.json` under `--work` for the
full observations. A failure withholds the comparison. A passing run
means correctness, **not** that the candidate won or met a service goal.

## What is measured

1. Create and back up one unsealed seed. Check each restored file
   against the same length and digest. Run original sealing first and
   [compact sealing](operator.md#compact-transaction-frames) second.
   Publish an identical second namespace, interleaving reverse points
   pinned to the seed. The namespaces are not two simultaneous writers.
   Record ACK and point latencies, load and drain times, preparation and
   writer time, catalog length before and after the first graceful close,
   and close latency. This includes normal shutdown work, not just trim.
2. Independently read every assigned file. Check names, lengths,
   checksums, directories, consecutive range endpoints, cumulative
   bytes, offsets and frame envelopes. For these first-version puts,
   independently generate the candidate codec bytes and hash. Verify
   the smaller winner or the unchanged original, identical cuts and
   decoded work, header delta and triplicate writes and read-backs.
   Only the external prefix contributes to the cost ratios. A short
   tail can remain, e.g. when the original 64 KiB target cuts a batch
   before its configured width. Feed replay and audit include the tail.
3. As in [bench-pool](pool-benchmark.md), verify every external point
   healthy, under all six two-pair losses and after repair. Check exact
   retries, missing attempts, failovers, read charges and complete replay.
4. For each layout, empty each member twice. Rebuild with the default
   donor order and [balanced donors](pool.md#balancing-donor-reads),
   alternating which goes first by target. Predict each page, compare
   **all** reported costs, carry loads across pages and rehash the full
   inventory after every walk. A target with no files still costs a
   catalog walk. Repair wall time includes command startup, walking and
   syncs, not the subsequent independent inventory.

`inventory.object_bytes` is one copy including directories;
`inventory.allocated_bytes` covers all three copies with block rounding.
`catalog_bytes` is measured after the final healthy pass. It is not
the sealed frame count. The original and compact passes have different
digests, so a smaller frame need not reduce the largest member or link.
`comparison.fixed_route_sensitivity` and `fixed_route_links` apply the
new lengths to **old assignments** for attribution only. They are not
observed placements. Timing order, random store IDs, short histories
and a shared local host rule out a general latency or skew claim.

## Interpreting the model

`arms[].model` retains the [three-copy audit and replacement
charges](pool-benchmark.md#budget-sensitivity). `links` gives two
8 × 8 matrices: row is the missing target, column is the donor. Peak
is the largest cell, not a sum across mutually exclusive outages.

For a target and every subset S of helpers, count bytes of objects
whose **both** possible donors are in S. Some member must carry at
least that sum divided by the size of S. The sample bound also charges
the largest indivisible object, rounding up to a byte. The 2/10/50 PB
link sensitivity instead scales the fractional constraint, not the
rounding or a single giant object. It holds the observed assignment
fractions fixed. A lower bound is not a schedule.

`comparison.foreground` tests one explicit **shared-channel** sensitivity.
For external logical payload L, original envelope bytes F, selected
envelope bytes C and selected single-copy object bytes B:

* 100 MB/s new logical payload costs `100 MB/s × (2F + 8B) / L`.
  Charge hot write and read, local range write and transfer read, then
  three external writes and three read-backs.
* 200 MB/s logical point demand and 64 MB/s logical sequential reads
  cost `(200 MB/s × C + 64 MB/s × B) / L`. Assume a verified frame
  per point and one complete read per scanned object.
* Add both to the one-member and one-pair floors. The link test still
  charges donor traffic only. Compare with 4 GB/s shared and 200 MB/s
  reduced donor-link capacity per decimal PB. Logical demand stays
  fixed as capacity scales. No overlap or audit credit.

These are illustrative offered rates, **not observed throughput** or
approved budgets. The model omits routing and index traffic, filesystem
amplification, compute, retries, backup, additional degradation and
cross-site commit. Separate channels require a different accounting.
See [the measured comparisons](verification.md#compact-sealing-and-balanced-repair--2026-12-15).
