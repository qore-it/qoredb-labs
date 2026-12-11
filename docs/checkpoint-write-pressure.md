# Checkpoint write-pressure contrast

**Decision:** does the bounded-replay prototype keep up with a small
sustained write stream, or do journal writes or checkpoint rotation need
to change first? Don't increase payload to answer that question.

## Frozen test

- Clone one closed two-unit catalog with 1,024 cold empty-payload
  transactions. Compare the existing two-unit writer with the opt-in
  checkpoint writer in release, on the same scratch filesystem with a
  1 MiB cache and immediate two-phase durability. Start the checkpoint
  arm with two valid generations. Use three paired runs, ordered
  reference/candidate, candidate/reference, reference/candidate.
- Offer 130 identical transactions per arm, one every 8 ms. Each updates
  a pair of keys on different units, carrying 256 payload bytes in total.
  Queue a late offer at its original due time; never erase lateness by
  moving the schedule. Rotate every four acknowledgements in the
  candidate. Neither roll into a ninth unrecoverable decision nor
  suppress an admission refusal.
- Record every offer, start, admission result and ACK. Separate commit
  duration from offer-to-ACK latency, and record rotation intervals and
  offers due during those intervals. Count encoded journal bytes and bytes
  materialized as checkpoints. Those are logical write-path bytes, not
  device bytes. Preparation, retained root accounting and post-run
  verification are not part of the timed commit operation.
- Crash each writer after the observed ACKs, then remove the newest
  checkpoint in the candidate. Check the retained feed against the exact
  accepted requests and retry every receipt. The candidates must recover
  from the older generation within the same eight-record cap. No loss,
  extra commit, replayed write or incorrect historical cut is admissible.

## Decision rule

Use these engineering screens, not production SLOs:

- The reference must ACK all offers and have offer-to-ACK p99 at most
  40 ms for a pair to support a latency comparison. The candidate in
  such a pair must ACK every offer, with p99 at most 40 ms and at most
  2× the paired reference. Use nearest-rank percentiles. Retain refusals
  separately; a run that does less work cannot win on latency.
- The candidate's mean encoded journal bytes per ACK must be at most
  64 KiB. Rotation p95 must be at most 16 ms, and at most a quarter of
  offers may fall inside a rotation. Both work screens include all
  correctness-admitted pairs.
- Move to a small multi-unit test only if all three pairs meet the gates.
  A journal miss in at least two pairs selects a smaller decision record;
  a rotation miss in at least two selects an incremental checkpoint test.
  Report both if both miss. If admission or latency fails without a
  repeatable component miss, isolate the limiting phase before choosing
  a layout change. If the reference itself misses its budget, don't
  attribute that pair's latency to the prototype.

Stop after this contrast. No extra payload or default change follows from
these small synthetic cells. The screen does not qualify a production
write rate or a catalog much larger than this fixture.

## Reproduce

```sh
ulimit -c 0
QOREDB_CHECKPOINT_WRITE_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::checkpoint::write_study::checkpoint_write_pressure \
  -- --exact --nocapture
```

The ordinary test uses one pair, eight cold transactions and ten offers
to check the protocol and fallback instead of interpreting timing.

## Observed result

All six arms acknowledged all 130 offers, with no admission refusals.
After the writer aborts and removal of each candidate's newest checkpoint,
all **780 receipts** and their feed entries verified. Each candidate
replayed six decisions from its older generation; the recovered head was
1,154 in both arms.

| Pair | Reference ACK p99 | Candidate ACK p99 | Candidate rotation p95 | Offers due in rotations | Latency comparable |
|---|---:|---:|---:|---:|---|
| 1 | 15.9 ms | 1,041.7 ms | 11.8 ms | 21 | Yes |
| 2 | 17.5 ms | 1,048.1 ms | 11.9 ms | 24 | Yes |
| 3 | 223.7 ms | 1,044.6 ms | 11.9 ms | 22 | No; reference missed its budget |

The candidate wrote **76,040 journal bytes per ACK** on average in all
three pairs, above the 64 KiB budget. Rotation passed both screens. Each
candidate materialized 45,219,840 checkpoint bytes across 32 rotations.
That is file length written by the prototype, not a device-write count.

The two admissible latency pairs missed by building a queue. Candidate
commit service alone took 1.716–1.726 s across the three arms, against
1.032 s from first to last scheduled offer. Rotation added another
0.358–0.362 s. Rotation consumed time, but removing those pauses alone
from the observed trace would not make the writer keep up. This does not
isolate journal bytes as the sole cause of slow commits.

**Decision: test a smaller durable decision record.** The journal screen
missed in all three pairs and the rotation screen did not. Keep the same
ACK contract, oldest-generation replay cap and fallback oracle. Remeasure
queueing after the change; shrinking bytes is not proof that commit
latency will pass. No multi-unit throughput run or default change is
supported by this result.

The [lossless comparison](redo-compaction.md#timed-result) subsequently
met the byte budget without resolving the latency miss. It selects phase
attribution, not another encoding change.
