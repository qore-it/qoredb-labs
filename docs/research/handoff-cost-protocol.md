# Cost falsifier: two transactions at the text byte boundary

**Decision before measurement.** Keep the [live comparison](handoff-live.md)
and its fixture, schedules, results and pins intact. Its largest
16-transaction suffix was guaranteed to fit. That says little about
the work of many short words or a suffix stopped by bytes. This separate
Labs-only test can **reject** a strategy, not establish a field SLO.
No application, product binary option or production store is involved.

## Prediction

The current worker prepares a safe prefix before acquiring the writer.
The test alternative may replace that work once under the writer when
publication overtakes its snapshot. It tests the remaining **row**
count before re-analysis. Two transactions are enough to expose the
gap: if the second would exceed 8 MiB by one decoded byte, the
replacement must stop at the same first transaction, paying to analyze
it again without advancing one additional position. Many short terms
can make this useless work violate the writer budget.

## Correctness matrix first

1. Restore the same fresh, unindexed one-document prefix, append
   position 2, then index only through 1. Otherwise a complete index
   would update synchronously on the second commit. Make positions
   2 and 3 four-put transactions, each
   within the 4 MiB payload cap and each document within 1 MiB.
   Calibrate framing on a separate store. Require the **observed**
   decoded frame sizes to be 4 MiB and 4 MiB plus −1, 0 or +1 byte.
   Do not use input, compressed or allocated file length as a substitute.
2. Use three shapes: long alphanumeric padding, repeated two-character
   tokens covering exactly 256 distinct term buckets per document,
   and the same token density over 257 buckets. Count buckets, not
   distinct strings. The last shape should collapse to one always-checked
   posting per document. A separate once-per-transaction marker probes
   ranking across the two large requests.
3. Freeze the interleaving: prepare at head 2, publish 3, acquire the
   writer, install once. Compare ordinary and replacement paths on
   the same logical input for all nine cases. Verify the watermark,
   rows, bytes and postings, latest and all-version rankings, corpus
   and scores, exact retries, feed order, full audit and reopen. Count
   a search denied by a small work budget as unavailable; never accept
   a partial ranking. Finish any residual index work separately. This
   matrix tests correctness, not timing. Stop on a mismatch.

## Timed falsifier

The first paired challenge is the **256-bucket suffix one byte over**
the boundary. This is the smallest number of transactions that can
expose both the repeat and this byte split. Use the same instrumentation
on both paths, control first. If that pair survives, test the exact-fit
256-bucket case, refresh first. Do not re-run to select favourable tails.

* Use the actual service dispatcher, grouped publisher (up to eight),
  writer lock and durable store, without socket or network time. No
  background retries during the isolated turn. Prepare one transaction
  outside the lock, then commit the second. Keep the intervening write
  separate from preparation and wait. Charge any discarded analysis
  and all replacement work. Hold time includes release of the contenders,
  selection, installation, counter updates and unlocking. Report the
  signalling cost; it is common to both arms, not free.
* Begin 1,200 small writes from eight lanes at that acquisition. Slot
  `i` is due at `floor(i × 1,000,000,000 / 600)` ns. Do not reset the
  clock or skip late arrivals. Account for queueing, every ACK, tail
  after the two-second horizon and the maximum ACK gap from time zero.
  Repeat and reconcile requests after timing; no repeated positions.
  Preserve each arm's raw slots, counters and failure evidence.
* Keep the previous writer limits: at least 99% acknowledged by the
  horizon, no unissued slot at the horizon, scheduled p99, maximum
  ACK gap and writer hold each ≤100 ms. Charge an added p99 above 10 ms
  or more than eight additional outstanding slots against refresh.
  No lost write, changed answer or coverage jump is tolerable. An arm
  with an invalid control cannot establish a comparative win. Complete
  safety checks, stop timing at the first failed pair and keep the
  result. An exact-fit correctness pass is not an exact-fit timing run.

The remaining question, if this fails, is whether paying only for a
bounded **new** suffix is sufficient. Never infer that from this test
or relax the byte, search, recovery or acknowledgement contract.
