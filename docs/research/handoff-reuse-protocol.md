# Can we extend a prepared text prefix without stalling publication?

**Freeze before running.** DB3/VF1, local G01/G02/G07/G09 falsifier.
Generated histories only. No operator option, product change, qualification
or new source selection. Preserve both earlier v1 evidence formats.

## Difference and ceiling

The ordinary 16-row/1 ms worker installs a verified prefix. Replacing
that prefix once under the writer [closed a moving gap](handoff-live.md)
on small documents, but on the [dense split](handoff-cost.md) spent
81.055 ms selecting the same work again. At least 50.184 ms had to
leave the exclusive path for that paired tail to be possible. Retain
that failed control; do not repeat the timed refresh for a better answer.

Test a different placement of work: keep the original analyzed groups,
then, **after** the racing commit returns, use at most one further
immutable snapshot to analyze only the next whole transactions that
fit the residual budget. Do not hold the writer, block admission on
preparation, or chase another snapshot. A disposable object scoped to
one open backend can be lost without changing authority. A persisted
store ID alone is not enough: two restored copies can diverge.

This removes re-analysis but retains decoding, term construction, RAM
and eventual posting writes. Even free validation cannot append a byte
over the cap. With an exact fit, one further publication during staging
also makes closure impossible on that turn. The prediction is safe
progress at lower writer cost, **not** guaranteed online closure.

## Structural tests first

* Start indexed through 1 at head 2. Prepare 2, commit 3, then compare
  ordinary, whole refresh and reuse at exactly 8 MiB across the two
  frames and one byte either side. Use the dense 256-bucket shape,
  four puts per transaction. Require closure only where it fits and
  the chosen work reaches the locked head. Count analyses, not just
  installed rows. No repeated analysis in reuse or under its writer.
* Exercise the 16/17 transaction boundary, an absent extension, further
  overtaking, changed prior progress, different open handles including
  divergent restorations, and superseding versions. Accept no gaps or
  duplicate groups. Require exact ranks against scans on covered and
  uncovered cuts. An explicit work limit is not a partial result.
* Try one late publication after the last read on every turn, even
  with abundant capacity. Stop on a wrong result, non-atomic progress,
  silent adoption of stale work, unbounded retry or changed authority.

## Contended test

Keep the same verified seed, document generator and 512 MiB cache.
Use the [cost schedule](handoff-cost-protocol.md) of 1,200 one-KiB
offers on eight lanes at 600/s over two seconds. **Change time zero**
to the return of commit 3, before any extension, not acquisition of the
writer. Start all clocks then, including slot zero. Retain the racing
commit's own latency. Never delay or reset offers to let maintenance
win. The earlier clock is why this is a new comparison, not a pooled
sample with the previous pair.

1. One byte over: ordinary first, reuse second.
2. Only if the first pair passes the writer checks, exact fit: reuse
   first, ordinary second. Do not repeat for ordering or noise.

Use one background turn per arm with the real grouped foreground
publisher. Save every slot and receipt, time to signal, original and
extra preparation, lock acquisition offset, wait, selection, installation
and whole hold. Record decoded work, live update and posting counts,
process RSS before and after staging, and cumulative high-water RSS.
Those are not an allocation profile. Limit the experiment process to
8 GiB observed peak. No stage may retain more than 16 transactions or
8 MiB of decoded input. Reconcile feed, audit, retries, limited and
full search, and reopen. Record the watermark before any separate drain.

Require ≥99% ACKs, no unissued slots at two seconds, scheduled p99,
maximum ACK gap from time zero, intervening commit and hold each
≤100 ms. No more than 10 ms added scheduled p99 or intervening latency,
or eight additional outstanding slots. Keep every failure. Stop after
the first failed pair. A valid writer comparison is **not** a handoff:
require the exact-fit reuse arm to cover the locked head and subsequent
writes before claiming even one live closure. Report separately whether
cut 3 was served. No initial-availability claim follows.
