# Falsifier: can one new write prevent text catch-up?

The [fixed-rate test](backfill-protocol.md) found small positive final
lags even when 600 scheduled writes/s were sustainable. That observation
does not identify the cause. Before another timing trial, separate
throughput from the protocol needed to switch to indexed writes.

The existing worker [prepares](../../crates/engine/src/search/index/online.rs)
an immutable prefix before acquiring the publication lock. A commit
[maintains text](../../crates/engine/src/search/index.rs) only when the
index already covers its immediate predecessor. Predict that a single
intervening commit on every pass leaves the current algorithm one behind
indefinitely, even with spare row and byte budget.

Use a real disposable store and a deterministic interleaving, not a
thread race. Start one transaction behind. Commit one new transaction
between preparation and installation on 32 consecutive passes. Require
the preceding cut to be indexed and the current cut to fall back to the
same exact scan after **each** installation. Then give the worker a
quiet pass. Check subsequent indexed publication and reopen.

Compare a **test-only** alternative: if the remaining suffix fits the
row cap and the prepared snapshot was overtaken, replace it once from
the current head under exclusive writer access. Use the same bounded
reader; never advance past the last actually analyzed transaction.
Test the 16- and 17-row boundary, a byte-limited suffix and a stale
preparation after independent index progress. A retry may not add a
position. Require agreement with forced scans before and after closure.

This changes who pays: the original analysis may be discarded, and
one bounded analysis now delays other writers. No repeated work inside
the lock until a moving target is met. Stop if coverage can jump,
search changes, or closure needs unbounded work. A structural success
does not measure the cost of holding the writer, solve the early search
gap, or justify changing the shipped worker.
