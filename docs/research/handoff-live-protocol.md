# Live text handoff · decision protocol

Freeze before the first timing run. This is a **Labs-only** generated
comparison, not an operating recommendation, source proposal, release
test or change to the shipped worker.

## Distinguishing prediction

The [populated-store screen](backfill.md) established a sustainable
600 scheduled writes/s control, but even a 16-row worker with a 1 ms
delay remained just behind. A [controlled interleaving](backfill-handoff.md)
showed how publication can overtake a prepared batch. Do not tune the
timer. Compare the existing worker to the same worker allowed **one**
replacement analysis per overtaken final batch under the publication
lock. The candidate buys an up-to-date snapshot by charging discarded
analysis and delaying other writers. Predict earlier sustained coverage
and fewer unavailable current searches. Refute the need for the change
if the control already achieves the same service.

Both arms use the same instrumented release-mode engine test binary
running the real Unix service, with the same instrumentation. Use the
ordinary Labs CLI to initialize, restore, and independently audit the
stores. No test switch in that CLI. Hold 8 writers, 2 readers, 512 MiB
cache, group size 8, automatic maintenance, 16 rows, 8 MiB and a 1 ms
post-install delay fixed. Restore the same 4,096-transaction prefix
indexed through 16 in both arms, and keep the previous
[input, oracle and recovery checks](backfill-protocol.md).

## Held-out load

Use two new schedules, each exactly 600 arrivals/s for 32 s. For live
slot `i` (zero based), let `s = floor(i/600)` and `j = i mod 600`.
Times below are microseconds after `s × 1,000,000`.

* **Wave:** `floor(j × 500,000 / 400)` for `j < 400`; otherwise
  `500,000 + floor((j−400) × 500,000 / 200)`. The offered rate alternates
  between 800 and 400 per second without a quiet phase.
* **Pairs:** `floor(floor(j/2) × 1,000,000 / 300)`. Two distinct
  clients become due together; never reset a late slot.

Only a separate four-second run checks the harness. Run wave
control-first, pairs refresh-first, pairs control-first, wave
refresh-first. Run arms sequentially; retain failures. Do not tune on
these schedules, pool percentiles, or repeat a disappointing result.

## What to count

* Preserve all slots, both latency clocks, initial and final debt,
  pending dispatch, late ACKs, memory, complete indexed answers and
  all explicit refusals. Measure rank probes at cut 16 and fresh pins,
  two per second each. Report each current refusal as unavailable. A
  later successful pinned query does not repair an earlier refusal.
* Measure each text batch's original analysis, rows, decoded bytes,
  wait for the writer, **whole hold** including replacement, and actual
  installed work. Account for discarded analysis even if the replacement
  cannot close the gap. Reject missing, repeated or unexplained progress.
  Require no stale adoption, no re-entrant refresh and no batch beyond
  either cap. A valid shorter prefix cannot be marked complete.
* Require ≥99% of writes ACKed by the horizon, scheduled-to-ACK p99
  ≤100 ms, no unissued work at the horizon, no ACK gap >100 ms and
  no maintenance hold >100 ms. Require a zero-debt suffix first
  observed at least one second before the horizon with subsequent
  writes, zero debt in the first post-horizon observation and no
  final-second sample gap over 500 ms. No credit for post-load drain.
* Compare each pair separately. A useful handoff must be exercised
  under load, meet all bounds, keep the historical probes and points
  available, and reduce current refusals relative to control. Reject
  a scheduled p99 increase of more than 10 ms or an increase of more
  than eight outstanding writes at the horizon. Report smaller costs
  too. If either arm cannot sustain the offered load, do not claim
  an isolated speedup. These are experiment criteria, not field SLOs.
* Keep a separate verdict for uninterrupted service: **zero** refused
  or late reads. A useful handoff can still fail this test. No result
  establishes availability through a large initial backlog or at 1,200/s.
