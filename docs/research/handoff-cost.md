# One excess byte: a second analysis with no extra coverage

**Pivot.** Reject the test-only whole-batch refresh as a general online
handoff. On the first timed pair it held the writer for **86.84 ms**
instead of **5.21 ms**, adding **66.41 ms** to scheduled write p99.
The allowance was 10 ms. Both arms installed the **same prefix**.
Neither broke the separate 100 ms absolute limits. The
[previous live result](handoff-live.md) still holds for its smaller,
low-vocabulary documents. Neither experiment changes the shipped worker.

[Frozen decision protocol](handoff-cost-protocol.md) ·
[Run and replay](handoff-cost-replay.md) ·
[Fixture](../../crates/engine/src/service/maintenance/handoff_lab/stress.rs) ·
[Independent verifier](../../crates/goals/src/bench_maintenance/cost.rs)

## The boundary is on decoded frames

On each restored copy we indexed through 1 at head 2. The worker
prepared position 2 outside the lock, then a publication advanced the
head to 3. Both positions had four new documents. The two frames cost
4,194,304 and 4,194,304 + (−1, 0 or 1) decoded bytes, including **711 bytes of
framing each** on this seed. The fixture calibrated a separate copy,
then read the actual frame lengths. Replay independently reconstructed
the framing from the store ID and event layout.

The [selection rule](../../crates/engine/src/search/index/online.rs)
checks the **transaction count** before replacing the preparation.
Two transactions pass that check. The replacement's byte check can
still exclude position 3. Refresh means a second analysis, not closure.

| Combined decoded bytes | Control through | Refresh through | Refresh analyzed / installed bytes | Limited search at 3, control / refresh |
|---:|---:|---:|---:|---|
| 8,388,607 | 2 | 3 | 12,582,911 / 8,388,607 | limit / index |
| 8,388,608 | 2 | 3 | 12,582,912 / 8,388,608 | limit / index |
| 8,388,609 | 2 | 2 | 8,388,608 / 4,194,304 | limit / limit |

All three shapes followed the table: 18 correctness cases, six closures,
12 explicit examined-budget refusals. Long tokens added five postings per
transaction. Short words with 256 distinct buckets per document added
1,024. With 257 buckets, each document instead contributed a single
overflow posting, four per transaction. The small query budget allowed
eight examinations, enough even for those eight overflow documents,
but not a nine-event scan. A refusal was not an empty or partial result.

## Timed pair: 256 buckets, one byte over

Eight lanes offered 1,200 writes per arm at 600/s from lock acquisition.
One instrumented turn of the 16-row/1 ms policy used the service
dispatcher, grouped publisher and durable store. No sockets, competing
maintenance turns or concurrent read probes. Each large transaction
contained 1,397,864 words. Times below are milliseconds, not sums of
percentiles. The two arms ran sequentially, control first.

| Measurement | Control | Refresh |
|---|---:|---:|
| First analysis outside lock | 86.241 | 82.186 |
| Intervening commit | 9.010 | 6.386 |
| Wait for lock (ns) | 40 | 61 |
| Wake writers (inside selection) | 0.015 | 0.014 |
| Selection, including replacement if any | 0.016 | 81.055 |
| Installation and counters | 5.192 | 5.786 |
| Whole hold through unlock | 5.210 | 86.843 |
| Slots due / issued before release | 4 / 4 | 53 / 8 |
| Scheduled-to-issue p99 | 0.601 | 59.741 |
| Issue-to-ACK p99 | 6.553 | 7.618 |
| Scheduled-to-ACK p99 | 6.657 | 73.067 |
| Scheduled-to-ACK over 10 ms (count) | 0 | 55 |
| Maximum ACK gap, including first ACK | 7.780 | 89.129 |
| Issued / acknowledged by 2 s | 1,200 / 1,198 | 1,200 / 1,198 |
| Last ACK after horizon | 3.517 | 2.849 |

The refresh discarded 4 MiB of analysis and repeated it under the lock.
The ordinary `writer_us` counter recorded only **5,785 µs** in that arm:
it measures installation, not replacement. At release, 45 due slots
had not even issued. Measuring only issued requests would hide the cost.
The 55 slow writes are descriptive; the gate compares the two p99s.
Both limited queries at cut 3 were refused. The worker remained at 2
with 1,025 postings before the separate drain; no further background
passes were scheduled in this test.

All 2,400 live writes committed, without rejection or failure. Each
timed store reached 1,203 transactions, 1,209 events and 9,615,993
logical payload bytes. Across all 20 stores the fixture reopened,
audited every page, matched ordered versions to the generated requests
and replayed **2,460** requests without adding positions. With adequate
budgets, latest and all-version results agreed with forced scans and
the expected corpus, scores, order and full hits. Drain restored indexed
answers; it earns no credit for earlier coverage.

## What the failed pair rules out

The verifier returned `refuted` for `added_p99`. Stop here: **no timed
exact-fit pair**. Correctness clocks are not additional timing trials.
This is a generated single-host counterexample, not a worst-case latency
estimate or a production limit.

For this control, scheduled p99 could be at most 16.657 ms. At rank
1,188 of 1,200 only 12 writes can exceed that time. The first 13 slots
are due by 20 ms. If none can complete until after **36.657 ms**, the
comparison must fail even with free service thereafter. Selection plus
installation alone took 86.841 ms. At least **50.184 ms** would have
to leave that path. This is a necessary bound, not an achievable target.

Skipping the futile refresh can remove up to the selection time but
cannot fit the excluded transaction. Analyzing only new work under the
lock still admits a dense 4 MiB frame. Test whether analysis can instead
be prepared outside publication and reused only for a verified,
contiguous suffix that fits. Charge preparation, memory, stale work and
delay to the caller. Initial search availability remains a separate gap.

## Retained evidence

| Object | SHA-256 |
|---|---|
| Decision protocol | `76d64c6341e5b0214076d4cd147f86697689597dc037a6821a04dd90882312a6` |
| Optimized engine test fixture | `6b0c027e44263c3e232dbe86e635aea29da162b6d5e4fb264e61c839d4b76e3b` |
| Fixture stdout including counters | `5479a596369e5c438ec033e39cefc93d9585440fc659d6d5560be14c403a68ab` |
| Compact trace, no LF | `0b847f328de4c3b536d7be3d8aaf8df7caed3d0ae429ca890f8b29f7192b6ddf` |
| Offline reviewer | `b45d2391e07a5b122aa38c9c2933f9be112a4ccdca97a8e570c78c5faf4d481e` |
| Review stdout including LF | `e10c845fcf5a44510dc651b99c71870e9d9a1d1052eb8ac6732fe694fee66f61` |
