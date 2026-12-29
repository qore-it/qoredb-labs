# Populated stores: the index and the client can have different backlogs

**Decision: do not recommend a smaller timer as the solution.** At 600
scheduled transactions/s, larger, more frequent batches nearly emptied
the text backlog but never showed a full second of covered service
during arrivals. At 1,200/s the same setting left thousands of writes
outside the database. Even an already covered store missed the write
test at that rate. These are short synthetic tests, not a field limit.

[Predeclared comparison](backfill-protocol.md) · [Run and replay](backfill-replay.md)
· [Deterministic handoff experiment](backfill-handoff.md)

## One offered schedule, three ways to serve it

Each comparison restored one partially indexed 204,800,000-byte prefix
three times. Eight writer lanes kept their fixed arrival slots for
24 seconds. Two more clients issued independent point and ranked reads.
The default used 8 rows and a 25 ms delay. Fast used the supported
maximum 16 rows and minimum 1 ms. Covered completed the remaining
4,080 positions offline before serving. That took 1.11–1.24 s, outside
the timed arrivals, and is not an online solution.

F runs default → fast → covered. R reverses that order. "Debt" is
`head − through` at the last **in-window** sample, not the result
after shutting off arrivals. "Unacked" counts all scheduled writes not
acknowledged by 24 s, including work waiting for a client. The two
columns use different observation times; do not add them. "Current"
counts exact ranked answers out of 48; all remaining calls were
explicit decoded-byte limit refusals, not successful zero-hit answers.

| Rate | Arm | Debt | Unacked | Issue→ACK p99 ms | Scheduled→ACK p99 ms | Current | Peak RSS MB |
|---:|---|---:|---:|---:|---:|---:|---:|
| 600 F | Default | 13,695 | 3 | 19.666 | 24.203 | 0 | 910 |
| 600 F | Fast | 54 | 4 | 14.098 | 15.008 | 6 | 696 |
| 600 F | Covered | 0 | 5 | 12.484 | 12.959 | 48 | 585 |
| 600 R | Default | 14,202 | 3 | 11.984 | 12.281 | 0 | 937 |
| 600 R | Fast | 10 | 5 | 13.764 | 14.050 | 7 | 690 |
| 600 R | Covered | 0 | 4 | 10.443 | 10.591 | 48 | 586 |
| 1,200 F | Default | 26,700 | 6 | 12.466 | 43.155 | 0 | 1,066 |
| 1,200 F | Fast | 8 | 7,144 | 12.266 | 8,863.269 | 11 | 774 |
| 1,200 F | Covered | 0 | 1,578 | 12.394 | 1,407.217 | 48 | 566 |
| 1,200 R | Default | 26,632 | 15 | 12.517 | 17.409 | 0 | 1,068 |
| 1,200 R | Fast | 16 | 5,300 | 11.270 | 6,152.306 | 13 | 775 |
| 1,200 R | Covered | 0 | 784 | 13.359 | 678.995 | 48 | 565 |

* All six 600/s write streams met the 99% by horizon and 100 ms p99
  engineering checks. Only the two covered controls also served every
  scheduled read with confirmed coverage. Default already has an ideal
  ceiling of 320/s before doing any work.
* At 1,200/s the default kept up with writes only by letting the backlog
  grow. In the fast runs, **7,136 and 5,294** slots had not even been
  issued at the horizon. The last ACKs arrived at 33.00 and 30.25 s.
  The longest inter-ACK gaps were only 27.918 and 27.468 ms. Regular
  progress and short service calls can conceal a growing client queue.
  Because the covered control also fell behind, do not attribute the
  entire gap to background maintenance.
* On the first observation at or after the horizon, fast was still
  4 transactions behind at 600/s and 8 behind at 1,200/s in both
  orders. First observed full coverage came at about 24.25 s at 600/s
  and 33.20 / 30.50 s at 1,200/s. A tiny drain **after joining all
  clients** is not evidence that the index caught up under load.
  Default took 76–83 s at 600/s and about 126 s at 1,200/s from time
  zero through observed coverage.
* A current search pins a head, not a moving target. An index can reach
  that pin before search even if a later head is still uncovered. All
  576 historical searches and 5,760 points succeeded; 347 of 576
  current searches were refused. All 259,200 scheduled writes eventually
  committed. The 96 retries added no positions. Every final main history
  matched the regenerated ordered feed, including predecessor links.

## What keeps the last few transactions behind?

The timing traces do not show lock acquisition or the instant each
search picked its access path. A separate
[test-only interleaving](../../crates/engine/src/service/maintenance/tests/handoff.rs)
does establish one sufficient cause. Between each preparation and
installation, publish just one new write. For 32 passes the normal
worker installed every prepared transaction, yet the current head
remained exactly one ahead. The previous cut used the index; the head
required a scan. A quiet pass closed the gap.

With exclusive writer access, replace an overtaken final batch **once**
if the whole suffix is short enough. The counterfactual closed a
one-position backlog plus 1, 8 or 15 intervening transactions. With 16
intervening transactions the 17-record suffix was too large. The test
preserved the safe prefix, as it also did when the bytes did not fit.
A stale batch could not supersede concurrent index progress. The tests
checked historical and current rankings against forced scans, subsequent
publication and reopening. There is **no change to the serving path**.

The next useful test is to price that last bounded refresh under actual
writer contention against 16/1, not to shorten the delay again. It
would move analysis under the writer lock and could increase tail
latency. It cannot make uncovered early searches available by itself.
Require a separate decision about availability while the prefix is
still too large, and keep the exact query, retry and audit checks.

## Evidence and limitations

The order of runs was 600 F, 1,200 R, 1,200 F, 600 R. This is one
Linux host, two orders, artificial data and one selective search term.
No other benchmark ran concurrently. This is not an isolated device,
statistical confidence interval, 24-hour soak, recovery proof, product
qualification or a comparison to a production binary.

The [standalone replay](backfill-replay.md#check-the-retained-evidence-without-running-the-store)
was added after capture. It also checks the first post-horizon sample
and gaps over the final second. That supplementary test did not create
any new pass. Refusals remain visible even if coverage later recovers.
The subsequent test build replaced the local replay executable with
different bytes. Both replay binaries returned identical JSON for all
four pinned reports. The measured product and runner were held fixed.

| Artifact | SHA-256 |
|---|---|
| Protocol | `e958f4baaf519fa796f9d340cbda046ca23adf94c849c9a49b5c5c798f2fdfff` |
| Labs `qoredb` | `ffb992201926f38df8165cf08470dbc96f4fa3a1b96fbf66a1f75fea6d0f3661` |
| Capture runner | `54bf4f32f816f3e13c365e7fc41e469399bdf2ef17464f59a85d3bf3b03d3a70` |
| Replay runner | `d2be78cf762ceb960a384a4aeca6891db9629b2cdcc545eb8e04d5fa984deaab` |
| Post-test replay runner | `c214e00d2a7c7d896290f01632822ed32ea7269637a3766fc46c25ba25209f89` |
| 600 F report | `52d5c784b79aa5d0367867d732ea8110d93b7b0a04c6163cb874eacc3a65bc46` |
| 600 R report | `fd29919698941fb0199ccab044a5a8ffba3576fd2f8088e0c1e28af2b745adbf` |
| 1,200 F report | `fb331b907842b20de7b7c0fc183aaf39e3b18f67c9e1a006f8766df50c152a26` |
| 1,200 R report | `1b5c01bccf5036bafee696b307c10f6e93345cc32fd6bf5db2d6a83a14528b7b` |
