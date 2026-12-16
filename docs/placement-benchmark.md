# Coded repair links: `bench-placement`

Does moving the **same four pieces** to different slots let a group
rebuild fit on the available links? Compare digest placement, a fixed
cycle and least-loaded buckets. The test uses the real operator,
not a simulated storage backend. Only the bandwidth projection and
the extra sixteen-pattern comparisons are models.
For the running sixteen-pattern policies, measured backlog and time
to protection use [bench-window](window-benchmark.md).

Nushell and Bash, from a release build:

```sh
target/release/qoredb-goals bench-placement --bin target/release/qoredb --work ./placement --profile churn --rounds 16 --ranges 8
target/release/qoredb-goals bench-placement --bin target/release/qoredb --work ./periodic --profile periodic --rounds 64 --small-bytes 512 --seed-package ./placement/package --order reverse
target/release/qoredb-goals bench-placement --bin target/release/qoredb --work ./unequal --sizes examples/placement-sizes.json --budget examples/pack-budget.json --json
```

Use fresh disposable work directories and trusted binaries. The
runner hides slot directories and **removes generated shards**.
Never supply an operating catalog, tier or production backup.
`--tier-work` selects a separate fresh placement root. The deadline
is 15 minutes per comparison.

## Workload

Every round has six positions: three successive versions of each
of two interleaved keys. A final six positions stay hot. Each round's
payload length is per position, not per range. By default there are
16 rounds and `--payload-bytes` is 4,096. Accept 2–255 rounds and
1,024–8,192 large payload bytes. For variable-size profiles,
`--small-bytes` defaults to a quarter of the large size, minimum
128 and strictly smaller than the large size.

| `--profile` | Generated changes |
|---|---|
| `churn` (default) | Fresh large bodies every time |
| `periodic` | One large range followed by seven small, repeating |
| `alternating` | Large, small, large, small |
| `burst` | First third large, rounded up; then small |
| `ramp` | Linear increase from small to large, rounded down |
| `revisions` | Large bodies with 16-byte then 1/32-length suffix edits |

Use `--sizes FILE` **instead of** those four generation flags to
specify an [ordered list of sizes](../examples/placement-sizes.json).
The strict `qoredb-goals/placement-sizes/v1` file must be regular,
at most 16 KiB, with 2–255 sizes in 128–8,192. It supplies no
identifiers or payloads. Use only authorized sizes; histories are
still generated. The hot tail repeats the last size.

Fresh stores have different identities, which can change even the
digest control's placement. To reproduce an earlier history use
`--seed-package DIR` with a generated benchmark's six-position
package. The runner copies the two regular files (manifest ≤64 KiB,
catalog ≤8 MiB) into new work, verifies and restores the copy, and
checks the exact unsealed feed and audit against the generated first
six requests. A seed is not an arbitrary import. The first round must
match. Compare the seed SHA-256, full request fingerprint and ordered
range manifest before attributing a change to placement.

## Evidence

1. Produce compact-only and independently compressed encoding controls.
   Then measure three `planned` packing arms with shared proofs and
   the same seed. `--order forward` runs digest, cycle, balanced;
   `reverse` reverses these three. Results use canonical order.
2. Follow the [growth protocol](demand-benchmark.md#timing-and-correctness).
   Read each version four times before sealing and four times once
   external, and query the hot tail. The first and last rounds have
   different overlap opportunities. Inspect actual RPC overlap,
   point and commit percentiles, CPU and drain time.
3. Compare every live `code_placement` prefix with independent
   assignment from range order, byte length and digest. Reassemble
   all four shards, including padding, verify parity, frame winners,
   predecessor links and answers. Check that **only** slot membership
   changes. Directory enumeration is not considered assignment evidence
   unless those checks pass.
4. Without repeating the placement flag, check all external positions
   on a healthy bind, under all six two-group outages and after repair.
   Check retries, feeds and audits. Rebuild each target group with each
   other group withheld. `--ranges` bounds the ranges per repair call
   (1–256, default 32). Check each member's work page by page, all
   twelve source-to-target matrices, the rebuilt inventory and the
   offline placement report. The inferred links are not network probes.

`report.json` retains the controls, arms, charged work, failures and
the comparison. `--json` also prints it. Failure withholds the
comparison. `passed` means the measurements were consistent, not
that all policies met the assumed limits.

## Price and bounds

Use the [packing budget](packing-benchmark.md#try-a-different-budget).
Retained payload is the sum of **actual external payload** lengths,
not the maximum length times position count. Point demand divides
by four times that sum. On top of the ordinary code and proof bill,
price the 108-byte marker for each mapped placement: one retained
copy, one visit per held-out point, one per modeled catalog page
on scans and renewal, and six touches per range for preparation,
installation and update of both seal and transfer. These are explicit
steady-state accounting assumptions, not measured catalog device I/O.
Report allocated bytes separately. Look at both `required_shared_bps`
and `required_link_bps`; neither can substitute for the other.

`comparison.model.prefixes` records each successive half-shard weight
and all three busiest link totals. Let H be total bytes in one group
and M the largest individual piece. Each group pair has four links,
so any assignment needs at least `max(ceil(H/4), M)` on one link.
There is another bound. Relative to the largest object's slot bits,
give weight two to each matching pair, one to each opposite pair
and zero to mixed pairs. The largest contributes `12M`. Any other
piece matching k bits contributes `2·C(k,2) + C(4−k,2) ≥ 3` times
its weight. The six group pairs have total weight 18. Thus any
assignment needs at least `ceil((H + 3M)/6)` too.

The eight [parity rows](architecture.md#d032--balance-coded-repair-links-before-publication)
have a stricter limit. Only the complementary row can avoid sharing
a link with the largest object. For each possible count of the next
heaviest pieces assigned to that complement, take the larger of their
sum and M plus the largest remaining weight. The smallest such value
is a lower bound, **not** a claim of attainability.

Two additional controls allow all sixteen patterns:

* `sixteen_way_model_only` chooses the smallest descending vector of
  the six affected current link loads, breaking ties by pattern load
  then number. It has no knowledge of later weights.
* `offline_model_only` knows all weights. Assign largest first,
  minimizing the descending vector of 24 link loads, then try up to
  64 improving single moves or pair swaps. Verify the final masks
  independently in original order. This is a feasible assignment
  **for the link model**, not proof of optimality. It charges neither
  waiting for future payloads nor relocating already durable shards.

Neither modeled control is a serving option. Extrapolating a small
sample's imbalance assumes the same proportions persist over the
entire domain. Real placement can smooth out or become more skewed.
See the [measured results](verification.md#coded-slot-placement--2026-12-16).
