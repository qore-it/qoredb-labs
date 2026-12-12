# Durable catalog checkpoints with bounded replay

**Decision:** after losing the newest checkpoint, can the two-unit layout
resume at the acknowledged head without copying or walking cold catalog
data? The [catalog contrast](catalog-recovery.md) already ruled out treating
full repair as a fast readiness path.

## Protocol

- Keep at most two referenced immutable catalog checkpoints and a checked
  tail. The only publication point is a synced root record naming the
  acknowledged journal tip, its digest and the checkpoint generations.
  Sync a payload fragment or pack before staging its catalog change, and
  sync each journal record and its directory before publishing the root.
- Use a private copy-on-write catalog view for this experiment. Journal
  the ordered physical changes for one completed `Store` decision at a
  time, including the allocator state, retry index and locator changes.
  Nobody can serve reads or receive an ACK from the private view before
  publication. This is not a new portable catalog format.
- Reopen a sealed file in place and overlay only referenced journal
  changes. Bind the base to its generation, file length, header digest
  and journal anchor. Refuse full backend repair. Losing or invalidating
  the newest checkpoint header can select the older generation; a gap
  in the required tail, bad digest or unverified head must refuse.
- Cap the tail at eight records of at most 1 MiB each **from the older
  referenced generation**, not just the newest. Refuse new decisions
  when the cap is exhausted; a checkpoint may advance the older anchor
  before pruning covered records. Checkpoint creation can stream a copied
  image outside readiness; restart must not make that copy.

## Pass conditions

1. Kill a process immediately before and after journal-tip publication
   and before and after checkpoint selection. The prior or new committed
   view must match the actual publication point. Replayed requests must
   keep their receipts. Reject a missing or damaged required delta even
   if the older checkpoint itself can open.
2. Hold the same small tail (including a packed-unit move) over 16, 256
   and 1,024 cold transactions with empty application payloads. Remove
   the newest checkpoint and recover from the older one. Compare head,
   pinned reads, feed, retry receipts and pack placement with the checked
   reference. Do no full scan or checkpoint copy on this path.
3. Count checkpoint bytes read through the first correct pinned lookup,
   including candidate header checks, separately from journal bytes and
   records. Screen against 256 KiB of checkpoint reads and at most 2×
   growth from smallest to largest. Timings are descriptive. Exhaust the
   tail while the newest checkpoint alone would still have room, and
   check that admission obeys the older-generation cap.

Stop after this bounded proof. It cannot certify unopened checkpoint pages,
survive loss of the root or both generations, or establish bounded steady
write cost, power-loss durability, multi-host recovery or multi-PB capacity.

The prototype uses `two_unit::checkpoint::CheckpointStore`. The inner
`Store` never escapes the wrapper: its catalog writes are private until the
root is published. The normal one-file and two-unit opens still use their
existing paths. Passing the replay bound does not cap the cost of making a
new checkpoint or the size of each decision's allocator writes in a future
large catalog.

```sh
ulimit -c 0
QOREDB_CHECKPOINT_STUDY_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::tests -- --nocapture
```

## Observed fallback

**Release passed the frozen work screen.** After removing generation 1,
each cell opened generation 0 in place and replayed the same five decisions:
seal, pack relocation, two puts and a tombstone. The 10-byte application
payload and the acknowledged head, retry receipts, pinned reads and pack
placement matched the checked reference.

| Cold transactions | Older checkpoint file bytes | Journal bytes read | Release checkpoint bytes read | Debug checkpoint bytes read |
|---:|---:|---:|---:|---:|
| 16 | 172,032 | 258,801 | 8,192 | 8,192 |
| 256 | 356,352 | 295,782 | 8,192 | 163,840 |
| 1,024 | 1,409,024 | 295,782 | 8,192 | 696,320 |

Release read 4 KiB to check the header and 4 KiB while applying redo. It
read no additional checkpoint bytes at open or through the first pinned
lookup. The observed time was 0.31–0.59 ms in release on shared scratch
with uncontrolled OS cache; it is descriptive, not a device or owner SLO.
Debug failed the same work screen. All of the extra reads occurred at
catalog open, not redo or lookup. In redb 4.4.0, the debug-only
`mark_allocated_page_for_debug` visits the catalog trees even when it loads
a valid allocator state. Neither build changed redb's checks for that
profile or entered full repair.

Four real process aborts bracketing tip publication and checkpoint
selection recovered the corresponding durable state. A bad newest header
also selected the older checkpoint. Missing or damaged required deltas,
or an invalid remaining checkpoint, refused readiness. Admission refused
the ninth decision even when the newest checkpoint needed no replay; an
exact existing retry still returned its receipt, and rotating the older
anchor admitted another decision.

**Design decision:** retain the bounded local fallback as a candidate.
It avoids copying cold metadata at release startup over the measured
range. The prototype still materializes whole checkpoints and journals
physical catalog writes. The [write-pressure contrast](checkpoint-write-pressure.md)
measured that cost. Recovery held, but the journal and comparable latency
screens did not. The [lossless record](redo-compaction.md#timed-result)
cleared the byte screen without weakening the fallback or changing
one-file and two-unit defaults, but still did not keep up at the
offered rate.
