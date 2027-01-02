# Catamaran: one round for source durability and retained selection

Labs `249081a3`. Test-only, generated Scan stores, one trusted Linux
owner and an already verified base. No service access, real input,
independent device, power-loss or production claim. Keep [Convoy's
history, pressure, recovery and deadlines](convoy-protocol.md). Two
build jobs total. One timed arm at a time; no other builds, experiments
or cleanup then. Do not stop normal applications or change settings.

## Admission

The [Convoy replay](convoy.md#where-the-remaining-time-went) had
one interval with 80 ms available, 227.789 ms of source after
free resolution and 225.058 ms outside it. Another had 160 ms
for 682.234 ms of work. Simply overlapping the old calls cannot
cover either gap. Four workers did not solve it. Keep One, the
only arm to meet every operating gate, as the writer control.

Per eight offers remove five durable source transactions and four
file-sync/rename/directory-sync selections. Replace them with four
rounds each waiting for **two** file syncs and checked reads in
parallel. Pay for the source index as well as the recovery index.
At 90% active occupancy, four rounds have 115.2 ms per block.
Evenly dividing gives 28.8 ms per round; the final offer has
only 16 ms. Convoy arm 4 spent 20.122 s on 2,048 selection file
syncs, about 9.83 ms apiece. Even if two such calls serialized
at that mean, about 9.1 ms per group would remain for staging,
checking, queue waits and dispatch. That gives a plausible mean,
not a tail bound. A 228 ms single sync would still fail. Require
the new path to meet the actual gates, not the model.

## Authority, work and limits

* **Serial:** ordinary durable [Convoy](convoy.md) source, then
  [Basin](basin.md)'s exact retained file with sync, rename, parent
  sync and readback. **Twin:** execute the identical requests against
  a disposable private view of an immutable source file. This view
  has no durable role and cannot be opened as a serving store. Cap
  dirty page storage at 256 MiB. Count peak bytes. No user reply,
  external read, consumer result, audit of a new cut or archive
  installation before the complete decision has passed publication.
* Capture the same actual stored rows, including exact outcomes,
  consumer checkpoint and token. Cover all unapplied records, at
  most eight, each at most 256 KiB. Include the same base identity,
  hash chain, block order and replacement seal as Basin. No event-only
  recovery ([Towline](towline.md)) or election by event head
  ([Watchpost](watchpost.md)). Earlier unacknowledged work is private.
* Twin pre-creates two separate files with synced names. Each holds
  two fixed banks. Write one complete, checksummed, generation-tagged
  window to the alternating bank, linked to the exact prior bank.
  Both banks must validate and agree on succession. A generation
  can repeat the tip only to select the verified replacement. Reject
  missing, torn, disconnected, substituted or ambiguous evidence.
  Never fall back to an older readable bank. Preserve exclusive
  ownership and compare the previous selection before every change.
* The **retained** file, outside the source, selects the prefix.
  The local file cannot outvote it. Require successful persistence
  and byte readback of both copies before releasing any member.
  On error stop admitting work. After interruption a complete new
  retained choice can be recovered as a lost reply; a local-only
  advance cannot. Require a fresh sync on recovery before using an
  observed but possibly unforced choice. A damaged trusted path
  refuses, not availability under arbitrary loss. As in Basin, no
  defence against coherent rollback of trusted state. Not consensus.
* For both writers, install each published group in a single
  transaction per affected private index. Confirm only after readback
  of the final value of every changed key and cursor. Twin maintains
  a separate local index with its own immutable base. Count progress
  only after both installations. Keep a union of at most eight
  outstanding decisions, including work admitted but not yet replied.
  Exclude the last two positions from installation, including the
  partial final pair. Seal the retained prefix at 2,048, switch only
  with the checked replacement, keep the same audit and transfer.
  Verify Twin from the local base, matching bank and index without
  using the retained body; then remove the source and first private
  layer. Restore both writers solely from the selected replacement,
  sealed layer, suffix index and retained window. Check every original
  reply, retry and delivery. Report both reconstruction costs separately.
* Compare [fused publication](../fused-publication.md), which shared
  one failure domain and rotated a full catalog, and [Weft](weft.md),
  which relied on a separately selected parent. [Scalog and Delos](../architecture-references.md)
  distinguish placement, order and switch authority. Here there is
  one publisher, not a distributed sequencer. Count the two sinks,
  preallocation, reused space, active suffix and both growing indexes.

## Safety first, then one panel

Exercise real process exits before and after either copy gets ahead,
lost reply, stale and damaged banks, repeated turnover, missing
selection, wrong predecessor, concurrent publisher, ninth position
and both small generation restores. Require exact retries and pending
delivery after source removal. Stop on an incorrect choice, incomplete
recovery, uncharged work or lost evidence. Match `QOREDB_CATAMARAN`
in debug and release before scale. Keep structural reports separate
from measured times.

Use one fresh [100 GB logical load](breakwater-replay.md), ≥1 TB
free on entry, 450 GB sampled cap, 512 GB reserve. Fresh restorations
in order: **off Serial Twin; on Twin Serial; on Serial Twin; off
Twin Serial**. Full independent regeneration on index 2. Use the
same 512 blocks of `(1,2,3,4),5,(6,7),8`, four dependency shapes,
16 ms original spacing, one inline range resolver, separate audit,
512 MiB/s checked Overlap receiver, 64 MiB periodic syncs and
128 MiB maximum unconfirmed. Keep final file and directory syncs.

Use the [shared-host](../shared-host.md) and [Crosswind](crosswind-protocol.md)
rules: 1 s measured low entry, seek up to 30 s, 50 ms samples,
250 ms gap limit. Same 256 KiB synced competitor every 8 ms when
on, ≥4,096 completions and ≥256 per eighth, zero when off.
Retain every observation. Require 3 GiB by 8.192 s, checked copy
within 60 s, switch before 65.520 s with a later reply, all
4,096 protected replies and 4,094 installations by 65.536 s,
≤8 callers and ≤58.9824 s active including notification, audit
peak ≤192, age ≤2 s and end debt ≤8 including late writes.

Predict Twin costs less active service in each matched pair. Require
verified host coverage, both orders and both load conditions, actual
overlap of the paired writes, no loss of useful timely work, no worse
scheduled p99 and **all** Twin operating gates before claiming a win.
Keep resolver, writer, per-copy sync intervals, installation credits,
selected bytes and finalization separate. Repeat Convoy's busy-period
analysis. No retuning after a miss. Bind `QOREDB_CATAMARAN_SCALE` to
the plan, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized` false.
