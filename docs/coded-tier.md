# Four-group coded storage

`--tier-code DIR` stores four half-length pieces of each sealed main
range. Any two correctly placed, intact pieces recover the original.
Use it **instead of** `--tier-dir` or `--tier-pool`. The default stays
local. Coded storage does not replicate the catalog, hot tail, local
branch frames or commit decisions. Keep verified independent backups.

## Choose and provision

The [triple pool](pool.md) can answer with one verified copy. The
coded layout stores roughly two copies' worth, but every successful
read has at least two sources. Four smaller files can occupy **more**
filesystem blocks than three larger ones. Replacing a whole group
can read more donor bytes while writing less. Compare the actual
[space, read and replacement measurements](code-benchmark.md).

Use trusted durable storage meeting the [external tier requirements](operator.md#external-history-tier).
Create a dedicated directory outside the store with eight existing
real subdirectories `slot-0` through `slot-7`. Their pairs `(0,1)`,
`(2,3)`, `(4,5)` and `(6,7)` are groups 0–3. Each range has exactly one
assigned file per group. The slots are not eight independent sites.
Check mounts, power, permissions and common failure boundaries before
starting. Missing mounts must not expose local writable substitutes.
Never mix bindings, stores, organizations or administrative identities
in the same directories.

After verifying a backup, use one of the following forms:

```text
qoredb serve ROOT --socket PATH --tier-code DIR --partition-rows 16 --hot-rows 128 --tier-read frame
qoredb serve ROOT --socket PATH --tier-code DIR --tier-paused --tier-read auto
qoredb status ROOT --tier --tier-code DIR
qoredb backup ROOT PACKAGE --tier-code DIR
```

Existing sealed ranges move without `--partition-rows`. The usual
partition, [compact frame](operator.md#compact-transaction-frames) and
frame-proof format warnings still apply. A coded attachment does not
change the logical locator or proof format. The path and policy are
**not** saved in the catalog. Supply `--tier-code DIR` to every direct
command opening the store, including `recover`. A `.qpk` in a slot,
an unassigned sibling and a cached proof cannot replace a missing
piece. Do not use `--mirror-dir`, `repair-tier` or `repair-pool` here.

## Serving and health

All eight slots must be bound to start active placement. With missing
directories in at most two groups, serve with `--tier-paused`. This
stops transfers and persistent proof builds, not hot commits. Existing
proofs still work. Rebind after replacing a directory. If a transfer
fails, stop, check the mounts and use normal recovery before resuming.

Missing files and wrong lengths can be skipped. A changed directory
identity, unsafe file or unexpected I/O error is not a routine erasure.
The reader tries independent pairs of pieces, checking the reconstructed
frame against its trusted proof or the entire object against its
catalog hash. A successful point does not verify other frames or all
four pieces. If no pair verifies, the store refuses service rather
than inventing absence or using less history.

Live `{"op":"tier_code"}` and offline `status ROOT --tier --tier-code DIR`
report `store_id`, `head`, `external_through`, `external_ranges`,
`external_bytes` (the original range bytes once), `enabled`, `shards`
(four or zero) and `available_mask` (bit i means slot i is attached,
not that its data is sound). The remaining counters reset on service
bind, excluding open checks. An offline status starts at zero.

* `shard_reads`, `read_bytes` and `slot_read_bytes` include pieces
  involved in rejected pairs, counted once per actual span read.
  `missing` and `invalid_lengths` do not charge a body read.
* `pair_checks`, `pair_rejections` and `verified_reads` distinguish
  attempted combinations from completed logical reads. A rejected
  combination does not by itself identify which piece is wrong.
  `tier_reads` still reports the logical, verified frame or range.
* `created`, `reused`, `written_bytes` and `readback_bytes` are physical
  transfer work. Staging precedes publication. These counters are not
  a durable progress record or an atomic sample with other RPCs.

## Offline repair and migration

Stop the service and wait for exit. Check the catalog and bindings.
Use real replacement directories for both slots in a lost group.
Choose **one** mode and repeat it for every page:

```text
qoredb repair-code ROOT --tier-code DIR --source-dir LEGACY --ranges 32
qoredb repair-code ROOT --tier-code DIR --ranges 32
qoredb repair-code ROOT --tier-code DIR --group 1 --withhold 0 --ranges 32
```

* **Seed:** To switch from an existing single tier, keep `LEGACY`
  separate, intact and read-only. Every source object must match the
  catalog. Verify a complete scrub without `--source-dir` and audit
  the new binding before switching. Never delete the source as part
  of seeding. An older location may become incomplete after new writes.
  A portable backup and restore is another way to start from local
  sealed bytes, including when moving from a triple pool.
* **Scrub:** No selector checks all four assigned pieces, reconstructs
  the authenticated object and replaces only missing or damaged pieces.
  Fewer than two verifying pieces requires an independent good source.
* **Group:** `--group 0..3` checks the target first and renews only that
  group's assigned piece. Unlike a full replica, a healthy target still
  needs another piece for verification. With `--withhold 0..3` a
  different group is excluded from body reads and its directories can
  be absent. Otherwise provision all eight slots. This is not a scrub
  of the helpers. Restore normal bindings and scrub afterward.

`--ranges` bounds visited catalog entries (1–256, default 32).
Start at `--after 0`; pass the result's `next` to `--after` until
null. Keep the selector and store fixed. Retry an interrupted page;
each replacement is atomic, the page is not. `scanned_ranges` counts
visited ranges. `shard_bytes` is the sum of their rounded half lengths
for **one** group. `source_read_bytes` is separate from the eight
`members` rows. Those report `checked`, `missing`, `damaged`, `created`,
`repaired`, `read_bytes`, `written_bytes` and `readback_bytes`. Include
read-back and every rejected donor in the cost. A staged file from
an interruption is reusable only after verification against a newly
authenticated reconstruction. See [the format and checks](architecture.md#d027--change-redundancy-without-changing-logical-locators).
