# Checkpoints that reuse unchanged catalog pages

**Decision:** can the fused writer advance its two checkpoint anchors
without copying the cold catalog? The [fused proof](fused-publication.md#observed-result)
already passed the paced ACK gate. Do not repeat the full-copy benchmark
or change commit publication for this proof.

## Frozen protocol

- Opt in at creation. Keep fused payload publication, ordered receipts,
  cuts and the eight-decision cap from the older checkpoint. Existing
  fused stores keep their flat images. Build the indexed base once from
  the closed initial image; charge that separately from hot rotation.
- Store 4 KiB catalog pages in immutable generation files. A fixed
  three-level, 64-way page map uses hashed child references, each
  naming the generation, block and expected bytes. The generation
  header binds the logical length, root map and checkpoint anchor.
  An absent map entry denotes zero; a missing or damaged referenced
  block does not. Open only the chosen generation header and the
  selected paths, not the cold catalog.
- Reconstruct the durable private image from a checkpoint and the
  bounded redo tail. Emit only its changed pages and their copied
  map paths. Share unchanged references. On truncation, drop the
  invalid range by subtree and preserve zeroes on regrowth, including
  a partial boundary page. A rotation does not copy speculative
  catalog-open changes.
- Put the new header, data and map blocks in one file and sync it
  and its directory before switching the fused root. The older root
  never refers forwards into the new generation. Retain historical
  generation files that may contain shared blocks; this prototype
  bounds the generation count, not the cost of reclaiming them.
  Shared blocks are not redundant copies or separate failure domains.

## Frozen checks

1. Abort before and after switching the root. Verify the old or new
   checkpoint selection, exact retries, stable pinned reads and
   bounded replay, including with the newest generation file removed.
   Test multiple replacements, cap refusal, and missing or corrupt
   referenced blocks. Refuse damaged required metadata rather than
   zero-filling or performing a hidden full repair.
2. Use cold prefixes of **16, 256 and 1,024 transactions**. Keep the
   earlier fused study's closed seed and first eight offered
   requests, without pacing. Rotate every four decisions, measure
   the two tail rotations at each size, and remove the newest
   checkpoint. Require
   the older image to reproduce the acknowledged feed, prior pinned
   values and exact retries. No paced throughput run is needed.
3. For `D` final changed pages including a possible partial boundary,
   count physical map reads and the file bytes written. Each rotation
   may read at most `3 × (D + 1)` old map blocks and add at most that
   many map blocks, at most `D` data blocks, and one header. Apart
   from map reads, charge the old header and any boundary-page read
   to construction. Report the complete prepare and reopen reads
   separately so catalog I/O cannot disappear from the result.
   Require at least 4× growth in logical catalog size and at most
   2× growth in generation bytes written for the same rotation
   between the smallest and largest prefixes.
4. Report foreground time against the existing 21.4 ms planning
   envelope. The work screen is not a production tail-latency gate.
   Stop if the changed-page bound or fallback fails. If time misses
   despite bounded construction, keep the evidence and identify
   the remaining serialized work; do not increase the fixture or
   remeasure an unchanged design.

This is a shared-host synthetic architecture proof. It does not
qualify multi-PB capacity, power-loss recovery, page reclamation or placement
across devices.

## Reproduce

```sh
ulimit -c 0
cargo test -p qoredb --locked --offline --lib two_unit::checkpoint::fused::indexed_tests \
  -- --test-threads=1 --nocapture
QOREDB_INDEXED_CHECKPOINT_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::fused::indexed_tests::indexed_checkpoint_work \
  -- --exact --test-threads=1 --nocapture
```

## Observed result

The two process aborts recovered the expected checkpoint selection.
Removing the newest generation file left an older image that replayed
four decisions and reproduced the acknowledged feed, prior cuts and
exact receipts at each cold prefix. A required shared page or pack
that was damaged or missing refused access. A truncation followed by
regrowth before rotation did not resurrect the old suffix.

| Cold transactions | Logical catalog bytes | Generation bytes written, rotations 1 / 2 | Construction reads, rotations 1 / 2 | Foreground ms, rotations 1 / 2 |
|---:|---:|---:|---:|---:|
| 16 | 172,032 | 151,552 / 176,128 | 16,384 / 16,384 | 22.29 / 29.29 |
| 256 | 356,352 | 192,512 / 208,896 | 20,480 / 20,480 | 22.79 / 21.60 |
| 1,024 | 1,413,120 | 200,704 / 212,992 | 24,576 / 24,576 | 18.59 / 19.50 |

File lengths matched the counts. The catalog grew **8.21×**, while
generation writes grew **1.32× and 1.21×** at the two corresponding
rotations. All six met the changed-page bound. Prepare and reopen
reads, including the catalog reads needed to verify the new view,
were accounted for separately: total catalog reads per rotation
rose from 106,496 bytes at the smallest size to 122,880 at the largest.
The earlier fused workload supplied the seed and tail requests;
development fixture calibrations did not count toward this decision.

**Decision:** keep indexed checkpoints opt-in as a bounded construction
proof, not a foreground latency pass. Four of the six rotations missed
the 21.4 ms planning envelope. The run measures total foreground time,
not a phase-by-phase attribution: pack and root durability are still
ordered on the writer, with validation on both sides of construction.
Do not run another paced contrast on this layout. If the [architecture
comparison](domain-history.md) selects this writer, earlier preparation
must still preserve the ordered root switch and the eight-decision cap.
Moving the same four-ACK rotation to a thread makes no replay room.
