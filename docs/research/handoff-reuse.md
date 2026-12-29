# Reusing analysis across a racing text publication

**Pivot: reuse protected the writer but did not close the moving index.**
The exact-fit arm made position 3 searchable with no second analysis
of position 2. By the time it acquired the writer, the head was **65**.
All four arms met the write checks. None served the final head within
the small examination budget. The offline verdict was `prefix_only`,
not `closed_once`.

[Decision protocol](handoff-reuse-protocol.md) ·
[Build and replay](handoff-reuse-replay.md) ·
[Previous writer-cost test](handoff-cost.md)

## Which work moves?

The [test-only extension](../../crates/engine/src/search/index/online/reuse.rs)
starts with an ordinary prepared prefix. After the racing commit returns,
it reads one more snapshot. It decodes only subsequent whole transactions
within the remaining row and byte budgets, checks the same history links
as the ordinary worker and releases the read transaction before text
analysis. It keeps the original updates. It neither restarts at the old
watermark nor loops until the head stops moving.

Only one local, open database can use the result. A weak reference to
that backend distinguishes two independently restored copies even when
store ID, head and index counters match. The candidate cannot be moved
across a reopen or kept alive as durable authority. Before installation
it checks transaction order, event widths, ordinals and byte accounting.
The existing write transaction checks the prior index state before it
applies the updates. The watermark is the last group applied, **not**
the head of either read snapshot.

The [service fixture](../../crates/engine/src/service/maintenance/handoff_lab/stress/reuse.rs)
counts calls to document analysis on the maintenance thread. This
does not count tokenization on other threads as free: if the index
closes, subsequent synchronous work is part of foreground latency.
The ordinary worker shares the factored frame and history checks, but
does not gain a new policy, wire field or store format.

## The last-read constraint

Let `s` be the last position in the extra snapshot, `p` the last
prepared position and `h` the head observed under the writer. Then
`p ≤ s ≤ h`. Closure on this turn requires **both** equalities. Byte
or row exhaustion can make `p < s`; a publication after the last read
can make `s < h`. Faster installation alone fixes neither. The
[late-publication test](../../crates/engine/src/search/index/online/reuse/tests.rs)
deliberately leaves room for both an early and a late arrival on every
turn. This distinguishes missing the final publication from filling
the batch.

In 32 consecutive turns, the extra read captured the early commit,
then a second commit overtook it. Every installation advanced by two
and remained **one behind**. One quiet turn closed at 66. A reopen
retained that state. The other structural tests exercised 16 versus
17 transactions, an incomplete or absent extension, a second attempt,
stale progress, divergent restores, reordered or truncated groups,
edits, deletes, restores and exact retries.

## Controlled dense documents

All nine structural arms began from the same seed, indexed through 1
with 2 present. Position 3 committed between preparation and selection.
Each large transaction held four documents with 256 distinct buckets
each. The table counts actual document analyses for the turn, excluding
subsequent verification. `Through` is the installed position.

| Decoded bytes for 2 + 3 | Ordinary through / analyses | Whole refresh | Reuse |
|---:|---:|---:|---:|
| 8,388,607 | 2 / 4 | 3 / 12 | 3 / 8 |
| 8,388,608 | 2 / 4 | 3 / 12 | 3 / 8 |
| 8,388,609 | 2 / 4 | 2 / 8 | 2 / 4 |

Reuse did **zero** analyses under the lock. When 3 did not fit, it
kept the original work instead of decoding it again. This matrix tests
correctness only; the [rejected whole refresh](handoff-cost.md) was
not timed again.

## Let arrivals continue during preparation

Each arm scheduled 1,200 writes at 600/s on eight lanes. Time zero was
the return of commit 3, not lock acquisition. The workers were ready
before that commit. One instrumented maintenance turn used the service
writer and real grouped publication without network time. There were
no further online passes. The order below is the execution order.
Times are milliseconds.

| Input | Arm | Original analysis | Commit 3 | Extra stage | Wait for writer | Hold | Head at lock | Through |
|---|---|---:|---:|---:|---:|---:|---:|---:|
| +1 byte | Ordinary | 88.537 | 9.958 | — | <0.001 | 5.236 | 3 | 2 |
| +1 byte | Reuse | 90.378 | 12.180 | 0.016 | 17.975 | 4.029 | 13 | 2 |
| Exact | Reuse | 88.141 | 11.835 | 93.625 | 9.854 | 5.850 | 65 | 3 |
| Exact | Ordinary | 91.144 | 11.534 | — | <0.001 | 5.773 | 3 | 2 |

| Input | Arm | Scheduled → issue p99 | Issue → ACK p99 | Scheduled → ACK p99 | Max ACK gap | ACKs at 2 s | Last ACK after 2 s |
|---|---|---:|---:|---:|---:|---:|---:|
| +1 byte | Ordinary | 0.079 | 6.955 | 7.010 | 7.050 | 1,198 | 1.533 |
| +1 byte | Reuse | 0.455 | 7.239 | 7.294 | 7.399 | 1,199 | 1.821 |
| Exact | Reuse | 0.305 | 7.222 | 7.277 | 8.118 | 1,199 | 1.210 |
| Exact | Ordinary | 0.555 | 7.302 | 7.361 | 8.672 | 1,199 | 1.475 |

Every slot issued by two seconds. All 4,800 writes committed without
failure or rejection. Reuse changed scheduled p99 by +0.285 ms and
−0.084 ms, respectively, within the +10 ms allowance. The racing
commit itself changed by +2.223 and +0.302 ms. Two short pairs on one
host, with a different clock from the earlier test, cannot establish a
speedup or a field limit.

In the exact-fit reuse run, 57 slots had issued and 55 had returned
by the end of staging. At lock acquisition those counts were 63 and 60.
The locked head showed **62** new positions: two were committed but
their ACKs had not yet returned. By installation end, 66 had issued
and 62 had returned. Neither issued nor acknowledged counts alone
identify the head that needed coverage.

The exact-fit reuse arm held eight prepared updates with 2,048 posting
entries; the others held four with 1,024. No analyzed input was discarded
in the timed arms. Reuse RSS before/after staging was 27,426,816 /
21,266,432 bytes over the boundary and 27,426,816 / 27,426,816 bytes
at exact fit. Process high-water RSS was 32,571,392 bytes across the
run, including earlier work. These readings do not isolate allocation
cost or imply free staging.

The eight-examination query at 3 succeeded only in exact-fit reuse.
All four final-head probes at 1,203 explicitly returned `limit` before
drain. Larger budgets yielded exact latest and all-version rankings,
including corpus totals, order, bodies and scores. Every store reopened
and passed ordered feed and full audit checks. Across the nine structural
and four timed arms, 4,839 retries added no positions. Subsequent drain
restored indexed reads; it is not online closure.

## Why not wait?

In exact-fit reuse, staging ended 93.642 ms after the racing ACK. If
publication had been held back that long, the first 13 slots, all due
by 20 ms, would force scheduled p99 to at least **73.642 ms** even with
free installation and ACKs. The matched allowance was 17.361 ms. This
is a conditional bound at the observed staging time, not a measured
pause. At acquisition the 62 new positions already needed at least
four further 16-row batches even if arrivals stopped.

Do not add another last read. Test whether a fixed prefix and an
independently maintained suffix can meet at a known boundary without
a quiet turn. It must account for superseded hits and changed corpus
statistics, not merge two independently ranked lists. Charge suffix
maintenance, visibility, storage, recovery and the entire foreground
clock. This does not solve the large initial backlog.

## Retained pins

| Object | SHA-256 |
|---|---|
| Protocol | `1a54b1aae22976cacceb77d8266c2c9fc57a6d191b508f93985d4030f93aa394` |
| Optimized engine test fixture | `14601c2a312aa77d191cd10e559a1258d5c6452de9fa3de9168c4a3c3252ea5f` |
| Fixture stdout including matrix and counters | `153f4bc27085de66ada8fb40c1d0f4a3e04064bd0c323953e8e4fe632d654d26` |
| Compact trace without LF | `1d52a4b10e59c15c5b84e6ab720c884f706c9d0cba836f23d6fe5637835842e3` |
| Offline verifier | `7a2488c3932e0beb62af265a8e7585500dc85b7d97ec78de0986987aa765ddc3` |
| Review stdout including LF | `ff4a50337c9d358be6d63d39f42ffdc3f767e84a4c2a9d8b8ac656fe429ec874` |
