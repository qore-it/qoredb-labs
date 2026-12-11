# One journal sync for two decisions

**Decision:** does sharing the journal barrier help after the
[shared-root proof](group-publication.md#observed-result)? Keep the pair
size, root publication, payload syncs and replay budget unchanged.

## Protocol and checks

- An opt-in pair encodes the same two self-checking, individually indexed
  deltas. A bounded header binds the first index and the member lengths.
  Write one immutable file and give it both adjacent delta names as
  hard links. Sync the file and directory, then publish the root.
- Both names are unpublished slots until the root advances. Recovery
  opens the required name, checks the framing, and reads only that
  member. Sequence, digest, previous anchor and decoded-size checks are
  still per decision. Count two decisions against the older checkpoint
  cap even though they share an inode. Existing single-record journals
  still replay, and pruning one name does not invalidate the other.
- Abort with only the first member written, with the complete bundle
  durable but before the root update, and after the root update before
  ACK. Remove the newest checkpoint and check the exact visible prefix,
  retry receipts and pinned reads. A missing or corrupt required member
  must refuse recovery even if the other name or member is present.

## Frozen contrast

Compare the existing paired writer with the bundled-journal pair in
release, over three matched runs with alternating order. Use the
[same paced workload](group-publication.md#frozen-contrast): one
1,024-transaction cold seed, 130 offers at 8 ms, lossless encoding,
pair size two, and rotation after four ACKs. Both writers must share one
root publication per pair. The bundled writer shares only the journal
file and directory sync, not ACKs, payload syncs or decision identities.

Abort each writer and remove its newest checkpoint after the run.
Require recovery of every receipt within the eight-record cap. Record
root and journal sync calls, formation delay, mean service per ACK and
offer-to-ACK p99. Call a pair helpful only for at least 10% lower mean
service without a p99 increase. Require at least two helpful pairs to
select an improvement. Screen p99 against the same 40 ms work budget;
this is not a production SLO.

Stop after this contrast. If the candidate is safe and helpful but
misses latency, use the traced remaining waits to choose the next
isolated test. Do not increase pair size or change defaults.

```sh
ulimit -c 0
QOREDB_CHECKPOINT_BUNDLE_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::write_study::group::bundled_journal_pressure \
  -- --exact --nocapture --test-threads=1
```

The opt-in method is `CheckpointStore::commit_bundled_pair`. Its
singleton fallback uses `commit`. The recorded replay-read bytes include
one fixed header charge per required bundled member, not the entire
object or the bytes written to disk.

## Observed result

The three process-abort cases recovered neither decision with a partial
bundle or with a durable bundle and the old root. After the new root
was durable, recovery saw both. Exact retries and pinned reads survived
newest-checkpoint removal in all three cases. A missing second name or
a corrupt second member refused recovery. A mixed chain reached the
eight-decision cap: a pair refused with one slot left, and exact retries
still worked at the cap.

The six timed writers recovered all 780 receipts, each replaying six
decisions from the older checkpoint. The bundled arm cut journal-file
and journal-directory syncs from 130 to 65 each per run. Both arms
kept 65 root-file and 65 root-directory syncs, 260 payload-file and
260 payload-directory syncs, and 32 foreground rotations per run.

| Pair | Separate ACK p99 | Bundled ACK p99 | Mean commit service reduction | Bundled journal sync per ACK |
|---|---:|---:|---:|---:|
| 1 | 827.2 ms | 695.5 ms | 11.8% | 1.42 ms |
| 2 | 860.0 ms | 684.0 ms | 11.6% | 1.41 ms |
| 3 | 913.9 ms | 730.4 ms | 12.4% | 1.49 ms |

All three pairs met the gain rule; none met the 40 ms ACK budget.
The trace recomputation agreed on the verdict. These are shared-host
process-abort results, not a power-loss or production latency claim.

### What still occupies the writer

In the bundled arm, payload syncs took **5.44–5.55 ms per ACK**,
foreground rotation **3.36–3.43 ms**, root syncs **2.37–2.42 ms**, and
journal syncs **1.41–1.49 ms**. Commit service plus rotation cost
13.13–13.49 ms per ACK before pairing waits and other driver overhead.
Even subtracting all rotation time leaves 9.77–10.06 ms per ACK at
an 8 ms arrival interval. Halving the measured payload sync time in
isolation still leaves 10.41–10.71 ms. This is work accounting, not a
latency prediction.

**Decision: test sharing the payload barrier next.** Check that a
bounded immutable payload object can hold the same frames and sync
before the journal, preserving exact retries and selected-slice pinned
reads. Keep the journal, root, rotation cadence and eight-decision cap
fixed for the contrast. This is the largest measured wait, not a
claim that one change will clear the queue. Keep the journal bundle
opt-in.
