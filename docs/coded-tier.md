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
frame-proof format warnings still apply. Without grouping the default
`digest` placement keeps the old locator and proof format. The path is **never** saved in
the catalog. Supply `--tier-code DIR` to every direct
command opening the store, including `recover`. A `.qpk` in a slot,
an unassigned sibling and a cached proof cannot replace a missing
piece. Do not use `--mirror-dir`, `repair-tier` or `repair-pool` here.

## Grouped extents

**Verify a portable backup first.** On a new coded tier, select
`--code-extent-ranges N` (2–256) or call `Store::with_code_extents(N)`.
The first published transfer fixes the width. Older operators cannot
open the store, even with `digest` placement. Omit the flag to inherit
the committed width. An already external prefix cannot switch between
individual and grouped files or change width. To change layout, restore
a verified portable backup to a fresh store and provision a new tier.

```text
qoredb serve ROOT --socket PATH --tier-code DIR --code-extent-ranges 32 --tier-read frame
qoredb status ROOT --tier-code DIR --extent-layout
```

The width is a **maximum**, not a target that holds back publication.
The service takes up to N consecutive ready ranges, capped at 8 MiB
encoded (an existing indivisible larger range stands alone). It
concatenates the assigned half-pieces in each occupied slot into
one immutable `.qex` file. A single ready range publishes immediately.
Frequent singleton extents cost metadata without reducing the file
count. Do not pause protection to force grouping.

All grouped transfers install permanent frame proofs, even if the
current binding uses `whole` or `auto`. Unrelated ranges are not
read to answer a point. `frame` and `auto` use the stored proof;
`whole` verifies the selected **original range**, not all the other
pieces in the file. The same four roles and slot policy apply to each
range. One damaged piece can require replacing the **entire slot file**.
For a partly damaged file, [copy-on-write repair](#copy-on-write-repair)
can reduce the bytes written during that replacement.

`{"op":"code_extents"}`, `Client::code_extents()`, `Store::code_extents()`
and `status --extent-layout` give `store_id`, `head`, `external_through`,
`external_ranges`, `external_bytes`, `width`, `durable`, `extents`,
`files`, `coded_bytes`, `marker_bytes` and `reference_bytes`. A requested
but uncommitted width has no census. Conventional files report width
zero and no extent charges, not zero external coverage. For a grouped
prefix the extra catalog cost is 64 bytes plus 76 per range, beyond
the ordinary proof and any placement marker. Readiness adds
`code_extent_ranges` only for a selected or inherited width.

## Choosing a placement

**Verify a portable backup first.** A new coded tier defaults to
`digest`. Before the first external transfer, choose a policy for the
entire prefix. All policies rotate the same four roles using the
range digest. They differ only in which slot within each group
receives its half-length piece.

```text
qoredb serve ROOT --socket PATH --tier-code DIR --code-placement balanced --partition-rows 16 --tier-read frame
qoredb status ROOT --code-layout --tier-code DIR
```

* `digest` takes four slot bits from the object hash. It needs no
  new metadata and is compatible with existing coded stores.
* `cycle` advances one row per transferred range. Every eight ranges
  distribute **counts** equally across every pair of groups. If large
  ranges repeat every two or eight transfers, the same links can still
  carry most of the bytes.
* `balanced` picks the row with the lowest total of rounded half
  lengths so far. The lowest row number breaks ties. It accounts for
  actual encoded lengths, not the number of keys or mutations.
* `online` chooses among all sixteen slot patterns. It minimizes
  the six affected links' current loads, comparing from busiest
  to quietest, then the pattern's byte total and number.
* `window` plans with the next range and **up to eight more already
  sealed ranges**, installs only the first assignment and replans.
  It does not wait for data. With one range ready it makes the `online`
  choice on the same prefix. It can cost more or do worse than
  `balanced`; use the [backlog comparison](window-benchmark.md).

None of these modes moves earlier pieces, protects the catalog, or
reduces the number of bytes a group rebuild must read from donors.
**Do not pause protection to manufacture a bigger window.** Local
durability of acknowledged writes is not independent group coverage.

The first successful non-`digest` transfer stores a
checksummed layout marker and new locator tags. Older operators
refuse the store, even for backup. A paused binding that made no
transfer does **not** commit a choice. On restart, omit the flag
to inherit the committed mapping, including the accumulated
weights. If the first publication never committed, specify the
intended mode again. Readiness reports the effective `code_placement`
or null without a coded tier.

Changing modes in an existing external prefix is refused. Do not
shuffle files by hand. To change policy, make and verify a portable
backup, restore into a fresh local store, then use a fresh coded tier
and your chosen mode. Restore removes the external placement and
does not change the logical history or packing. Keep the old copy
until you have checked the new one.

The live `{"op":"code_placement"}` request and offline
`status --code-layout --tier-code DIR` report:

* `store_id`, `head`, `external_through`, `external_ranges`,
  `external_bytes` (range bytes, once), `enabled` (coded attachment),
  `mode` and `durable` (a mapped prefix is installed).
* `marker_bytes` (108 for `cycle`/`balanced`, 172 for `online`/`window`
  once installed), `odd_ranges`
  (original lengths needing padding), and `bucket_bytes` (eight
  cumulative sums of one piece per range).
* Only `online` and `window` add `mask_bytes`: sixteen such sums.
  Bit g of the mask selects the low slot bit in group g. Here
  `bucket_bytes[i] = mask_bytes[i] + mask_bytes[i+8]`; this folded
  view alone cannot predict the fourth group's assignments.
* `slot_bytes` (assigned encoded bytes by slot), `peak_link_bytes`
  (largest directed slot-to-slot flow when replacing a group with a
  second withheld). Missing files do not reduce assigned bytes.

The marker and load fields are zero when `durable` is false, **not**
evidence that a digest placement is empty. Use `tier_code` for
per-process transfer and read work. These fields do not measure
allocated blocks, physical link independence or actual bandwidth.
See [eight-row placement](architecture.md#d032--balance-coded-repair-links-before-publication)
and [sixteen-pattern placement](architecture.md#d033--replan-only-the-sealed-backlog).

## Inspect a schedule

`{"op":"code_window"}` and `Client::code_window()` return a single
sample of `store_id`, `head`, `external_through`, `external_ranges`,
`mode`, `limit` (1 online, 9 window, otherwise 0) and counters since
this bind. Only completed online/window transfers count.

* `decisions` counts installed ranges. `visible_ranges` sums all
  horizons including the selected range. `max_visible`, `last_visible`
  and `max_backlog` distinguish the bounded horizon from the actual
  sealed queue at preparation. `last_mask` is null until a decision.
* `preview_ranges` and `preview_bytes` charge newly inspected later
  objects at full encoded length, not projected device bytes. Cached
  length hints are lost on restart. A single decision can preview eight
  more ranges. No body is cached for a future decision.
* `edits` counts improving moves or swaps **in the proposed schedule**,
  even when rejected in favour of the immediate rule. `planning_us`
  and `max_planning_us` include preview work outside the writer.

On a persistent connection send `{"op":"code_replay","after":0,"ranges":32}`
or call `Client::code_replay(0, 32)`. Start at zero to capture or reset a
mapped prefix; continue with exactly `next` on **that connection** until
null. A new connection must start over. Each call processes 1–256
records, or fewer at the end. No snapshot or writer is pinned between
pages. Concurrent external growth is **not** part of the captured target.

`external_through` and `external_ranges` identify that target. `after`,
`through`, `ranges` and `record_bytes` describe the page. `checked_ranges`
is cumulative, `pending_ranges` the unconfirmed suffix (at most eight).
The last page must confirm everything, charging `lookahead_ranges` and
`lookahead_bytes` if a recorded decision needed later lengths beyond
the target. This checks catalog assignments, **not shard contents**.
Keep running full audits, verifying backups and scrubbing physical pieces.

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

## Automatic scrubbing

After verifying a portable backup and confirming all mounts, enable
background repair **explicitly**. The default is off. The interval
is 1–60,000 ms **between** turns, not a sweep deadline.

```text
qoredb serve ROOT --socket PATH --tier-code DIR --code-scrub-ms 1000
qoredb serve ROOT --socket PATH --tier-code DIR --tier-paused --code-scrub-ms 100
```

The Rust equivalent is `Server::with_code_scrub(interval_ms)` on
a server bound with a coded tier. `--tier-paused` stops new placement
and proof creation, **not this repair**. The service can create or
replace assigned files. It never deletes an unrelated file or changes
the placement policy. With all eight slots present, it repeatedly
checks every piece at a fixed external prefix, then takes a fresh
prefix. Empty prefixes wait for placement. Malformed files or
unavailable required donors can stop the service. If a boundary
object prevents opening, use offline recovery.

### Batching and parallel work

With `--code-scrub-ms` set, `--code-scrub-batch` selects 1–256
physical units per turn and `--code-scrub-lanes` selects 1–8 workers,
never more than the batch. Both default to one. A unit is one ordinary
coded range or one complete extent. The Rust API is
`Server::with_code_scrub_parallel(interval_ms, batch, lanes)`. These
settings are per bind, independent of layout and placement. Readiness
reports both `code_scrub_batch` and `code_scrub_lanes` when either
exceeds one.

```text
qoredb serve ROOT --socket PATH --tier-code DIR --code-scrub-ms 25 --code-scrub-batch 4 --code-scrub-lanes 2
```

A turn also stops at the fixed sweep cut or before the next maximum
unit could exceed 256 logical ranges or a 32 MiB encoded-source budget.
Buffers, decoding and repair copies need additional memory. Large turns
can increase foreground contention, the wait for other maintenance
and shutdown time. A completed turn advances in order; an interrupted
one can leave durable repairs without advancing reported coverage.

`{"op":"code_workers"}` or `Client::code_workers()` reports the store
and head, `transfers`, `max_transfer_ranges` and `max_transfer_bytes`
(physical publications, original ranges and encoded bytes). The
scrub fields are `scrub_batch`, `scrub_lanes`, `turns`, `units`,
`max_batch_units`, `max_live_lanes`, `max_batch_bytes`, `scrub_us`
and `max_scrub_us`. They reset on bind and are zero when disabled.
`max_live_lanes` counts workers dispatched, not proven device
parallelism. Use `scrub_us` for elapsed work across parallel units,
not the sum of per-unit times. See [bench-extent](extent-benchmark.md).

### One group offline

1. Stop serving before changing the binding. Leave **both** directories
   of the offline group absent, not symlinks or empty mount points.
   Confirm the other six directories, including any provisioned
   replacements. At least two intact assigned pieces must survive
   for each range. Do not use a partial pair or two missing groups
   with automatic scrubbing.
2. Start with `--tier-paused --code-scrub-ms N`. The service checks
   and heals the three available groups and parks in `waiting`.
   `passes` and `verified_ranges` are still **zero**. The foreground
   can continue using the six bound slots. Keep protecting hot writes
   and the catalog independently.
3. Confirm the missing group's storage is safe to read and write.
   Restore just its two real directories at their original names.
   This is the only supported live change to slot directories. Send
   `{"op":"code_scrub_return","group":1}` for missing group 1, or
   call `Client::code_scrub_return(1)`. No path is accepted. `true`
   means admitted. A different group, early request, absent directories
   or repeated admission is refused. Do not replace active mounts.
4. Check `{"op":"code_scrub"}` or `Client::code_scrub()` until
   `phase` is `complete` and coverage matches the target. A clean
   returning piece needs a companion; damaged or missing pieces can
   require additional reads and repair. The original foreground
   binding **still excludes that group**. Stop and rebind normally
   to use it, resume placement or start repeating sweeps.

No verification credit survives a restart. A new scrub rechecks
every assigned piece in its scope, including previously repaired
pieces. An interrupted write can leave a named stage; only fresh
verification against an authenticated reconstruction can reuse it.
Do not combine partial counters across runs into a complete pass.

### Reading the report

`store_id`, `head`, `external_through`, `external_ranges` and
`external_bytes` describe current coverage. `interval_ms` is null
when `disabled`. `phase` otherwise reads `idle`, `scanning`, `waiting`,
`returning` or `complete`. `held_group` stays set through completion.
`target_through` and `target_ranges` identify the sweep. `through`
and `ranges` describe its current phase and restart from zero for
the returning group. Only `passes`, `verified_through` and
`verified_ranges` report fully completed sweeps.

`work` and `return_work` separately accumulate `scanned_ranges`,
`shard_bytes` (one rounded half per range), `record_bytes` (locators
including any frame proofs), `route_bytes` (marker visits), `pair_checks`,
`pair_rejections`, `work_us`, `max_work_us` and the eight `members`
rows described below. With grouping, `checked`, `missing` and `damaged`
count logical pieces; `created` and `repaired` count physical files.
`written_bytes` includes intact neighbours only when the worker
rewrites them. `readback_bytes` includes the entire replacement.
The counters cover successful steps since bind, not
unreported work on an aborted step. These are physical checks at
different instants, not a guarantee against later damage or a
substitute for a logical audit. See [the accounting comparison](scrub-benchmark.md).

## Copy-on-write repair

On a grouped tier, `--reflink-repair` asks the local filesystem to
clone a damaged file into private staging so the worker need only
write the rejected pieces. Use **one** of the following, after
verifying a portable backup and checking the slot mounts:

```text
qoredb serve ROOT --socket PATH --tier-code DIR --code-scrub-ms 25 --reflink-repair
qoredb repair-code ROOT --tier-code DIR --ranges 256 --reflink-repair
```

**XFS:** the [tested XFS volume](verification.md#copy-on-write-extent-repair--2026-12-16)
supported reflinks and retained eleven of twelve data blocks in the
width-32 repair. Check the actual filesystem serving **each slot**,
not just the catalog volume or filesystem name. To confirm sharing,
run the [block-map probe](extent-benchmark.md#check-the-actual-file-mappings)
on disposable generated data on that volume. Readiness reports
the selected policy, not a successful clone.

Stop serving before using `repair-code`; follow the paging rules
below. The Rust equivalents are `Store::with_reflink_repair()` before
binding with scrubbing, and `Store::repair_code_reflink()` with the
same arguments as `Store::repair_code()`. The service requires a
selected or inherited grouped width and explicit `--code-scrub-ms`.
Offline repair requires a committed grouped layout and refuses
`--source-dir`. No format, placement or default changes. Omitting
the flag on the next invocation restores whole-file writes.

* **Eligible:** correct length, every piece checked, at least one bad
  and at least one intact. The worker regenerates the full expected
  contents, writes whole rejected pieces to a private clone and
  verifies **all** the staged bytes before atomic replacement.
* **Whole-file writes:** missing, wrong length, all pieces damaged,
  or a partially sampled helper during handback. An unsupported
  clone operation also selects a full write. Other errors, including
  space exhaustion, stop repair. Keep room for a complete replacement.
* **Evidence:** readiness adds `reflink_repair:true`. The offline
  report and each of `code_scrub.work` and `code_scrub.return_work`
  add `reflink`. `cloned_files` and `cloned_bytes` count successful
  clones and their full lengths; `patched_pieces` and `patched_bytes`
  count newly written pieces in those files. `fallback_files` and
  `fallback_bytes` count **only** eligible files rewritten because
  cloning was unsupported. These counters do not include a previously
  staged file that passed fresh read-back. Per-member `written_bytes`
  includes both patches and full writes. Do not add the two reports.

These are application bytes, not device traffic or space guaranteed
free. A patch can cross blocks. Old descriptors, backups and filesystem
snapshots may retain data after replacement. Apply retention and
erasure controls to all copies. A clone shares storage within one
slot and is **not** additional protection. Nothing here reduces the
donor traffic for a lost group.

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
For grouped storage start on an extent boundary and set `--ranges`
at least as large as the configured width to ensure progress. A page
can stop short rather than split the next extent. If no whole extent
fits, the call is refused. Grouped files do not support seeding
from individual files with `--source-dir`.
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
