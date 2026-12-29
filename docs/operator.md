# QoreDB operator CLI

`qoredb` is the operator interface for a single durable store. It creates and
opens stores, streams NDJSON commits, serves pinned point/history/feed/range
reads on main and named branches, manages named copy-on-write branches, serves
durable subscriptions, builds and searches the transactional text
index, performs offline backup/verify/restore, and runs one deliberately
reduced synthetic workload screen.

All operational command output on **stdout is JSON** (`help` and `version`
print text); progress and diagnostics go to **stderr**. Exit status is `0` on
success, `2` for usage errors, and `1` for a runtime failure (including a command
that completed with reported record failures or failed screen checks). A
`transact` submission whose recorded outcome is a conflict writes its JSON and
then exits `3`; lookup with `outcome` still exits `0`.

```text
usage: qoredb COMMAND [ARGS]

  init      Create a store
  serve     Serve a store on a private Unix socket
  request   Run one operation through the service
  stop      Request graceful service shutdown
  status    Show store information
  recover   Explicitly allow full repair
  repair-tier  Verify and repair a primary and mirror
  repair-pool  Verify and repair rotated triples
  repair-code  Verify and repair four-group coded ranges
  pin       Record and print a pinned cut
  point     Read one entity version
  history   Page entity history
  feed      Page committed transactions
  range     Page versions in key order
  audit     Page transaction audit metadata
  fork      Create a named branch
  branches  Page named branches
  subscribe     Create a durable subscription
  subscription  Show subscription status
  poll          Poll one delivery page
  ack           Acknowledge a delivery token
  index     Build the text index or verify event-time coverage
  search    Full-text search at a pinned cut
  source-check  Check a normalized input file without opening a store
  ingest    Stream NDJSON commit requests
  transact  Submit one guarded transaction at an explicit cut
  outcome   Look up a retained transaction outcome
  import    Resume a verified ordered chunk import
  backup    Create an offline backup package
  verify    Verify an offline backup package
  restore   Restore an offline backup package
  screen    Run the reduced synthetic workload screen
  help      Show help (qoredb help COMMAND)
  version   Print the CLI version
```

Build the CLI with `cargo build -p qoredb-cli`. Learned storage policy support
is optional and compiles only with `--features learned-storage`:

```sh
cargo build -p qoredb-cli --features learned-storage
```

For development only, [`qoredb-audit-study`](audit-study.md) uses disposable
stores to compare inline and [separate audit work](audit-lane.md).
It does not enable a background audit in the ordinary operator CLI.

## Store creation and status

```sh
qoredb init ROOT [--cache-bytes N] [--recovery-mode scan|allocator-snapshot] [--pretty]
qoredb status ROOT [--tier | --partitions | --frame-index | --code-layout | --extent-layout] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR] [--cache-bytes N] [--pretty]
qoredb pin ROOT [--branch NAME] [--at SEQUENCE] [--cache-bytes N]
```

`init` creates a **new** store. `ROOT` must not already exist. The engine
creates the directory, so a pre-existing directory (even an empty one) is
rejected. `--cache-bytes` is the engine page cache and must be in
`1 MiB..=1 GiB`; the default is 64 MiB.

`--recovery-mode` selects the persisted recovery policy at creation:
`scan` (default) or `allocator-snapshot`. The choice is stored in
`StoreInfo.recovery_mode` and is visible in `init`/`status` output. It has no
effect when reopening an existing store.

`status` prints the serialized `StoreInfo`:

```json
{"store_id":[33,12, ...],"head":2,"events":3,
 "logical_payload_bytes":8,"stored_frame_bytes":123,"recovery_mode":"scan"}
```

`status --partitions` instead reports the durable [main frame layout](#online-range-partitioning).
`status --tier` reports the [external prefix](#external-history-tier).
`status --frame-index` reports [verified frame coverage](#verified-frame-reads).
`status --code-layout --tier-code DIR` reports [coded slot placement](coded-tier.md#choosing-a-placement).
`status --extent-layout --tier-code DIR` reports [physical grouping](coded-tier.md#grouped-extents).
Once ranges have moved externally, supply `--tier-dir DIR`,
the [pool binding](pool.md) or the [coded binding](coded-tier.md) on **every**
command opening the live store, including reads, import and recovery.
This applies even when the requested cut is recent. Commands talking
to an already open server need only its socket.

`store_id` is a 16-byte array in `StoreInfo`. `pin` prints the same identity as
lowercase hex, so it is directly usable as an audit label:

```json
{"store_id":"210c...d3","sequence":2}
```

Without `--at`, `pin` pins the current head. `--at SEQ` must not exceed the
current head. With `--branch NAME`, `pin` prints that branch's `BranchCut`
instead; see [named branches](#named-branches).

## Concurrent local service

```sh
qoredb serve ROOT --socket PATH [--max-clients N] [--idle-ms N] [--cache-bytes N] [--serial] [--group-size N] [--maintenance off|auto|eager] [--maintenance-rows N] [--maintenance-ms N] [--partition-rows N [--hot-rows N] [--partition-ms N] [--compact-frames [--frame-packing independent|temporal|planned|adaptive]]] [--no-trim] [--tier-dir DIR | --tier-pool DIR | --tier-code DIR [--code-placement digest|cycle|balanced|online|window] [--code-extent-ranges N] [--code-scrub-ms N [--code-scrub-batch N] [--code-scrub-lanes N] [--reflink-repair]]] [--tier-ms N | --tier-paused] [--tier-read whole|frame|auto [--tier-cache-bytes N] [--share-proofs]] [--mirror-dir SECOND [--mirror-ms N] [--mirror-max-bytes N]]
qoredb request [FILE|-] --socket PATH [--pretty]
qoredb session [FILE|-] --socket PATH [--store-id HEX]
qoredb stop --socket PATH
```

`serve` owns an existing ordinary store until exit. Use a private socket
directory (mode 0700). `request` reads one JSON operation from the file
or stdin. For interactive transactions use the persistent Rust client or
[`session`](session.md). The latter keeps one connection, accepts one
LF-terminated operation per line, and flushes a v1 reply per operation.
It stops on the first error or submitted conflict; it never retries.
`--group-size` is 1..=8 (default 1). A larger value allows waiting
main commits to [share durable publication](server.md#sharing-a-durable-commit).
Use direct commands again only after the server has exited. For limits,
examples and crash recovery see [the service guide](server.md).

The readiness line repeats the effective settings, including
`"maintenance":{"mode":"off","rows":8,"interval_ms":25}` and
`"partition":null,"compact_frames":false,"frame_packing":"off","trim_on_close":true,"tier":null,"tier_pool":false,"tier_code":false,"code_placement":null,"tier_read":null,"tier_cache_bytes":null,"share_proofs":false,"mirror":null`
by default. `--serial` and
`--group-size` are independent of maintenance.

### Reclaim catalog space on close

`stop` requests shutdown. **Wait for the server process to exit.**
After draining accepted work, the server can repack a small catalog
before releasing the store. This reclaims free pages, not versions or
external files. It adds reads, writes and syncs to close, not to the
commit decision. Use `serve --no-trim` to keep the slack for reuse or
avoid the extra inspection and close time.

The check is limited to healthy, exclusively held, scan-recovery
catalogs of 256 KiB through 8 MiB with an unchanged regular file
identity. Repacking requires estimated free space of at least 128 KiB
**and** one eighth of the file. It does not change frame encoding,
indexes, logical counters or recovery mode. `trim_on_close` signals
permission, not that a particular file will shrink. A close error is
an unsuccessful service exit; use the normal recovery procedure.

### External history tier

**Both locations become authoritative.** This moves complete sealed
main ranges, not indexes, branch-local frames or the active tail.
The catalog keeps their routes, not a fallback copy. Do not use a
temporary directory, volatile storage or an unprotected volume for
valuable history. Losing a referenced object loses access to that
history. Older operators refuse the external layout.

1. Stop the service, wait for exit, then make and verify a
   [portable backup](backup.md#stores-with-external-ranges).
2. Provision a dedicated, private directory `DIR` outside `ROOT` on
   trusted durable Linux storage. Neither directory may contain the
   other. Use a real directory, not a symlink. The target must support
   unnamed temporary files, hard-link publication and reliable file and
   directory sync. Keep `/proc/self/fd` available. The database does
   not provision a mount or check its power-loss guarantees.
3. Start with `--tier-dir DIR`. To also seal the growing tail:

```text
qoredb serve ROOT --socket PATH --partition-rows 64 --hot-rows 128 --tier-dir DIR --tier-ms 25
```

The worker moves one local range at a time, oldest first. Without
partition flags it drains only existing sealed ranges. The first move
is eligible immediately; `--tier-ms` sets the pause between moves
(1–60,000 ms, default 25). `--tier-paused` instead opens the binding
without initiating moves. Both require `--tier-dir`, `--tier-pool` or `--tier-code` and cannot be used
together. Pausing stops durable tier proof builds too, but not local sealing,
text indexing or event-time verification.

Send `{"op":"tier"}` over the service, or after exit run
`qoredb status ROOT --tier --tier-dir DIR`. Both report:

* `store_id`, `head`, `sealed_through` and `sealed_partitions` for the
  whole store and its total sealed prefix;
* `through` and `partitions` for the externally routed subset;
* `frame_bytes` and `directory_bytes` for the external frame bodies and
  range directories. Their sum, `file_bytes`, excludes filesystem slack
  and any unreferenced objects. `locator_bytes` counts references in
  the catalog. Do not count those bytes twice when measuring file length.

The service also reports `options`, `pending`, `moves`, `moved_transactions`,
`written_bytes`, `reused_bytes`, `prepare_us`, `writer_us`, `max_writer_us`,
`object_reads` and `object_read_bytes`. Movement counters cover installed
work since startup. `pending` means the enabled worker has local sealed
ranges left. Object reads count successful whole and individual-frame
fetches after bind, not staging verification or device I/O. Even a one-key lookup can read
a whole range. Compare [both policies](partition-benchmark.md#external-placement)
before enabling movement.

After an interruption, keep the directory intact. Use `qoredb recover
ROOT --tier-dir DIR` if repair is required. Audit every page with the
binding before trusting the data. Open checks endpoints, **not** every
object. Resume with the same flags; a previously synced object can be
verified and reused. Do not edit or delete `.qpk` files. A different
directory works only if it has the required verified contents. To
return to a single file, back up with the binding, verify and restore
to a fresh root. Never run the two copies as independent writers.

### Rotated tier pools

`--tier-pool DIR` replaces `--tier-dir` on ordinary commands.
`serve` can place each new range across three of eight locations.
`status --tier` then reports the pool rather than the single tier.
Use `repair-pool` for seeding from an existing tier, verifying all
copies or rebuilding a single member. See [provisioning, degraded
reads, repair and safety](pool.md). A pool cannot use `--mirror-dir`.

`--tier-code DIR` is an alternative across the same four groups.
It uses four half-length pieces per range. A verified read needs two
intact assigned pieces. Use `{"op":"tier_code"}` for physical counters,
`repair-code` for offline recovery. See [coded setup, degraded service
and migration](coded-tier.md) before use.
`--code-placement cycle|balanced|online|window` is opt-in **before** the first
transfer. All four change the on-disk format. The live
`{"op":"code_placement"}` report separates committed assignments from
physical reads or writes. The default `digest` needs no new marker.
Use [`code_window` and `code_replay`](coded-tier.md#inspect-a-schedule)
to measure actual visibility and check an installed schedule in bounded
pages. Do not pause transfer to fill a window: backlog is local exposure.
`--code-extent-ranges` groups existing sealed ranges at first transfer.
It is **not** a live migration. It changes the format even with digest
placement. Verify a portable backup before enabling it.

`--code-scrub-ms N` opts into [automatic physical verification and
repair](coded-tier.md#automatic-scrubbing), even with `--tier-paused`.
It needs all slots or exactly one missing pair and a paused tier.
Readiness adds `code_scrub_ms` only when enabled. `code_scrub` reports
completed coverage, unpaid work and per-member charges. A successful
`code_scrub_return` starts verification, **not** foreground reattachment.
The [bounded worker settings](coded-tier.md#batching-and-parallel-work)
control how much verification can run between maintenance turns.
For grouped files, [`--reflink-repair`](coded-tier.md#copy-on-write-repair)
opts into private copy-on-write repair on this bind. It also works
with offline `repair-code`. Neither command patches a live file.

### Protect and repair external ranges

**This is asynchronous protection of external objects, not replicated
commit.** The catalog, unsealed tail, branch-local writes, indexes and
subscriber checkpoints still need independent protection. There is no
change to ACKs. A loss before the second copy exists can still be
permanent. Two paths do not prove independent failure domains. Use a
separate private location per store; both must satisfy your access,
retention and erasure requirements.

After making a verified backup, provision an empty durable `SECOND`
with the same requirements as `DIR`. The three real directories
`ROOT`, `DIR`, `SECOND` must exist and be disjoint; none may contain
another. Do not share them between writers, mount aliases of the same
files, or modify the files while serving. Enable protection explicitly
on each start:

```text
qoredb serve ROOT --socket PATH --tier-dir DIR --mirror-dir SECOND --mirror-ms 250
```

* The first range is eligible immediately. `--mirror-ms` sets spacing
  per range (1–60,000 ms, default 1,000). New protection and repeated
  sweeps share the maintenance worker with movement and indexing.
  Neither `--tier-paused` nor `--maintenance off` disables explicit
  protection.
* `--mirror-max-bytes` is a **prefix limit**, not a rate. Default:
  unlimited. Only positive values are accepted. A whole object must
  fit, including its directory. At the cap the worker keeps checking
  the already covered prefix. A smaller limit never deletes files.
  Budget separately for filesystem allocation, interrupted work and
  staging a replacement.
* The worker verifies both copies against the immutable locator. With
  one valid copy it creates the missing file or replaces the damaged
  regular file on either side. It refuses symlinks, hard links, changed
  bindings and pairs without a valid donor. A failed job stops the
  service. Ordinary reads still use the primary and fail closed. A
  foreground read that discovers damage first can fence the server.
* Restart verifies from the start, reusing valid files without
  rewriting them. Omitting the mirror flags disables the work but
  does not remove files. Monitor the age of sweeps as well as coverage.
  The interval sets no repair deadline.

Use `{"op":"tier_mirror"}` on a separate connection. `store_id`,
`head`, `external_through`, `external_ranges` and `external_bytes`
identify the current source. `options` matches the readiness `mirror`
object (`interval_ms`, `max_bytes`), or is null when off.
`through`, `ranges` and `bytes` give the highest contiguous prefix
checked on this bind, **not** a guarantee the files are still intact.
`passes` counts completed sweeps of their starting prefix. `pending`
means coverage is behind; it stays true with `limited` until the
budget is increased on a new bind. `work_us` and `max_work_us` cover
completed jobs including verification and publication. Statistics
reset on bind. If disabled, coverage and work are zero.

#### Offline recovery

Stop the service and preserve damaged files for investigation first.
If a directory is lost, provision a fresh real directory for that side.
Keep the original `store.qdb` and the surviving files. This operation
**writes either side**, can perform backend recovery and does not
require a successful normal open:

```text
qoredb repair-tier ROOT --tier-dir DIR --mirror-dir SECOND --ranges 32
qoredb repair-tier ROOT --tier-dir DIR --mirror-dir SECOND --after N --ranges 32
```

The default `--after` is zero. Use the returned `next` endpoint as
`N` until `next` is null. Check store ID, head and external coverage
across pages; use only positions from this store. The limit is 1–256
ranges per call, default 32. `--cache-bytes` and `--pretty` are
supported. A page covers `(after, through]`, **not** earlier positions.
Offline repair can cover the entire external prefix independent of any
live cap. Individual replacements are durable, not a page-wide
transaction: after interruption retry the last page. Do not remove
`.qoredb-repair-*.qpk` staging files to force progress. If neither
side matches, stop and recover from a verified backup. Finally audit
every page with `--tier-dir` before resuming service. This command
does not replace audit.

Both reports include `checked_ranges`, `created` (missing mirror),
`repaired_mirror` (damaged mirror) and `repaired_primary` (missing or
damaged primary). `primary_read_bytes` and `mirror_read_bytes` include
same-length bad digests and destination read-back; a missing or
wrong-length file contributes no body read. `written_bytes` counts
new staging writes, not adoption of a verified interrupted stage.
These are logical file bytes for completed work, separate from
`tier_reads` and `tier`. They exclude failed attempts, catalog I/O,
sync overhead and filesystem allocation. See [the comparison](repair-benchmark.md).

### Verified frame reads

The default `whole` path fetches and hashes the external object, then
decodes the selected transaction. On an already backed-up store with
many individual lookups, enable `frame`:

```text
qoredb serve ROOT --socket PATH --tier-dir DIR --tier-read frame
```

**The first proof changes the catalog.** Older operators refuse the new
layout. Existing `.qpk` objects are not rewritten. Restarting with
`--tier-read whole` stops building proofs but preserves them; it does
not downgrade the format. A [portable backup](backup.md#stores-with-external-ranges)
restores to local sealed ranges without the external proofs.

* All three modes require `--tier-dir`, `--tier-pool` or `--tier-code` when explicitly selected. Without an
  attachment, readiness reports `tier_read: null` and the effective
  mode in `tier_reads` is `whole` with zero external reads.
* In `frame` mode the worker first reads and verifies each previously
  external range without a proof, oldest first. It installs one checked
  directory per durable commit, using the tier interval. New transfers
  then include proofs in the route switch. `--tier-paused` serves
  existing proofs without extending them or moving data.
* A covered point reads one complete stored transaction, including
  co-written mutations. A [temporal reference](#version-packing)
  additionally reads and verifies one anchor. Inherited main points, exact retries, outcome
  lookups and indexed text candidates use this path too. In `frame`
  mode uncovered external positions use `whole`. Invalid covered proofs or changed
  selected frames fail; they are not retried as ordinary reads.
* A successful frame lookup **does not verify unrelated frames**.
  Feeds, forced scans, audits, backup and open-time endpoint checks
  still verify full objects. Audit the entire history to check every
  object. Offline CLI reads use the whole-object path.

`qoredb status ROOT --frame-index --tier-dir DIR` prints `store_id`,
`head`, `external_through`, `external_ranges`, `through`, `ranges`
and `proof_bytes`. The last three describe the proof-covered prefix.
`proof_bytes` excludes the extra 76-byte marker and tree overhead.
It is additional to `status --tier`'s locator bytes.

Send `{"op":"tier_reads"}` on a separate connection for those fields
plus `mode`, `pending` (eligible older ranges still needing proofs),
`built_ranges`, `built_transactions`, `backfill_bytes`, `prepare_us`,
`writer_us`, `max_writer_us`, `frame_reads`, `frame_bytes`, `whole_reads`
and `whole_bytes`. Counters reset on bind. Build counts include new
transfers; backfill bytes and timings describe separate proof jobs only.
Backfill reads are **already included** in `whole_bytes`. The read
counters are application bytes, not physical device traffic. Use
[bench-frames](frame-benchmark.md) to compare the two modes.

### Share a proof within a lookup

To serve an existing coded prefix with durable proofs, without moving
more data or changing the catalog:

```text
qoredb serve ROOT --socket PATH --tier-code DIR --tier-paused --tier-read frame --share-proofs
```

`--share-proofs` requires an attached directory, pool or coded tier
and an explicit `--tier-read frame` or `--tier-read auto`. It defaults
to false. Omit it on restart to restore separate lookups. It does not
change the storage format, proof coverage or sealing policy.

For a [one-hop reference](#version-packing), retain the checked
directory just long enough to authenticate the second span. The
anchor and child must still match their own digests, the reference
and the snapshot. A new point pays for a new lookup even when it
asks for the same version. A cache miss, an uncovered range, a local
frame or a whole-object replay does not use this shortcut.

Send `{"op":"tier_proofs"}` outside an interactive transaction. It
reports `store_id`, `head`, the durable indexed `through`, `mode`,
`shared` and counters since bind for **successful sparse spans**:

* `catalog_lookups` and `catalog_bytes` count verified durable proof
  records, `cache_lookups` and `cache_bytes` transient proof hits.
  Each costs `116 + 36 × actual range width` bytes including the locator.
* `frame_reads` and `frame_bytes` match `tier_reads`. `anchor_reads`
  and `anchor_bytes` are the subset fetched as verified predecessors.
* `reuses` counts the second spans served under the first proof.
  `reused_bytes` counts the avoided record visits, not stored anchor
  bytes. `frame_reads = catalog_lookups + cache_lookups + reuses`.

For a three-row range, one dependent point costs two frames and
448 record bytes with separate lookups, or the **same two frames**
and 224 record bytes with sharing. No frame bytes are cached by this
option. A record visit is not necessarily a disk read. See the
[paired benchmark](proof-benchmark.md).

### Automatic tier reads

Choose `auto` when lookups keep returning to a few ranges but indexing
all older history would be too expensive. For a store already using
the [external tier](#external-history-tier), try it without moving any
more data:

```text
qoredb serve ROOT --socket PATH --tier-dir DIR --tier-paused --tier-read auto --tier-cache-bytes 1048576
```

Existing durable proofs take priority. Otherwise, the first sparse read
of a range pays for a verified whole-object fetch. The server derives
the frame offsets and digests in memory. A hit still opens the file and
verifies the selected transaction and any anchor. A missing file, damaged proof or
changed selected frame is an error, **not** a miss. Feeds, forced scans,
audits and backups retain whole-object verification. No payload is
retained in this cache.

`--tier-cache-bytes` is legal only with explicit `--tier-read auto`.
It accepts 1–16,777,216 bytes and defaults to 1,048,576. Readiness
echoes the effective budget, or `null` outside `auto`. This is separate
from `--cache-bytes`. A range of `n` transactions consumes `116 + 36 × n`
encoded bytes; 1,384 bytes holds two 16-position records. Singletons and
records that cannot fit are skipped. At most 8,192 records are resident.
The budget excludes map and recency metadata, in-flight verifications,
temporary buffers and the ordinary snapshot's last whole object. It is
not an RSS limit.

The cache is shared across connections to this store. Rebinding,
reopening or eviction means paying for a fresh whole read on the next
uncovered lookup. `auto` neither builds nor removes durable proofs, even
on new transfers. It does not itself change the store format.
`--tier-paused` still allows transient learning. Restart with `whole`
to stop using the cache. If most ranges are touched only once, `auto`
can add hashing work without saving bytes. Compare [the three modes](frame-benchmark.md#automatic-cache-comparison)
before choosing.

Send `{"op":"tier_cache"}` outside an active transaction. The flat
reply reports `store_id`, `mode` and these fields, zero outside `auto`:

* `budget_bytes`, `protected_limit` (three quarters rounded down),
  `entry_limit`, `resident_ranges`, `resident_bytes`, `protected_ranges`
  and `protected_bytes`. Protected records are part of the resident total.
* `hits`, `misses`, `admissions`, `evictions`, `promotions` and `demotions`.
  A record that loses protection to make room counts as demoted even
  when immediately evicted. Misses count admissions, bypasses
  (`oversized`, `singletons`) and duplicate completed fills (`races`).
* `saved_bytes` sums object length minus verified frame lengths on
  successful cache hits. A shared dependent lookup counts **one** hit
  and subtracts both spans. `build_us` sums transient record construction
  time, including duplicate builds. Neither is a device measurement.

These counters reset on bind. `tier_reads` still records actual whole
and frame reads, including transient hits, but its coverage and build
fields describe **only durable** proofs. Separate status calls are not
an atomic observation of concurrent work.

### Online range partitioning

**Make and verify an offline backup before first use.** The first
successful move changes the store layout. Older operators cannot open
it, including a copy restored from a post-move backup. A pre-move
backup does not include later writes. There is no in-place downgrade.

```text
qoredb serve ROOT --socket PATH --partition-rows 64 --hot-rows 128 --partition-ms 25
```

This policy moves older **main transaction frames**, not branch-local
frames, across two trees in `store.qdb`. It is not a disk or host
selector. No transaction is split or renumbered. The server checks
the backlog at startup and as main writes arrive. It starts a range
when `head - through >= hot_rows + rows`, where `through` is the
last sealed position, initially zero.

* `--partition-rows` (1–256) enables movement and sets the trigger
  and maximum width. Without this flag the server reads supported layouts
  but never moves a frame. Neither `auto` nor `eager` enables movement.
* `--hot-rows` (0–1,000,000; default 128) protects the newest main
  positions from **new** moves. Increasing it never unpacks old ranges.
  When caught up, fewer than `hot_rows + rows` individual frame rows
  remain. A range may stop early at 64 KiB of stored frames or 8 MiB
  decoded. A single larger stored frame moves alone.
* `--partition-ms` (1–60,000; default 25) is the minimum pause between
  completed movement and starting another move. It does not delay the
  first one. Both tuning flags require `--partition-rows`.

Send `{"op":"partitions"}` on a separate connection. Its flat result
includes the same fields as offline `status --partitions`: `store_id`,
`head`, `through`, `partitions`, `hot_rows` (actual, not configured),
`stored_frame_bytes` (all main frames), `packed_frame_bytes` (the sealed
subset) and `directory_bytes` (range directories only). These exclude
the layout marker, tree overhead and free space. Do not add the subset
to the total.

`options` repeats the readiness `partition` value. `pending` means the
current policy has at least one eligible batch. `batches`,
`moved_transactions`, `moved_bytes` (stored), `decoded_bytes`,
`max_batch_transactions`, `max_batch_bytes` (decoded), `prepare_us`,
`writer_us` and `max_writer_us` count installed work since startup.
Writer time includes durable installation, not waiting for the writer.
Growing backlog is possible. The [benchmark](partition-benchmark.md)
measures foreground interference, drain and post-reopen lookups.

After process loss, [recover](#explicit-recovery) if required and
check `status --partitions`. Restart with the flags to resume from
the durable boundary. Omitting the flags pauses movement. It does
not invalidate old cuts, disable indexing or block new writes.

### Compact transaction frames

**Verify a backup first, even for a store already using partitions.**
The first converted frame introduces a new layout. An older operator
will refuse the store and any backup retaining the new layout. Turning
off the policy does not undo a conversion.

```text
qoredb serve ROOT --socket PATH --partition-rows 64 --hot-rows 128 --compact-frames
```

This option needs explicit partition rows. It applies only to **newly
sealed main transactions**. It works locally, before a tier transfer,
and with mirrors or a pool. It never rewrites old sealed objects, the
active tail or branch-local frames. The worker uses the original stored
and decoded byte limits to choose the same range boundaries. It keeps
the original bytes on a tie or when compression already wins. It
verifies each replacement before installing the batch. Per-transaction
positions, logical byte budgets and snapshot answers are unchanged.

`{"op":"compaction"}` returns `store_id`, `head`, sealed `through`,
`enabled` for this process and durable `compact_layout`. Its work
counters start at zero on each bind and stay zero with the policy off.
`transactions = compacted + preserved` counts the frames in successfully
installed `batches`. `saved_bytes = input_bytes - output_bytes` counts
the stored envelopes, not directories, indexes, replicas or file slack.
`partitions.moved_bytes` counts output; `stored_frame_bytes` can fall
without a change in head. The first conversion can change a range's
digest and thus its eventual pool slots. Compare
[space, placement and recovery](layout-benchmark.md) before adoption.

### Version packing

**Verify a backup before enabling any packing mode**, including on
an already compact store. The first winning packed frame installs a
new marker. Operators predating version packing refuse it, even for backup. The format
survives restart, further seals, proof builds and portable restore.

```text
qoredb serve ROOT --socket PATH --partition-rows 16 --hot-rows 128 --compact-frames --frame-packing temporal
```

* Omit `--frame-packing` to keep the previous behavior. `off` is a
  readiness value, **not** a flag value. All modes require explicit
  `--partition-rows` and `--compact-frames`. They affect newly sealed
  main frames only, not the hot writer, old ranges or branch-local data.
* `independent` also tries Zstandard on each compact binary body. It
  replaces the compact or original frame only if strictly shorter.
* `temporal` tries the independent alternatives first. For a single
  put whose previous version is an independent single put of the same
  key in the same range, it can use the predecessor as a dictionary.
  Both canonical lengths must be at most 32 KiB and the predecessor
  no more than twice the current length. Including the reference, this
   must save another 64 bytes **and** at least one eighth of the best
   independent frame, rounded up. No chains, deletes or restores.
* `planned` and `adaptive` consider the same legal references but
  choose them across the entire range rather than first come, first
  served. They do not require another format change.

`{"op":"packing"}` returns `store_id`, `head`, sealed `through`,
`mode` and durable `packed_layout`. Counters reset at bind and stay
zero with packing off. `batches` counts installed ranges. `independent`,
`temporal` and `unchanged` sum to `transactions`. Here `input_bytes`
is what compact sealing alone would have stored; `output_bytes` counts
actual winners; `saved_bytes` is the difference. `compaction` still
compares **hot** to final bytes. Do not add these savings together.

`anchor_bytes` sums the stored lengths referenced by installed
transactions. It is not a read counter. A sparse dependent point with
proofs charges two frames in `tier_reads`; a whole-object lookup can
get both in one range. Page and audit `decoded_bytes` still count
canonical transactions, not additional decoder work. A damaged
anchor can make the dependent version unreadable. There is no hidden
fallback or change of position. Use the [matched comparison](packing-benchmark.md)
to assess read amplification, actual allocation and renewal cost.

#### Choosing references

Use `planned` to maximize single-copy frame savings. For example,
with three revisions of a key, the third can depend on the second
only if the second stays independent. The planner can skip the first
opportunity to take a larger saving later. Use `adaptive` to favor
independent reads of recently requested versions when the savings
are close. It preserves [at least 7/8 of the maximum saving](architecture.md#d029--plan-disjoint-references-for-each-sealed-range)
relative to independent storage. This is **not** a latency or disk
space guarantee. The choice is permanent for that range. If future
reads shift, the extra cost can exceed the benefit.

Adaptive records only the transaction positions of the last 4,096
successful main `point` hits for this bind, including repeats and
already sealed positions. It records no keys or payloads. Misses,
branch calls, scans, feeds and transactional reads do not contribute.
Restart clears this memory, not the stored references.

`{"op":"packing_plan"}` returns `store_id`, `head`, `through` and `mode`
plus the following per-bind counters. Only adaptive has a nonzero
window. Only the two planners report installed work:

* `capacity`, `observations`, `resident` and `evicted` count window
  slots or hits, not distinct positions.
* `batches`, `transactions`, `candidates` and `selected` count sealed
  ranges, their transactions, legal and chosen links. `candidate_reads`
  and `selected_reads` count hits on their children **at preparation**.
* `independent_bytes` minus `output_bytes` equals `saved_bytes`.
  `greedy_saved_bytes` and `optimal_saved_bytes` price first-eligible
  and maximum-saving links against the same independent baseline.
* `read_cost_bytes` estimates extra point traffic on chosen links.
  `penalty_units` caps each link's estimate at its savings;
  `score_units` equals `8 × saved_bytes − penalty_units`. These are
  selection scores, not measured I/O. Use [bench-demand](demand-benchmark.md)
  to compare actual held-out reads.

### Automatic online maintenance

`--maintenance` defaults to `off`, which starts no background indexing; a complete
text index is still maintained by ordinary writes. `auto` resumes a partial
text index and verifies missing or incomplete event-time coverage in
bounded background batches. `eager` also starts a missing text index
immediately, including on an empty store. Neither mode rebuilds
damaged rows. Use explicit offline maintenance to investigate a failure.

Without any text index, `auto` builds one only after three successful
non-forced first-page main scans with a `latest`, `oldest` or `all` selector,
each of which was eligible: `cut.sequence >= 8`, `documents >= 4`,
`total_hits <= cut.sequence/8` and `total_hits <= documents/4`. These
are whole-result counts, not the returned page size. Main `tx_search`
counts as well, independent of the transaction's later decision. Hits
can be zero. A forced scan, cursor page, branch query, `exact` or
`event-time` selector does not count. Only aggregate counts and bytes
are kept, not search terms. The threshold is a heuristic, not a cost
guarantee. `eager` builds without that evidence.

One batch covers at most `--maintenance-rows` transactions (1..=16, default 8)
and at most 8 MiB of decoded transaction frames. A batch stops before the first
transaction that would exceed either bound, so the next batch resumes at that
transaction's sequence with no gap and no partially indexed frame.
`--maintenance-ms` (1..=60000, default 25) delays the next batch.
The two jobs alternate when both have work. Foreground writes can grow
the backlog faster than the worker reduces it. Tuning flags
given with `off` — explicit or default — as well as unknown modes and
out-of-range numbers are usage errors and exit `2`.

Maintenance status is one ordinary operation:

```sh
printf '{"op":"maintenance"}' | qoredb request --socket PATH
```

The result carries `store_id`, `options`, `head`, nullable `text` and `time`
progress, `text_pending` and `time_pending`, `selective_scans`,
`selective_scan_bytes`, `text_batches`, `time_batches`, `text_transactions`,
`time_transactions`, `decoded_bytes`, `max_batch_transactions`,
`max_batch_bytes`, `prepare_us`, `writer_us` and `max_writer_us`. Counters
describe work done by the current process only; reopening the store resets
them, while durable index coverage persists. `selective_scans` stops at
three. Batch counters and timings cover installed background work, not
ordinary indexed commits. `prepare_us` covers preparation outside the
writer; `writer_us` and `max_writer_us` measure installation, not time
waiting to acquire the writer. `*_pending` means work requested by the
current policy, not proof that all indexes exist.

## Explicit recovery

```sh
qoredb recover ROOT [--tier-dir DIR | --tier-pool DIR | --tier-code DIR] [--cache-bytes N] [--pretty]
```

`status`, `pin`, point/range/history/feed reads, `audit` and `ingest` refuse
before the backend starts a full repair. A valid allocator snapshot can still
be loaded. `recover` explicitly allows the full repair and prints the recovered
`info`, `open.backend_open_ns`, `open.schema_check_ns`, `open.full_repair_callbacks`
and `full_audit: false`. Schedule this separately from foreground work on a large
store. The callback count identifies the full-repair path, not a count of pages
or a proof of device I/O. See [the recovery study](studies/recovery-001.md).

## Read-only source preflight

```sh
qoredb source-check INPUT --max-bytes N [--max-line-bytes N] [--request-id-prefix P]
```

This checks a named normalized NDJSON file without opening a database. It
prints a byte fingerprint, request-shape counts, and the sum of candidate
payload bytes, not retained payload. See [source preflight](source-preflight.md)
for the held-file and refusal rules.

## Resumable chunk import

For a small normalized export, the [import rehearsal](import-rehearsal.md)
checks interrupted import, retained data, and a verified restore in scratch
storage. The default fixture never uses owner data.

Use [the import-plan producer](import-plan.md) for an ordered manifest, then
start or resume with [the durable cursor](import.md):

```sh
qoredb import ROOT MANIFEST CURSOR_DIR --start
qoredb import ROOT MANIFEST CURSOR_DIR
```

The active chunk is verified before any of its writes. Only a fresh cursor
directory can be started; a resume does not reread completed chunks. Keep
the cursor directory outside both the store and the source export.

The 16 TiB raw cap applies to one manifest. See the [planning limits](#multi-pb-import-notes)
before sizing a larger job.

## Streaming NDJSON ingest

```sh
qoredb ingest ROOT INPUT [--request-id-prefix P]
    [--max-line-bytes N] [--limit N] [--continue-on-error]
    [--progress-every N] [--storage-model MODEL] [--cache-bytes N]
```

`INPUT` is `-` for stdin. Each non-empty line is one transaction:

```json
{"request_id":"import/000001","mutations":[
  {"entity":"orders/42","event_time":1700000000,
   "operation":{"kind":"put","payload":"..."}},
  {"entity":"orders/43","operation":{"kind":"delete","reason":"cancelled"}}
]}
```

Operation kinds are `put {payload}`, `delete {reason}`, and
`restore {payload}`. The engine's bounds apply: entity/request IDs are
1..=256 UTF-8 bytes, a mutation body is at most 1 MiB, a transaction body is at
most 4 MiB, a transaction frame is at most 8 MiB, and a transaction holds
1..=256 mutations with **no repeated entity**. An ingest transaction must carry at
least one mutation. Unknown or duplicate JSON fields and an explicit `null`
request ID are refused.

### Request IDs, replays and `--limit`

`request_id` is the durability identity. If a line supplies it, the CLI
preserves it byte for byte. If it is absent, `--request-id-prefix P` is
required and the CLI derives a deterministic ID from the physical line number:
`P/<line>`. Replaying the same file with the same prefix reproduces the same
IDs, so a retry after a lost acknowledgement binds the same intent.

Before reading, the CLI takes the store's current `head` from `Store::info` and
uses it as a watermark. A receipt at or below that watermark is a **replay**: it
is reported under `replayed` and is never counted as a new commit, even on the
first input line or when the database already contains those rows. A genuinely
new receipt must equal the next contiguous sequence; anything else is treated
as a fatal invariant failure and stops ingestion. Reusing an ID with different
content is a `RequestConflict` and is reported as a failed record.

`--limit N` bounds **newly committed** transactions only. Replayed rows do not
consume the limit. Ingestion stops as soon as N new transactions have been
committed; unread input is reported by `input_complete:false`.

Always supply stable IDs when importing a real source. Do not invent fresh
random IDs on retry; that would duplicate durable work.

### Bounded streaming and exact accounting

The CLI holds **one line at a time**. `--max-line-bytes` has a fixed portable
maximum of 8 MiB and defaults to that maximum; larger values are rejected
before the store is opened. An oversized line is drained to its newline without
being materialized, reported as a failure, and reading continues when
`--continue-on-error` is set. The input is never loaded whole.

`streamed_bytes` counts every byte actually read from `INPUT`, including
newlines, drained oversized lines and a final line without a newline. It is
therefore exact for the bytes consumed, but it is **not** the input size when
`input_complete` is `false` (limit reached, abort, or read error). The summary
states this explicitly rather than presenting a partial count as the file size
or a full-input rate.

### Partial progress, fatal errors and uncertainty

By default the first failed line aborts ingest; already-committed transactions
remain durable. `--continue-on-error` keeps reading after request-level
failures (`Invalid`, `Limit`, `Unsupported`, `RequestConflict` and parse
errors). `--progress-every N` writes progress JSON to stderr every N new
committed transactions.

A commit error classified as `OutcomeUnknown`, `NeedsRecovery`, `Corrupt`,
`Storage` or `Io` always stops ingestion even with `--continue-on-error`,
because this handle can no longer establish durable state. The summary then
carries:

- `fatal`: `{line, request_id, class, error}` for the stopping failure, or
  `null`;
- `uncertain`: `true` only for `OutcomeUnknown`, where the durable outcome of
  that request must be resolved by reopening and retrying the same ID;
- `stream_error`: a read failure from `INPUT`, with the partial summary still
  printed;
- `store_consistent` plus `verification.expected_head/expected_events` and
  observed values: the CLI compares the store's post-ingest `head` and `events`
  against its own contiguous accounting. An inconsistent or unreadable store
  makes the command fail even if every line was accepted.

A read failure is not treated as an empty import: partial counts are reported
and the exit status is `1`.

The stdout summary is stable and always printed, including after failures:

```json
{"root":"...","input":"...","lines":5,"records":5,"committed":4,
 "replayed":0,"failed":1,"events_committed":7,
 "head_before":0,"head_after":4,"last_sequence":4,
 "streamed_bytes":512,"input_complete":true,
 "elapsed_ms":4,"commits_per_second":1000.0,
 "streamed_bytes_per_second":128000.0,
 "request_ids":{"explicit":4,"generated":0,"generator":null},
 "errors":[{"line":3,"error":"invalid JSON: ..."}],
 "errors_reported":1,"errors_truncated":false,
 "fatal":null,"uncertain":false,"stream_error":null,
 "store_consistent":true,
 "verification":{"expected_head":4,"expected_events":7,
                 "observed_head":4,"observed_events":7,"error":null},
 "store":{ ... }}
```

`errors` is capped at 12 entries; `errors_truncated` notes further failures.
The exit status is `1` when any record failed, a fatal/stream error occurred,
or the store did not verify.


### Learned storage policy (opt-in)

With a `learned-storage` build, pass an artifact created by the storage-ML
tools:

```sh
qoredb ingest ROOT INPUT --request-id-prefix import/batch-1 \
    --storage-model policy.json
```

Without that feature the flag exits with a usage error explaining the gate.
The default policy is the engine's deterministic size rule. The policy only
chooses whether to attempt bounded compression; durability and bounds remain
engine-owned.

## Guarded transactions and outcomes

```sh
qoredb transact ROOT INPUT (--cut FILE | --at SEQ) [--branch NAME] [--pretty] [--cache-bytes N]
qoredb outcome  ROOT REQUEST_ID [--branch NAME] [--pretty] [--cache-bytes N]
```

`transact` submits **one** transaction request, decoded strictly from `INPUT`
(`-` is stdin) before the store opens. The document is capped at 8 MiB, must be
one JSON value, and refuses duplicate or unknown fields. `INPUT` and
`--cut -` cannot both read stdin. An explicit `--cut` or `--at` base is
required on every submission; an omitted base is a usage error rather than an
implicit head pin.

```json
{"request_id":"guard-1",
 "conditions":[{"kind":"unchanged","entity":"orders/42"},
               {"kind":"version","entity":"orders/43",
                "version":{"transaction":7,"ordinal":0}},
               {"kind":"absent","entity":"orders/44"},
               {"kind":"range","start":"orders/40","end":"orders/50"},
               {"kind":"empty","start":"orders/60","end":"orders/70"},
               {"kind":"head"}],
 "mutations":[{"entity":"orders/42","operation":{"kind":"put","payload":"..."}}]}
```

Every mutated key must be unchanged since the base. Declare the other data
your decision depended on in `conditions`; a separate `point` or `range`
command cannot register those dependencies automatically. All conditions
must hold:

| `kind` | What is checked |
|---|---|
| `unchanged` | No newer version of `entity`, including an insert into a missing key |
| `version` | `version` was and still is the latest recorded version of `entity`, including tombstones |
| `absent` | No version has ever been recorded for `entity` |
| `range` | No intervening writes in the half-open key interval `[start,end)`, even an insert followed by a delete |
| `empty` | As for `range`, and the interval has no live values |
| `head` | No committed writes anywhere since the base; use this for a ranked result, where a nonmatch can affect the score |

Mutations use the same format as `ingest`. At most 256 explicit conditions,
1,024 combined range-key visits and 64 MiB of decoded deletion verification
are allowed. A limit error refuses the transaction, not the unexamined
part of a predicate. Conditions without mutations create a durable
`read_only` outcome if they pass. Both lists empty is invalid.

The printed `TransactionOutcome` carries `status` (`committed`, `conflict` or
`read_only`), `store_id` as 16 bytes, `request_id`, `base` (`null` for ordinary
ingestion), `checked_through`, `sequence` (committed only), `events`, and
`conflict` as `{kind:"condition"|"write", index}` or `null`.

A committed outcome advances the business feed, head and indexes once.
Conflicts and `read_only` outcomes persist retry records, but append no
versions or feed positions. `checked_through` is the head checked on first
submission. The first conflicting explicit condition or implicit write is
identified by its zero-based index.

Prefer a `pin` file: `--at` addresses a position **in the named store**,
not a portable store identity. To resolve a missing reply, reopen and
repeat the exact request at the original cut, or use `outcome`. Lookup
returns `null` for an unknown ID and exits `0` even for a retained conflict.
IDs are shared with `ingest`. Reusing one with changed conditions, writes,
cut or command type is a runtime error (`1`). To retry the business action
after a conflict, re-read at a fresh pin and use a new ID.

Use the current tools after the first guarded submission. Old clients
cannot interpret the new retry records. See [the runnable example](../README.md#prevent-a-stale-cancellation).

With `--branch NAME`, the base is a `BranchCut` and the submission is scoped to
that branch. The explicit base rule, conflict exit `3`, and retained
`BranchOutcome` lookup are the same; see [branch writes](#branch-writes).

## Reads at a pinned cut

```sh
qoredb point   ROOT ENTITY [--selector latest|oldest|exact:T:O|event-time:EPOCH] [--branch NAME] [--cut FILE | --at SEQ] [--pretty]
qoredb history ROOT ENTITY [--branch NAME] [--after SEQ] [--rows N] [--bytes N] [--examined N] [--cut FILE | --at SEQ] [--envelope] [--pretty]
qoredb feed    ROOT [--branch NAME] [--after SEQ] [--rows N] [--bytes N] [--examined N] [--cut FILE | --at SEQ] [--envelope] [--pretty]
qoredb range   ROOT [--branch NAME] [--after KEY] [--rows N] [--bytes N] [--examined N] [--cut FILE | --at SEQ] [--envelope] [--pretty]
qoredb range   ROOT [--selector SEL | --changes RANGE] [--from KEY] [--to KEY] [--prefix KEY] [--kind K] [--contains TEXT] [--cursor TOKEN] [--branch NAME] [--cut FILE | --at SEQ] [--rows N] [--bytes N] [--examined N] [--pretty]
```

Each command opens the store, obtains a cut, and reads at that immutable cut.
Without `--cut`/`--at` or a query cursor the current head is pinned. `--at SEQ` reconstructs a cut
at a recorded sequence (it must not exceed the head). `--cut FILE` reads a cut
from a file produced by `pin` (hex store ID) or the engine's serialized `Cut`
(byte-array store ID); `-` reads it from stdin. `--cut` and `--at` are mutually
exclusive. Either form lets separate invocations read the same snapshot as long
as transactions at or before that sequence do not change.

`point` prints one serialized `Version`, or `null` when absent. Exact versions
use zero-based `VersionId` ordinals: `exact:<transaction>:<ordinal>`. `latest`
and `oldest` are the entity endpoints at the cut; `event-time:EPOCH` uses the
same effective-time selection and coverage rules as temporal ranges.

Ordinary main pages without temporal query flags emit **NDJSON items** by
default and a page summary on stderr:

```json
{"rows":64,"next":64,"examined":65}
```

With `--envelope`, stdout is one page object:

```json
{"items":[...],"next":64,"examined":65}
```

`next` is `null` when the cut/page is exhausted. Continue a page by repeating
the command with `--after <next>` (`range --after` takes the key cursor; see
[enhanced range reads](#enhanced-range-reads) for the augmented cursor).
`--rows` is 1..=256, `--examined` is 1..=1024, and `--bytes` is 1..=32 MiB
(engine page budgets). They bound returned rows, examination work and
returned item bytes respectively.

Entity IDs are the same 1..=256 UTF-8 byte keys used at commit time. `range`
without enhanced flags walks live entity keys in order and skips deleted
tombstones.

For these original reads, omitting `--branch`, or
passing `--branch main`, keeps exactly the original main path and wire format,
including NDJSON for paged reads and a bare `Version`/`null` for `point`.
The [enhanced range](#enhanced-range-reads) uses one common response on both.
A named branch read uses a
`BranchCut` and always prints one JSON page object, even without `--envelope`.
See [named branches](#named-branches).

### Enhanced range reads

Passing any of `--selector`, `--changes`, `--from`/`--to`, `--prefix`,
`--kind`, `--contains` or `--cursor` selects the enhanced range path. It reads
one `BranchCut` (`main` is the implicit branch). Inside the key bounds it
selects versions before testing kind and payload, and always prints one
JSON object:

```text
{"cut":BranchCut,"selector":"latest","kind":"live","items":[...],"next":null,
 "examined":64,"decoded_bytes":32768,"skipped":0,"verified_versions":0}
```

Items are `BranchVersion` objects (origin fields included) on both main and
named branches. `selector` is canonical (`latest`, `oldest`, `all`, `exact:T:O`,
`event-time:EPOCH`, `changes:recorded:START:END` or
`changes:event-time:START:END`) and `kind` is lowercase. The default selector is
`latest`.

`--selector` accepts `latest`/`oldest` endpoints, zero-based
`exact:<transaction>:<ordinal>`, `event-time:EPOCH` and `all` (every visible
version). `--changes recorded:START:END` pages versions recorded at positions
`START..END`; `--changes event-time:START:END` pages versions whose effective
time falls in that interval. Both intervals are half-open: `START` is inclusive
and `END` is exclusive. Recorded `START` must be at least `1`; event epochs are
signed `i64`. Empty or inverted intervals are usage errors. `all` and recorded
changes are ordered by entity and then recorded position; event changes by
entity, event time, then position. Untimed versions never match an event query.

For state at `event-time:T`, choose the largest `(event_time, position)`
with `event_time <= T` at the recorded cut, including delete markers.
An untimed mutation can still win `latest`. `--at` limits what was **known**,
independently of the event time. A changes query returns each qualifying
version, **not** the state at either endpoint.

`--from KEY` and `--to KEY` bound the entity key interval half-open (inclusive
`--from`, exclusive `--to`); a `--from` that is not lower than `--to` is a usage
error. `--prefix KEY` selects a key prefix instead and cannot be combined with
either bound. `--kind live|any|put|restore|delete` filters after the visible
version has been selected. Deletions are skipped unless the kind is `delete` or
`any`; the default is `any` for `all` and changes, and `live` otherwise.
`--contains TEXT` requires a nonempty, case-sensitive literal payload substring
of at most 4096 bytes; it never matches a deletion reason.

Resume a page with `--cursor TOKEN` from `next`, repeating the selector or
changes, bounds, prefix, kind, contains, `--branch` and store. Without
`--at`/`--cut` the cursor pins the original position. An explicit cut must
agree. Changing the query, filter, cut, branch or store
fails. On main, `--cut` stays the ordinary `Cut` document: its `store_id` must
match this store and it is converted to the main `BranchCut`, so a foreign main
cut is rejected rather than retargeted. With `--branch NAME`, `--cut` stays a
`BranchCut` for that branch. Enhanced mode rejects `--after`; `--selector` with
`--changes`, `--prefix` with bounds, and unknown or malformed selectors,
changes ranges and kinds exit `2`. `--pretty` and `--envelope` are accepted, but
the enhanced output is already one JSON object. Page budgets may change.
Continue even on an **empty** page until `next` is `null`. A cursor binds
query and position for error detection, not secrecy or authorization.

The reader charges `examined` for each candidate (including filtered
ones), or one visit for an in-range visible key with no qualifying
version. A page allows at most 64 MiB of decoded transaction frames.
`skipped` counts extra invisible key or time-index skips, and
`verified_versions` counts recorded versions checked for legacy time
coverage. Each has a separate cap of 1,024. An indivisible lookup that
cannot fit, or a first matching row larger than `--bytes`, returns a
limit error, not a partial answer labelled as complete.

With the [example history](../examples/events.ndjson) loaded into `store`:

```sh
qoredb range store --prefix order/ --selector event-time:25 --contains confirmed
qoredb range store --from order/42 --to order/43 --selector all --kind delete
qoredb range store --changes event-time:10:31 --prefix order/42 --rows 1 > first.json
qoredb range store --changes event-time:10:31 --prefix order/42 --cursor "$(jq -r .next first.json)"
```

### Event-time coverage on existing stores

New stores record how many main versions carry effective times. Older
stores and writes by an older operator may lack current coverage.
Mixed timed/untimed histories then require bounded verification of
recorded versions for effective-time point and range reads. If this
exceeds the read budget, run the following on the ordinary main store:

```sh
qoredb index store --time --status
qoredb index store --time --limit 1000
qoredb index store --time
```

`--status` returns `null` without a marker, otherwise `through`, `head`,
`timed` and `complete`. `--limit` counts additional main transactions;
omit it to finish. Each batch verifies up to 64 transactions and 8 MiB
against history and time rows and saves its prefix durably. Once caught up,
commits maintain coverage. A completed run is a no-op until coverage falls
behind. This verifies existing entries; it does not repair them, change
business history, build the text index or replace an audit. Do not combine
`--time` with `--rebuild` or `--branch`.

## Named branches

```sh
qoredb fork     ROOT NAME [--from PARENT] [--at SEQ | --cut FILE] [--cache-bytes N] [--pretty]
qoredb branches ROOT [--after NAME] [--rows N] [--cache-bytes N] [--pretty]
qoredb pin      ROOT [--branch NAME] [--at SEQUENCE] [--cache-bytes N]
```

`fork` creates a named copy-on-write overlay from `PARENT` (default `main`) at
one pinned position. Without `--at`/`--cut` the parent head is pinned. For
`--from main`, `--cut` is the ordinary `Cut` document produced by `pin ROOT`;
its `store_id` must match the opened store. For a named parent, `--cut` is a
`BranchCut` whose `branch` must equal `--from`. `--cut` and `--at` are
exclusive. `NAME` must be 1..=256 UTF-8 bytes and must not be `main`.
Repeating the same name, parent and base is idempotent and returns the existing
`BranchInfo`; a different base for the same name is an error. Branches are
limited to 16 levels.

`BranchInfo` carries `name`, `store_id`, `branch_id`, `parent` (a full
`BranchCut`), `head`, `depth`, `own_events`, `own_payload_bytes` and
`own_frame_bytes`; `created` gives the fork's order in the store. The
`own_*` counters describe only this branch's sparse local writes, not copied
ancestor payload. There is no merge, drop or space reclamation, and the main
owner is trusted rather than an authentication or security boundary.

`branches` pages named branches in name order. `main` is implicit and is not
listed. `--rows` is 1..=256 (default 64); `next` is a name cursor for
`--after`. Each page also contains a store-wide `inventory`: `main_head`,
`named_branches`, `branch_transactions`, `branch_decisions`, `events`,
`logical_payload_bytes` and `stored_frame_bytes` with the store identity.
The last three counts include main and all named branches, counting each
inherited version **once**. Frame bytes exclude secondary indexes, receipts
and other overhead. `status` and the backup manifest's `store` counters
still describe main; the physical backup includes the entire branch catalog.

`pin ROOT --branch NAME [--at SEQ]` prints a `BranchCut`:

```json
{"store_id":[33,12,...],"branch":"feature","branch_id":[9,7,...],"sequence":2}
```

`sequence` is the branch's dense local position. A branch inherits every
position through its parent pin `p`; local branch writes start at `p+1`. An
inherited version keeps its original position and identity. **Position alone
does not identify a version across branches.** Use `(store_id, origin_id,
id.transaction, id.ordinal)`. `exact:T:O` selects a position in the specified
lineage. With `--cut FILE`, the CLI
for a branch read accepts this `BranchCut` with either byte-array or lowercase
hex ids in both `store_id` and `branch_id`; `-` reads it from stdin. The named
branch in the document must match `--branch` (or `--from`), and a cut from
another store is rejected by the engine.

### Branch reads

`point`, `history`, `feed`, `range` and `audit` accept `--branch NAME` with the
same `--cut`/`--at` rules as main. A named branch read always emits one JSON
envelope, never NDJSON, and accepts `--pretty`; the historical `--envelope` flag
is accepted but redundant on a named branch.

- `point` emits `{"cut":BranchCut,"version":BranchVersion|null}`. A
  `BranchVersion` is a `Version` flattened with `origin`, `origin_id`,
  `predecessor_origin` and `prior_live_origin`.
- `history`, `feed` and `range` without enhanced flags emit a `BranchPage`:
  `{"cut":BranchCut,"items":[...],"next":...,"examined":N,"decoded_bytes":N}`.
  `feed` items are `BranchTransaction` objects with `store_id`, `origin`,
  `origin_id`, `sequence`, `request_id`, `events` and the branch `order`.
- `audit` emits branch audit metadata over the branch's ancestry and local
  writes: `cut`, `after`, `transactions`, `events`, `logical_payload_bytes`,
  `next` and `decoded_bytes`.

Branch page budgets match main (`--rows` 1..=256, `--examined` 1..=1024,
`--bytes` 1..=32 MiB). Use the same branch and pin when resuming. Range
reads count visible keys including tombstones and can skip at most 1,024
additional invisible keys per page. A budget miss fails rather than
declaring the rest of the range empty.

### Branch writes

```sh
qoredb transact ROOT INPUT (--cut FILE | --at SEQ) --branch NAME [--pretty]
qoredb outcome  ROOT REQUEST_ID --branch NAME [--pretty]
```

`transact --branch NAME` reuses the ordinary request document and condition
semantics, but the base is a `BranchCut` and an explicit `--cut` or `--at` is
required. Mutations append only to the named branch; main head, counters,
frames and indexes are unchanged. Compare `order` lexicographically by
`(main, serial)`. Main writes have `(sequence, 0)`. Forks and branch
decisions use the current main head and a **store-wide** serial shared
across named branches. This does not insert artificial main feed entries.
A conflict
prints its `BranchOutcome` and exits `3`, exactly as on main. Branch retries are
scoped to the target branch: a request ID retained on `feature` is not visible
to main or another branch. `outcome --branch NAME` prints that branch's
`BranchOutcome`, or `null`; it exits `0` even for a retained conflict.

### Branch search

`search ROOT TEXT ... --branch NAME ...` accepts the same query, selector,
`--after`, row/byte/examined and `--scan` flags as main. A named branch always
uses an exact bounded scan over its ancestry and local writes; the text index
remains main-only and `path` is `scan`. With `--after TOKEN` and no explicit
cut, the cursor's own branch position is pinned automatically, so later main
or branch writes do not move the page boundary. A token from another store,
branch or query is refused.

Ingest, import, subscriptions (`subscribe`, `subscription`, `poll`, `ack`) and
`index` remain main-only. They reject `--branch` as a usage error rather than
silently targeting main.

## Durable subscriptions

```sh
qoredb subscribe    ROOT NAME [--after SEQ] [--cache-bytes N] [--pretty]
qoredb subscription ROOT NAME [--cache-bytes N] [--pretty]
qoredb poll         ROOT NAME [--rows N] [--bytes N] [--examined N] [--wait-ms N] [--cache-bytes N] [--pretty]
qoredb ack          ROOT NAME TOKEN [--cache-bytes N] [--pretty]
```

A subscription is a durable named cursor over the committed transaction feed.
`subscribe` creates it after `SEQ` (default `0`) and prints its
`SubscriptionStatus`:

```json
{"name":"orders","store_id":[33,12, ...],"started_after":0,
 "acknowledged":0,"pending_through":null,"head":2,"lag":2}
```

Repeating `subscribe` with the same name and the same original `--after` is
idempotent. A different start is an error, so an existing subscription is never
silently reset. `subscription` prints the same status for an existing name and
fails for an unknown one. `head` is the feed head when the status is read and
`lag` is the distance from the acknowledged position to that head.

`poll` prints exactly one `Delivery` object, never NDJSON:

```json
{"name":"orders","cut":{...},"after":0,"through":2,"items":[...],
 "token":"...","decoded_bytes":123}
```

When caught up, a poll returns an empty page (`through` equals `after`,
`token` null). A non-empty page carries a `token`, and the page is not
acknowledged until `ack ROOT NAME TOKEN` succeeds. Until then the same page is
redelivered unchanged, so a consumer that crashes between `poll` and `ack` sees
it again. Acknowledging the exact last token repeatedly is safe. Delivery is
**at-least-once, not exactly-once**: durably process the whole page before
acknowledging it. Deduplicate by `(store_id, sequence)` within the chosen
history, not by the token. A pending page that does not fit `--rows`,
`--bytes` or `--examined` is refused, not split; the position and pending page
stay unchanged. These are the same limits as `feed`, with `--rows`
counting transactions, not individual events. `cut` is the head observed
at first delivery. `items` contains precisely positions `(after, through]`;
later arrivals don't expand the outstanding page.

`--wait-ms` defaults to `0`, which probes immediately and exits. With
`1..=60000`, `poll` probes immediately and then keeps reopening the store until
it sees a non-empty page or the wall-clock deadline. Each attempt opens the
store, polls and closes it fully before sleeping with a bounded backoff
(starting at 5 ms, capped at 100 ms). Each probe still needs exclusive
access. The CLI releases it between attempts and before writing the page to
stdout. For an always-open writer, use the Rust `Subscriber::wait` API.
A wait still fails with a nonzero status and an error
on stderr when it is busy at the deadline (another opener retained the lock),
when full repair is required, when the store was replaced (`store_id` changed),
when the subscription is unknown, or on any other engine error. Missed data is
never reported as an empty page.

Use distinct names for independent consumers. Multiple workers using one
name can receive the same page; this is not a job lease. No subscription
operation advances the business feed. Backup includes checkpoints and
outstanding deliveries. Restoring an older backup may replay transactions
that a downstream system already processed. A token from a later delivery
cannot advance a checkpoint that never issued it.

## Text index and full-text search

```sh
qoredb index  ROOT [--status | [--rebuild] [--limit N]] [--cache-bytes N] [--pretty]
qoredb search ROOT TEXT [--selector latest|oldest|exact:T:O|event-time:EPOCH|all]
    [--branch NAME] [--at SEQ | --cut FILE] [--after TOKEN] [--rows N] [--bytes N]
    [--examined N] [--scan] [--cache-bytes N] [--pretty]
```

`index` builds the transactional text index over committed versions and prints
its progress:

```json
{"through":4,"head":4,"complete":true,"versions":5,"postings":3,"buckets":3}
```

`through` is the last indexed transaction and `complete` states whether the
index covered the head at the time of the call. Without `--limit` the run
covers the whole remaining backlog; `--limit N` stops after N transactions and
is resumed by running `index` again. Each batch (up to 16 transactions and
8 MiB of decoded frames) commits its coverage with the new entries. Once caught
up, the same durable transaction as each write maintains the index. This adds
space and write work. An empty store may be indexed before the first write.

`index ROOT --status` only reports progress (`null` if not enabled).
`index ROOT --rebuild` discards **only** the derived text tables, then starts
from the first transaction. Resume with plain `index`, not another reset.
This can fix a damaged projection, not missing or corrupt source frames.
Use `audit` to cross-check covered versions, postings and corpus statistics
against the authoritative transactions. Indexes are optional and stay in
`store.qdb`, including in backups.

`search` prints one JSON object on success. For example, after ingesting
[`examples/events.ndjson`](../examples/events.ndjson) and running `index`,
`qoredb search ROOT confirmed --selector event-time:25` finds the version
recorded in transaction 1. The default latest search has **no** such hit:
transaction 4 restored the entity with an empty payload. Inspect the indexed
version in history with `qoredb search ROOT confirmed --selector all`.

The response includes:

```json
{"cut":{"store_id":[184,37,148,250,165,228,69,65,77,219,145,134,26,182,241,52],"sequence":4},
 "branch":"main","selector":"all","terms":["confirmed"],"path":"index",
 "documents":4,"tokens":3,"total_hits":1,
 "items":[{"version":{"entity":"order/42","id":{"transaction":1,"ordinal":0},
 "event_time":20,"predecessor":null,"prior_live":null,
 "operation":{"kind":"put","payload":"confirmed"}},
 "score":{"numerator":12,"denominator":27}}],
 "next":null,"examined":1,"decoded_bytes":438}
```

`TEXT` is 1..=4096 bytes. Split on non-alphanumeric characters and lowercase
each Unicode word; all 1–16 distinct terms must match. No stemming or Unicode
normalization. Payloads use the same rules; delete reasons are never indexed.
The default view is `latest`, at most one live
hit per entity. `oldest`, `exact:T:O` and `event-time:EPOCH` select the
corresponding versions, and `all` pages retained versions. A selected deletion
is never a hit in any view. Hits are ranked by term frequency and document
length, then by entity, version sequence and ordinal, so pages are
deterministic. `documents` and `tokens` describe the selected corpus,
`total_hits` counts matches in it, and `items` carries the matched versions.
For `N` selected live documents (including empty ones), `T` total tokens,
`L` tokens in the hit and `f` occurrences of the distinct query terms in it,
the exact, unreduced score is `4*f*T / (4*f*T + T + 3*L*N)`. Even a
nonmatching update can change the score.

`path` is `index` for an indexed answer or `scan` for an exact scan. A scan is
used when `--scan` is given, when the store has no index, when the cut is not
covered by the index, and for `event-time`/`exact` selectors. Both paths answer
the same query on the same cut. Corrupt index entries fail closed instead of
being treated as absent. `decoded_bytes` counts decoded transaction frames,
including rereads to return the page, **not** physical disk traffic.

`--at`/`--cut` pin the read as for point reads. With `--after TOKEN` and no
explicit cut, the cursor's own cut is pinned automatically, so commits after
the first page do not move it. On a named branch that automatic pin is the
cursor's branch position, and a branch query always uses an exact bounded
ancestry scan (`path` is `scan`); the main text index is not consulted. See
[branch search](#branch-search). `--rows` is 1..=256, `--bytes` is 1..=32 MiB of
returned hits, and `--examined` is 1..=1_000_000 scanned versions or index
postings; the defaults are 20 rows, 8 MiB and 100,000 examined. Each request
also has a fixed 64 MiB decoded-work ceiling and is refused rather than
truncated when it would exceed it. `next` continues the page and is `null`
when the cut is exhausted. Resume with `--after <next>` and the same `TEXT`
and `--selector`: a token from another store or query is refused. Each page
recomputes the ranking, so a very common term can still exceed the work limit.

## Transaction audit

```sh
qoredb audit ROOT [--branch NAME] [--cut FILE | --at SEQ] [--after SEQ]
    [--rows N] [--bytes N] [--examined N] [--pretty]
```

`audit` pages transaction authority through `Store::audit_page`. It checks each
returned transaction's frame, entity/history/time indexes and retry/intent index
for internal agreement, and returns one JSON object with `cut`, `after`, `next`,
`transactions`, `events`, `logical_payload_bytes` and `decoded_bytes`.
`next` is `null` when the cut is exhausted; continue with `--after <next>`.
Page budgets are the same as `feed`. `--branch NAME` audits that branch's
ancestry and local writes and prints a `BranchAudit`; see
[branch reads](#branch-reads). Audit is read-only and does not replace
backup verification.

## Offline release audit

The same command works in Nushell and Bash:

```sh
qoredb release-audit ROOT [--cache-bytes N]
```

For the [single-node release process](production-releases.md), check
one standalone main history from position zero through its current head.
Stop the server first. There is no read-only engine handle here: this uses
one exclusive writable open without full repair, issues no application
writes and requires Linux `/proc/self/exe` to identify the running binary.
It does not accept an external tier, branch, partial cut or cursor.

The first pass checks every bounded audit page. The second streams
the ordered feed, including request IDs, event ordering, previous
versions, timestamps and complete operations, into a framed SHA-256
digest. Both passes must agree on transaction, event, payload and
decoded-work totals. This requires **two full history traversals**,
not a cheap status query. No payloads appear in the final JSON.
Compare the complete `qoredb/release-audit/v1` result before backup
and after a fresh restore using the same executable. The audit does
not verify inactive file bytes, branch histories, media durability
or the logical completeness of an upstream source.

## Offline backup, verification and restore

```sh
qoredb backup  SOURCE DEST [--max-bytes N]
qoredb verify  PACKAGE [--max-bytes N]
qoredb restore PACKAGE DEST [--max-bytes N]
```

These are **offline** operations. Close the writer first; `backup` takes a
read-only lock and requires `SOURCE` to be a store root containing only the
engine authority file. `DEST`/`PACKAGE` must not already exist. `restore`
stages, checksum-verifies and inspects the payload before moving it into
`DEST`.

`--max-bytes` is the physical byte budget for the call. The default is 16 TiB.
It is a safety cap, not a claim about logical capacity.

Each command prints a report containing the store info, physical bytes and the
SHA-256 digest. `verify` does not replace reading restored data in the
application; it checks layout, size, checksum and committed metadata.

## Reduced synthetic workload screen

```sh
qoredb screen ROOT [--entities N] [--events-per-entity N]
    [--max-events N] [--max-logical-bytes N] [--page-rows N]
    [--reopen-every N] [--cache-bytes N]
    [--recovery-mode scan|allocator-snapshot] [--cleanup] [--pretty]
```

`ROOT` must not exist. The screen creates one fresh store, performs real
durable commits, and prints a report on stdout plus phase progress on stderr.

What it actually does:

- commits deterministic `put` transactions with varying 1-3 mutation batches
  and deterministic payload sizes, stopping at the event and logical-byte caps;
- reopens the store every `--reopen-every` commits (default 8) and compares
  `head`/`events`, plus a reopen after the late-time phase and one final reopen;
- commits **late events**: one extra `put` per `entities/4` entities with an
  event time older than earlier writes, verifying that `latest` still reflects
  the newest committed version;
- reads latest/oldest/event-time points at a pinned head cut;
- pages `history` for sampled entities, all `feed` transactions, and `range`
  keys with `--page-rows` (default 16, max 256);
- reports distributions (payload bytes, events per transaction, versions per
  entity), write/read timings, commit and event rates, and point-read latency
  percentiles;
- reports `logical_payload_bytes` and `stored_frame_bytes` separately, with
  `device_bytes: null` and a note that logical bytes are not allocated or
  device bytes.

The report begins with explicit boundaries:

```json
{"screen":"reduced-synthetic","claim":"none",
 "baseline":"not qualified; this reduced synthetic workload makes no capacity claim",
 "ok":true, ...}
```

Hard caps keep it reduced: at most 10,000 entities, 300,000 events and 128 MiB
of logical payload, and `--max-events`/`--max-logical-bytes` may only lower
those. Large requests are rejected before a store is created. Late events
reserve a small part of the event budget so the late-time path always runs when
the caps permit it.

Each `checks` entry has `name`, `ok`, `checked`, `failures` and the first
failure detail. If any check fails, the report is still printed and the exit
status is `1`.

### Cleanup safety

By default the store is retained for inspection. With `--cleanup`, the CLI
captures the root directory and authority file (`store.qdb`) device/inode
identities immediately after creation. Cleanup removes only that exact regular
authority file, then removes the root only if its identity is unchanged and it
is empty. It does **not** enumerate recursively.

If any extra entry appeared, the authority was replaced, or the root was
swapped, cleanup refuses and preserves everything; the report then carries
`cleanup.removed_authority`, `root_removed`, `refused` and `preserved_entries`.
This prevents deleting externally added files or files in a replacement root.

### What this screen does not prove

It is a disposable, reduced, synthetic workload. Generated data is not a
representative trace, the figures are not throughput or capacity
qualifications, and `logical_payload_bytes` says nothing about device space,
compaction, retention or recovery cost. It cannot establish the
[joint product requirements](baseline-multipb.md).

## Multi-PB import notes

These are limits of the local reference tools, **not** a qualified
procedure for loading or backing up a multi-PB domain.

- Stream a read-only source copy or approved trace as NDJSON through
  `qoredb ingest`; do not materialize the import in memory.
- Preserve the source's transaction boundaries and request IDs. Retry with the
  same IDs; the engine deduplicates identical replays. A rerun against the
  existing database reports those rows as `replayed`, not new work.
- Keep one line per transaction. `--max-line-bytes` is capped at 8 MiB; choose
  a lower value only if the JSON encoding of a near-4 MiB transaction still
  fits.
- Count durable commits, replayed IDs, refused records and errors separately
  from attempts. The ingest summary provides these counters.
- For 2 PB of **raw NDJSON**, `import` would need at least 114 manifests
  (2 PB / 16 TiB ≈ 113.7). Give each plan its own cursor and a distinct
  namespace or globally unique explicit request IDs. The operator must
  reconcile ordering and completion across plans. Raw bytes do not count
  toward the retained logical floor.
- For a one-file package over 16 TiB, first budget destination space and
  set `--max-bytes` for `backup`, `verify` and `restore` from the observed
  physical length. Verify and restore into a fresh destination before use.
- Do not point `screen` at the owner's data: it requires a new root and is
  synthetic by design.
