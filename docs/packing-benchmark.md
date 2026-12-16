# Version packing: `bench-pack`

When is reading an extra version worth the storage and recovery
savings? This comparison changes the representation **before** coding.
It measures the new file placement rather than scaling the old hashes.
For a choice between competing references and measurements under
concurrent reads and growth, use [bench-demand](demand-benchmark.md).

Nushell and Bash, from a release build with a fresh work path:

```sh
target/release/qoredb-goals bench-pack --bin target/release/qoredb --work ./pack-cost --operations 96 --payload-bytes 4096 --partition-rows 4 --keys 2 --shape revisions --ranges 9 --budget examples/pack-budget.json --json
```

Use a trusted operator binary. The runner creates disposable stores
and slot directories, hides pairs and **removes generated shards**.
Do not supply production storage. `--tier-work` optionally selects a
separate fresh directory for all placements.

| Input | Default | Meaning |
|---|---:|---|
| `--operations` | 128 | 16–256 puts per half: N seeded, N live |
| `--payload-bytes` | 2048 | 1–8192 ASCII bytes per put |
| `--keys` | 2 | 1–2N entities, revisited round-robin |
| `--partition-rows` | 16 | 1–N, original byte limits still apply |
| `--ranges` | 32 | 1–256 range endpoints per repair command |
| `--shape` | `revisions` | Generated profile below |

* `revisions`: fixed pseudorandom alphanumeric body by key with a
  fresh suffix of up to 64 bytes. At 64 bytes or fewer there is no
  stable prefix.
* `churn`: independently generated alphanumeric values at every write.
* `shift`: revisions in the seed, churn after it.
* `template`: repeated account-status fields with a changing suffix.
* `printable`: changing printable ASCII, including characters requiring
  JSON escaping. This is not arbitrary encrypted binary data.

These are controlled contrasts, not representative organization data.
Keys, request IDs, mutations and payloads all enter the workload digest.
The generated store ID affects physical bytes and placement. Repeat
with fresh paths to test sensitivity to placement.

## What must agree

1. Restore the same byte-verified unsealed seed for compact-only
   (`off`), independent and temporal packing. Append the same live
   half, interleaving reverse historical reads at old cuts. Use
   [coded placement](coded-tier.md) with frame proofs in all arms.
2. Reassemble each object from its systematic pieces. Check the
   original hash, padding, all four placements, parity, offsets,
   checksums and frame lengths. Independently serialize the expected
   binary body and recompute Zstandard candidates using the same
   library, **not** engine selection code. Check each winning envelope
   and exact reference bytes, including the predecessor hash. Reject
   chains, cross-range jumps, skipped predecessors and changed cuts.
   Verify full ordered feeds and audits, including any local tail.
3. Serve every external position at its own historical cut, healthy
   and under all six two-group outages. Require the correct predecessor
   and content. Charge one verified span per independent frame and
   two per reference, rounded out to coded symbols. Check slot bytes,
   attempts, a retry, feed and audit. Repeat healthy after recovery.
4. Empty each group with each other group withheld. Compare every
   repair page with the independent route and byte predictions. Recheck
   the full physical inventory after every one of the 12 rebuilds.

`report.json` contains the three arms, byte changes, catalog and external
allocation, timings, point charges, failure cases, source-to-target
flows and cost estimates. Failure withholds the comparison. A passing
run establishes the checks, **not** feasibility or production approval.
Timing order is fixed. `anchor_decoded_bytes` is the canonical length
of additionally decoded anchors on the point pass, not CPU or device I/O.

## Try a different budget

The optional `--budget FILE` is a strict JSON object of at most 16 KiB.
Copy [the illustrative profile](../examples/pack-budget.json) and change
the numbers. The report includes the values, exact file SHA-256 and
whether the bytes were supplied or built in. No credentials, host
paths, permissions or approval status belong in the profile.

* `history_bytes` is retained logical application payload. `audit_seconds`
  and `repair_seconds` are the complete audit and replacement windows.
* `growth_payload_bps`, `scan_payload_bps` and `point_payload_bps` are
  offered **logical bytes per second**, not operation counts.
* `shared_bps` and `link_bps` are usable **bytes per second**, after
  any desired reserve. The latter applies to each survivor→target
  link. Only offered workload rates may be zero.

Each arm's `assessment` applies those inputs to the observed expansion
and the [coded transfer model](code-benchmark.md#planning-model).
Count a proof-record touch for **each** selected frame and each
referenced anchor. Charge the actual coded point spans, original hot
ingest bytes, sealed movement, publication, read-back, scan, audit
and a complete catalog walk and group replacement with no audit
credit. The standard 2/10/50 PB `prices` remain separate and unchanged.

`shared_status` distinguishes a miss on audit plus repair alone from
additional foreground pressure. `link_status` distinguishes an
impossible even split over eight direct flows from a peak on this
placement. `missing_shared_bps` and `missing_link_bps` give the separate
deficits. `max_point_payload_bps` is the rate left after the other
charges at the measured point mix; null means even zero point demand
would not fit. It is a bandwidth ceiling, not a measured serving rate.

The model omits CPU saturation, index maintenance beyond frame proofs,
cross-site publication, backup and further failures. It assumes full
history access at the observed mix. Never count a favorable profile
as a pass for a different workload, owner or topology. See
[measured results](verification.md#version-packing--2026-12-15).
