# One durable authority for a bounded commit unit

**Decision:** can the two-unit checkpoint candidate publish payload,
ordered catalog decisions and retry receipts with one stable-media
barrier? This is the [write-path pivot](write-path-pivot.md), not a
payload-only timing trial.

## Frozen protocol

- Keep the two logical payload routes. Locators under the private
  catalog name checked byte slices of a shared append lane instead
  of four loose fragment files. This does not isolate devices or
  distribute transactions. The one-file engine remains the oracle.
- A publication has one or two logical decisions, at most 16 MiB of
  encoded payload in total, and two individually bounded catalog
  deltas (at most 1 MiB encoded and decoded for each). Keep existing
  lossless redo for the timed arms. Store the payload slices and
  deltas together. Catalog redo still carries request identity and
  receipts. A failed private apply cannot publish a prefix of a pair.
- A distinct `fused.state` root registers the store's `commit.lane`,
  its two checkpoint anchors and their byte positions. The root
  switches only on checkpoint rotation. Normal checkpoint open
  cannot serve this format. The lane has a verified store identity,
  two fixed witness regions and an append region, bounded to 256 MiB
  for this experiment. Do not reclaim covered payload addresses.
- Index nine witness slots by first logical decision modulo nine.
  Never overwrite a slot needed above the older checkpoint; admit
  at most eight replay decisions from it. Each publication writes
  the body and two separately checkable copies of its witness, on
  different aligned pages in the same file, then syncs that file
  once before ACK. The witness binds the decision range, body byte
  range and digest, and the resulting catalog head and digest.
  No group-time directory sync or separate root publication is
  allowed.
- Recovery reads the fixed witness window even if there is a gap;
  a valid witness requires its exact body and continuation. One
  surviving copy is sufficient if its body and chain check. Reject
  disagreement, an unusable required witness, or missing, truncated
  or damaged required bytes. Ignore an unwitnessed staged body.
  Reopen from the newest usable checkpoint or the older one; count
  replay in logical decisions. On exclusive reopen, repair a
  deficient witness copy from checked evidence and sync the lane
  and root directory before serving replays. A pre-sync witness
  can still be visible after process exit, so verification alone
  is not sufficient to return an ACK on reopen. Prune checkpoint
  images only after the rotated root is durable. An unchanged
  nonempty head does not rotate a healthy newest image: the last
  committed unit must stay in the checked witness window. A pinned
  cut must not depend on old payload being in the replay tail.

The gate covers process abort and the named damage controls on a
sync-honoring local filesystem. Once a pair is witnessed but no ACK
has returned, both decisions may recover (lost ACK). If interrupted
witness I/O leaves ambiguous evidence, refuse rather than shorten the
head. The copies share a failure domain; rollback or erasure of both
copies to an earlier state beyond the checkpoint watermark is not
covered. This is not a power-loss or multi-device resilience proof.

## Frozen falsifiers

1. Use actual process aborts with a partial body, a complete
   unwitnessed body, and after the publication sync before ACK.
   Require old/old/new whole-prefix recovery and exact retries,
   including after removing the newest checkpoint. Check both
   payload routes, feed order and pinned cuts against a reference.
2. Remove the lane or truncate or alter the required final body
   while the witness remains, including when falling back to the
   older checkpoint. Require refusal. Lose one witness copy and
   verify the other still binds the final body. Check at least two
   checkpoint replacements, and ensure a new pair cannot cross the
   eight-decision cap even though exact retries remain replayable.
3. Only after correctness, run one release cost assay of 16 pairs
   on the same 1,024-transaction cold seed and rotate every four
   ACKs. Admit the paced contrast only if every pair used exactly
   one file sync for publication and no other foreground durability
   barrier, publication p95 including buffering and witness work
   is at most 6 ms per pair, and mean serialized service plus
   rotation is at most 7.2 ms per ACK.
4. If admitted, compare against the bundled-journal pair in three
   alternating-order release pairs, 130 offers at 8 ms per arm,
   rotation every four ACKs and the same seed and input shape.
   Require every offer ACKed and verified after process abort and
   newest-checkpoint loss. Report queue depth at the four 32-offer
   boundaries, crediting only ACKs already returned; permit at most
   one pair outstanding at each boundary. Require no deferred
   rotations, the same recovery cap and ACK p99 at most 40 ms in
   every candidate arm.

Stop if the required-tail proof or cost envelope fails; do not tune
a single sync or enlarge the fixture to pass. If rejected, the next
structural contrast is bounded overlap behind ordered publication.
No outcome changes a default or qualifies representative capacity.

## Reproduce

Run the recovery proof before the release assay. The release test
starts the paced contrast only if the cost assay admits it.

```sh
ulimit -c 0
cargo test -p qoredb --locked --offline --lib two_unit::checkpoint::fused:: \
  -- --nocapture --test-threads=1
QOREDB_CHECKPOINT_FUSED_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::write_study::group::fused_write_pressure \
  -- --exact --nocapture --test-threads=1
```

## Observed result

Eight subprocess abort cases passed. Partial and complete unwitnessed
bodies stayed invisible. A valid first witness let reopen verify and
stabilize both decisions; a crash after the sync preserved the whole
pair even when the newest checkpoint was removed. A missing lane,
truncated or corrupt final body, and gaps in required witnesses
refused recovery. Checkpoint replacements preserved old cuts, and
the byte-capped lane still reserved admission in logical decisions
from the older checkpoint. A failed second apply left the lane
unchanged.

The release cost assay recovered all 32 receipts after newest-checkpoint
loss. Each pair used one publication file sync. Publication p95 was
**4.23 ms per pair** against 6 ms, and serialized service plus rotation
averaged **4.70 ms per ACK** against 7.2 ms. That admitted the contrast.

| Pair | Bundled-journal ACK p99 | Fused ACK p99 | Fused service + rotation / ACK |
|---|---:|---:|---:|
| 1 | 599.5 ms | 14.3 ms | 4.90 ms |
| 2 | 614.3 ms | 14.0 ms | 4.95 ms |
| 3 | 613.0 ms | 13.1 ms | 4.94 ms |

Both arms verified all **780 receipts** after process abort and
newest-checkpoint removal, with six decisions replayed per writer.
The fused arm had no outstanding offers at any of the four sampled
boundaries in any run. The control had 12, 24, 36 and 48 outstanding
at those boundaries in each run. Both rotated exactly 32 times per
writer. Offline recomputation matched the decisions.

**Decision:** retain the fused authority as the opt-in capacity
candidate. All three candidate arms cleared the 40 ms work gate; don't chase
further ACK gains on this fixture. Rotation still copies the full
1,413,120-byte catalog image and occupied **62.5–63.0%** of the fused
writer's serialized work. At the measured commit service rate, the
planning model leaves roughly **21.4 ms per four-ACK rotation** with
10% headroom, versus a measured mean of 12.4–12.6 ms on this small
catalog. This is not a cold-size extrapolation. The [indexed checkpoint
proof](indexed-checkpoints.md#observed-result) subsequently bounded
construction bytes without clearing the foreground time envelope.
Segmenting the retained lane remains necessary for large placement.
No default changed.
