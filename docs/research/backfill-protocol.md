# Online text catch-up · decision protocol

**Question.** Can an already populated store eliminate text debt during
continued arrivals, without hiding either queued writes or refused
searches? This is a single-node Labs experiment on generated input.
It cannot change the production pin or admit a multi-PB design.

## Before running

The earlier [paired screen](../verification.md#mixed-service-compatibility)
reached about 1,194 writes/s before waiting for the index. The existing
worker schedules the next batch **after** installing this one. Eight
transactions and 25 ms buy at most 320/s even with free work. Changing
only the row limit to 16 cannot sustain 1,200/s. For 16 rows at 1 ms,
the entire batch including preparation and writer contention must take
less than 13.33 ms on average at 1,200/s, or 26.67 ms at 600/s, to
shrink the backlog. A smaller interval buys time at the cost of more
frequent competition with publication. Test the strongest existing
setting before considering a new scheduler.

Restore one checked 4,096-transaction prefix with text coverage through
16 for every arm. Use automatic maintenance with three policies:

1. **Default:** 8 transactions, 25 ms, start behind.
2. **Fast:** 16 transactions, 1 ms, start equally far behind.
3. **Covered:** finish the same prefix offline first, then serve at
   default settings. Charge the offline time separately. This is the
   available write-path control, not a solution for a live backlog.

Keep the binary, cache (512 MiB), group limit (8), inputs and scheduled
arrivals fixed. No engine changes. After a short smoke check, run 24 s
at each of 600 and 1,200 transactions/s, once in each arm order
(default, fast, covered and the reverse). Compare only within a run and
show both orders. No best-of selection or pooled percentiles.

## What counts

* Eight writers own interleaved absolute arrival slots. Measure dispatch
  delay, response time from issue, and latency **from the scheduled
  slot**. Never reset a late slot. Report every ACK outside the horizon,
  maximum ACK gap, actual head, text coverage and combined debt including
  not-yet-admitted work. Continue sending overdue work after the horizon;
  it cannot count as on-time. Charge all residual drain separately.
* While writing, query points plus ranked `all` at a covered historical
  cut and at the current head. Require exact entities, versions, scores,
  order, corpus and counts, or a specific bounded-search refusal on an
  uncovered cut. Count refusals as **unavailable**, not successful
  reads. Never exclude the cost of an attempted scan. Check the same
  query at the fully indexed final cut.
* Check the exact prefix and each arm's completed history against a
  generated feed digest in the order of durable receipts. Reject lost or
  duplicate slots, changed retries, partial answers, failed commits,
  incorrect final watermarks, unexpected errors and unclean shutdown.
  Keep failed trials. Sample memory, maintenance work and writer stalls.
* Require at least 99% of scheduled writes acknowledged by the horizon,
  p99 scheduled-to-ACK at most 100 ms, and evidence of a covered head
  at least one second before the end **with further writes and continued
  coverage**. These are engineering discriminators, not field SLOs.
  Report any search unavailability separately even when debt clears.
  Falling debt alone is insufficient. A rate unsupported by the covered
  control cannot isolate a backfill limitation.

If the fast setting fails, distinguish failure to drain from sacrificing
foreground service. Do not tune on the same trials or weaken the query
contract. If it works, keep that simple control and identify what still
requires a different design. No site or deployment assumptions.
