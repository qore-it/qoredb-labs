# Durable ACK phase attribution

**Decision:** which part of the lossless writer's ACK path explains the
queue that persisted after [shrinking the journal](redo-compaction.md#timed-result)?
Measure the existing path before proposing a sync or layout change.

## Frozen contrast

Run the same [write-pressure workload](checkpoint-write-pressure.md#frozen-test)
in release: three counterbalanced reference/lossless pairs, 130 offers at
8 ms, two 128-byte payloads per transaction, and rotation after every
four candidate ACKs. Keep the post-abort receipt/feed check and
newest-checkpoint removal. The existing latency and work screens stand.

For every offered commit, record disjoint monotonic intervals:

| Interval | Boundary |
|---|---|
| Payload | Encode and stage the two fragments, including their file and directory syncs |
| Catalog commit | The Redb commit: durable in the reference, private in the candidate |
| Redo encoding | Serialize and sign raw redo; optionally compress and check the lossless record |
| Journal persistence | Create and write the delta, sync its file, then sync the parent directory |
| Root publication | Validate and encode the root, write and sync the pending root, rename, and sync the directory |
| Residual | Commit wall time minus the five intervals above, including request lookup and catalog preparation |

Within the payload, journal and root intervals, separately count and time
the actual file- and directory-sync calls. These nested times are not
additional intervals. For each new ACK, require two payload-file and two
payload-directory calls in both arms. The candidate must also record
one file and one directory call in each of journal and root publication.
The reference's catalog commit is measured as one interval, not as a
count of Redb's internal syncs. Do not time rotations inside commits.
Keep all probes test-only and charge no validation or JSON output to ACKs.

For each latency-comparable pair, compare mean commit service over fully
acknowledged streams. Count a **publication-wait finding** only if the
candidate misses latency, candidate journal and root sync time is at
least half the positive candidate-minus-reference commit-service
difference, and the two arms recovered every receipt. Require that
finding in at least two of three pairs to select a publication-barrier
experiment over another encoding or rotation change. This is a rule for
selecting the next test, not a counterfactual estimate of throughput.
Durations are wall time inside calls on shared scratch, not device time.

```sh
ulimit -c 0
QOREDB_CHECKPOINT_WRITE_FULL=1 QOREDB_CHECKPOINT_WRITE_ENCODING=lossless \
  cargo test --release -p qoredb --locked --offline --lib \
  two_unit::checkpoint::write_study::checkpoint_write_pressure \
  -- --exact --nocapture --test-threads=1
```

## Observed result

All 780 ACKs verified after the writer aborts, including recovery after
removing the candidate's newest checkpoint. The phase sums fit inside
commit service time and every ACK had the expected sync-call counts.

| Pair | Reference ACK p99 | Candidate ACK p99 | Mean candidate minus reference service | Candidate journal + root syncs per ACK | Finding |
|---|---:|---:|---:|---:|---|
| 1 | 20.6 ms | 1,069.5 ms | 5.56 ms | 7.56 ms | Confirmed |
| 2 | 18.7 ms | 1,031.9 ms | 5.41 ms | 7.46 ms | Confirmed |
| 3 | 2,142.3 ms | 2,537.6 ms | −0.99 ms | 14.36 ms | Reference missed its latency budget |

In the two comparable pairs, the candidate spent about **4.60–4.68 ms
on root syncs** and **2.86–2.89 ms on journal syncs** per ACK. Encoding
took 0.15–0.16 ms. The candidate's private catalog commit was cheaper
than the reference's durable catalog commit, so the additional syncs can
exceed the *net* service difference. These same-path timings do not
predict the time saved by removing a barrier.

**Decision: test bounded group publication.** Start by sharing one root
publication across a small group whose payloads and individual deltas are
already durable. Do not ACK any member until the group tip is durable.
Keep admission bounded from the older checkpoint, and prove before/after
publication outcomes, exact retries and recovery after checkpoint loss.
This tests the largest observed publication wait without weakening the
journal or touching the default writer. If its measured gain is not
enough, separate the journal barrier from the root change before choosing
another optimization. The [shared-root contrast](group-publication.md)
reduced service time but did not clear the latency gate; the journal
barrier is the next isolated variable.
