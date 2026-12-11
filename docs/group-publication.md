# Two decisions, one root publication

**Decision:** can the checkpoint prototype share its largest measured
durable wait without changing the ACK contract? The
[phase contrast](durable-phase-attribution.md) selected root publication
first. Journal and payload syncs stay per decision.

## Frozen contract

- The opt-in pair call reserves room for two distinct new IDs from the
  **older** checkpoint before writing either. It also accepts an exact
  replay of two already committed IDs, even at the cap. Reject a mixed
  replay/new pair or repeated ID; the single path stays available.
- Stage two ordinary decisions in order, including two individually
  synced deltas. Publish the final root once. Return neither receipt
  until that root is durable. Before that publication, the old root is
  the only authority; failed staging requires reopening the private view.
- Abort after the first delta, after both deltas before publication, and
  after publication before receipts. Remove the newest checkpoint and
  require neither or both decisions, in sequence. Check earlier cuts,
  individual and paired retries, and the older-anchor cap. No changes to
  pruning or to the single writer's default.

## Frozen contrast

Compare lossless single publication and lossless pairs from the same
closed seed, three release pairs with alternating order. Keep 1,024 cold
empty-payload transactions, 130 offers at 8 ms, the same two-key 256-byte
requests, and rotation after every four ACKs. Don't cross a rotation
boundary or an admission boundary while forming a pair.

An eligible first offer may wait at most one scheduled offer interval
for a second. Service a singleton at the deadline if no second offer
is due in time. Record actual wait (including scheduler delay) separately
from service; both members use the same post-publication ACK timestamp.
Abort each writer after the ACKs, remove its newest checkpoint and
verify every receipt and feed entry on the older-anchor recovery path.

The proof requires exactly one root publication per pair and the same
per-decision payload and delta sync counts. Record offer-to-ACK p99,
mean service per ACK and counts of pairs, singletons, rotations, refused
offers and root syncs. Select a measured gain only if the grouped writer
reduces mean service per ACK by at least 10% without increasing p99 in
at least two of three matched pairs. Screen the grouped p99 against the
existing 40 ms absolute work budget. This contrast against the single
publisher is not a qualification against the original two-unit reference.

Stop after this pair-only contrast. If it is safe and helpful but still
misses the latency budget, test the journal wait separately. Do not
increase group size or relax durability to improve this result.

```sh
ulimit -c 0
QOREDB_CHECKPOINT_GROUP_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::write_study::group::paired_write_pressure \
  -- --exact --nocapture --test-threads=1
```

The ordinary smoke run ends with a lone eligible offer to exercise the
singleton deadline. The prototype pairing wait lives in the study
driver; the store API only takes an already assembled pair.

## Observed result

The three real crash points recovered **neither decision before root
publication and both afterward**, including after loss of the newest
checkpoint. Exact pair and individual retries returned the same
receipts. With one replay slot left, the pair refused without writing;
at the cap, the same pair could still replay. A failed second apply
left the first delta staged but unpublished; reopen served the old root.

All six timed writers recovered all 130 acknowledged decisions, with
six records replayed from the older checkpoint in each case. Each grouped
run made 65 pairs and cut root-file and root-directory syncs from 130 to
65 each. Individual delta sync counts stayed at 130 file and 130 directory
calls per arm.

| Pair | Single ACK p99 | Grouped ACK p99 | Mean service reduction | Grouped root sync time per ACK | Grouped journal sync time per ACK |
|---|---:|---:|---:|---:|---:|
| 1 | 1,054.7 ms | 743.1 ms | 18.7% | 2.33 ms | 2.87 ms |
| 2 | 1,041.7 ms | 743.8 ms | 18.4% | 2.35 ms | 2.75 ms |
| 3 | 1,042.5 ms | 893.2 ms | 10.9% | 2.56 ms | 2.86 ms |

Requested formation waits never exceeded 8 ms; observed waits reached
about 8.07 ms because of scheduling. Backlogged offers were already
available and did not add a formation wait. All three pairs met the gain
rule but none met the 40 ms ACK budget.

**Decision: isolate the journal barrier next.** Keep pair size, shared
root publication and payload staging fixed. Test two individually
addressed deltas in one bounded durable journal object, without moving
the ACK boundary or counting the group as one replay decision. Do not
promote the paired writer from this result.
