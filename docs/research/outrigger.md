# Outrigger: copy ahead by one sync interval

**The copy finished within 60 seconds in all four Overlap trials.
The caller queue exceeded eight in all four.** Three of those
queues grew too large without a single 128 ms gap between replies.
Keep the bounded receiver as a control, not an operating claim.

[Protocol](outrigger-protocol.md) · [Replay and pins](outrigger-replay.md)
· [Finding](../findings/outrigger.json)

## What changed

[Lookout](lookout.md) spent 8.24–14.44 s waiting for 400 periodic
receiver syncs. [Crosswind](crosswind.md) found foreground stalls
during an end-only sync and outside it. This test moves **only**
the periodic wait. The ordinary source, independently retained
[Basin selection](basin.md), archive worker, separate auditor
and checked two-layer generation switch remain in every arm.
There is no planned service pause. All start from an already
protected base; this does not enroll an existing live writer.

* **Deferred (D)** holds the unpaced restore until after the
  foreground finishes. It is the no-competing-copy diagnostic.
* **End (E)** runs a checked 512 MiB/s copy from the first offer,
  with only the normal final sync. **Serial (S)** adds a blocking
  data sync at each complete 64 MiB boundary.
* **Overlap (O)** submits the same data sync to a single
  [worker](../../crates/engine/src/backup/io/progress/worker.rs)
  with a duplicate handle to the private staging file. The copy
  may continue for one more interval. Before submitting another
  request or passing that next boundary it collects the prior
  result. Only the requested prefix receives credit, even if
  the filesystem happened to flush later writes too.

The peak submitted but unconfirmed span is therefore at most
128 MiB, not a measurement of dirty RAM or of device writeback.
The worker has no separate payload buffer. At EOF, collect any
last result and join the worker **before** final `sync_all`.
Keep checksum, inspection, no-replace publication, parent sync
and manifest on the clock. On an early read or write failure
the worker is also joined before cleanup. A failed step or lost
worker prevents publication. The tests exercise a held first
sync, real writes while it is outstanding, short input chunks,
exact boundaries, partial tails, copy and sync errors, worker
loss and failure in the final drain.

## All 16 observations

One new Scan history held **100,000,000,000 logical application
bytes**, 25,000 transactions and 100,000 events. Three of four
generated fields are repetitive. The frames occupied 25,481,814,835 B
and the backup payload 26,844,598,272 B. These are not independent
datasets or a capacity ratio. Each fresh writer verified
99,744,000,000 logical bytes in 3,117 pages before the clock
(148.28–158.62 s). This preparation is separate, not free.

The fixed window is 4,096 offers at 16 ms intervals, or 65.536 s.
The target for completed archive folds is 4,094. The early copy
minimum is 3,072 MiB by 8.192 s. For concurrent arms `Copy` is
elapsed from the **first due offer** through the checked replacement
manifest. Deferred copies cannot earn a concurrent pass. `p99`
includes waiting and pair formation, not just issued service.

| Arm | Copy policy | Extra writer | Early MiB | Copy (s) | Timely replies | Folds | Max callers | p99 (ms) | Joint / reserve |
|---:|---|---|---:|---:|---:|---:|---:|---:|---|
| 0 | D | Off | 0 | — | 4,096 | 4,094 | 12 | 39.5 | Control |
| 1 | E | Off | 4,042 | 60.333 | 4,096 | 4,094 | 31 | 408.7 | No / no |
| 2 | O | Off | 3,180 | 57.371 | 4,096 | 4,094 | 114 | 1,770.0 | Yes / no |
| 3 | S | Off | 3,046 | 60.202 | 4,096 | 4,094 | 6 | 67.9 | No / no |
| 4 | S | On | 2,752 | 62.220 | 4,095 | 4,094 | 110 | 1,679.2 | No / no |
| 5 | O | On | 3,319 | 54.583 | 4,095 | 4,094 | 165 | 2,491.5 | No / no |
| 6 | E | On | 3,510 | 70.445 | 3,933 | 3,932 | 172 | 2,696.6 | No / no |
| 7 | D | On | 0 | — | 4,096 | 4,094 | 27 | 358.7 | Control |
| 8 | D | On | 0 | — | 4,096 | 4,094 | 2 | 27.2 | Control |
| 9 | E | On | 4,061 | 55.355 | 3,829 | 3,828 | 320 | 5,090.3 | No / no |
| 10 | O | On | 3,323 | 55.009 | 4,096 | 4,094 | 236 | 3,627.1 | Yes / no |
| 11 | S | On | 2,800 | 63.599 | 3,912 | 3,911 | 213 | 3,333.9 | No / no |
| 12 | S | Off | 3,826 | 61.417 | 4,096 | 4,094 | 23 | 342.4 | No / no |
| 13 | O | Off | 3,644 | 52.722 | 4,096 | 4,094 | 18 | 248.0 | Yes / no |
| 14 | E | Off | 4,076 | 55.715 | 3,871 | 3,869 | 384 | 6,006.3 | No / no |
| 15 | D | Off | 0 | — | 4,096 | 4,094 | 10 | 51.8 | Control |

The four deferred copy calls themselves took 22.793, 21.601,
20.122 and 19.489 s. Only arms 2, 10 and 13 met the combined
reply, fold, transfer and switching requirements. In arm 5 one
reply was in flight at the deadline; the last reply arrived
7.077 ms late. There were no waits for archive capacity. The
maximum unmerged count was six across all arms and four for O.

## Where did the wait go?

Each row below compares O with the other receivers in its block.
The sum of the worker sync intervals is **concurrent**; don't add
it to the copy time or equate it to time saved. The explicit wait
includes the last drain. Completed writes strictly inside each
worker call show overlap, not independent storage throughput.

| O arm | Serial minus O (s) | Worker sync total (s) | Explicit wait / last drain (ms) | MiB written during sync | Final sync E / O (ms) |
|---:|---:|---:|---:|---:|---:|
| 2 | 2.831 | 9.658 | 49.86 / 49.57 | 2,433.004 | 238.54 / 10.15 |
| 5 | 7.637 | 9.601 | 29.99 / 29.72 | 3,643.004 | 1,336.20 / 26.19 |
| 10 | 8.590 | 11.677 | 139.44 / 50.81 | 4,426.004 | 2,765.37 / 10.14 |
| 13 | 8.696 | 10.582 | 3.78 / 3.53 | 4,621.004 | 3,815.48 / 2.90 |

All 400 worker calls per O run overlapped a later write. The peak
was exactly 134,217,728 B in each, compared with 67,108,864 B
for Serial. This is a bound on submitted bytes without observed
completion. The [flow check](../../crates/engine/tests/breakwater/overlap.rs)
reconstructed it from ordered results and individual write times.
It also checked the original progress bins and that all steps and
result waits ended before the normal final sync.

End had 28, 4, 11 and 12 source calls lasting at least 128 ms
in order. Overlap had **zero** in each arm, but one call in 10
lasted 122.30 ms. The worker itself had a 216.96 ms sync there.
The elapsed source, worker and copy intervals cannot identify
the kernel or device cause. The corresponding raw p99 did not
always improve: O was worse than S in three of four blocks.

## Why the caller limit still failed

Post-run diagnostic, not a new gate: at the last offer exhibiting
peak queue length, find the group containing the oldest unanswered
offer `f`. Walk backward through adjacent groups to the last one
whose members were not yet all due when the preceding group finished.
Let `t` be the due time of its last member. To keep at most eight
callers, the group containing `f` must respond by arrival `f + 8`,
at `(f + 7) × 16 ms` from the epoch. Even with zero scheduler gaps,
the sum of the measured, nonoverlapping group services from `t`
through that group has to fit. Count each group exactly once.

| O arm | Peak at offer | First → oldest offer | Groups | Time available (s) | Active work (s) | Excess (s) | Longest reply gap (ms) |
|---:|---:|---|---:|---:|---:|---:|---:|
| 2 | 623 | 214 → 510 | 186 | 4.848 | 6.535 | 1.687 | 98.41 |
| 5 | 1,493 | 3 → 1,329 | 830 | 21.328 | 23.828 | 2.500 | 120.35 |
| 10 | 1,196 | 3 → 961 | 600 | 15.440 | 19.075 | 3.635 | 173.05 |
| 13 | 218 | 9 → 201 | 121 | 3.184 | 3.327 | 0.143 | 70.16 |

All four peaks happened well before the last sync. In three runs
no single reply gap reached 128 ms. The whole-window active service
budget also looked adequate (39.96–47.24 s for O against 58.9824 s).
Neither check bounds short periods of overload. In arm 2, at
unchanged arrivals and group boundaries, even perfect scheduling
would need **25.8% less active work** in the identified interval.
These are conditional bounds, not a prediction for a redesigned
writer or a proof of causation.

## Host coverage and limits

The extra writer worked only in the original foreground window,
not during the subsequent reconstruction. It completed 61,101
credited 256 KiB overwrites and syncs across eight on arms. Every
on arm passed delivery, including at least 587 completions per
8.192 s interval. No off arm launched a competitor. The following
are measurements during offers, not observations of named processes.

| Arm | Extra syncs | CPU / device busy (%) | I/O full pressure (%) | Peak dirty / writeback (MiB) | Writer scheduling wait (ms) |
|---:|---:|---:|---:|---:|---:|
| 0 | 0 | 0.5 / 80.4 | 16.21 | 361 / 234 | 92.1 |
| 1 | 0 | 0.6 / 85.8 | 26.12 | 549 / 561 | 340.7 |
| 2 | 0 | 0.9 / 76.7 | 13.80 | 67 / 64 | 247.3 |
| 3 | 0 | 0.6 / 68.8 | 11.55 | 64 / 65 | 82.3 |
| 4 | 7,659 | 0.7 / 75.8 | 17.99 | 96 / 66 | 210.0 |
| 5 | 7,713 | 0.5 / 79.3 | 20.77 | 65 / 65 | 148.8 |
| 6 | 7,178 | 1.3 / 77.4 | 19.89 | 6,239 / 4,214 | 194.0 |
| 7 | 8,187 | 0.4 / 95.5 | 26.46 | 64 / 3 | 106.3 |
| 8 | 8,192 | 0.2 / 50.7 | 8.99 | 13 / 4 | 31.7 |
| 9 | 7,228 | 0.9 / 77.0 | 21.88 | 5,447 / 5,308 | 173.6 |
| 10 | 7,456 | 2.0 / 79.4 | 16.81 | 665 / 161 | 349.7 |
| 11 | 7,488 | 2.3 / 80.9 | 14.96 | 736 / 205 | 456.5 |
| 12 | 0 | 0.9 / 74.4 | 12.55 | 273 / 65 | 160.5 |
| 13 | 0 | 0.9 / 69.6 | 10.95 | 196 / 65 | 301.7 |
| 14 | 0 | 2.6 / 73.8 | 11.24 | 6,710 / 3,814 | 167.1 |
| 15 | 0 | 1.3 / 78.7 | 14.02 | 454 / 129 | 118.2 |

All E, O and S cells had low measured entry and valid counters.
Two D controls prevent a complete host claim. Arm 7 began with
72.6% device busy and about 20.8% full I/O pressure even after
the 30 s observation budget. Arm 15 had a valid low entry and
offer interval, but the device write-time counter decreased
between 83.007 and 83.057 s during its deferred transfer. We
withheld that entire row's host admission, not its raw timings.
No counter correction, selective rerun or pooling. Dirty and
writeback peaks are samples of all host activity. They do not
measure the receiver's unconfirmed span.

O finished before S in four raw comparisons. Only the two off
pairs met foreground and verification conditions on both sides.
End's final sync was longer in all four blocks, but three of
those End rows missed foreground or audit limits. The full
prediction is **not established**. These results do not identify
the cause of any earlier failure.

## Recovery and decision

All 16 writers were removed after switching. Recovery also lost
the original first index, replayed the two outstanding records,
installed 6,935 prefix and 6,933 suffix rows and checked the
changed feed, original decisions and retries, consumer checkpoint
and pending token. The live audit finished all acknowledged work
by the deadline in every arm. That did not hide the 61, 100, 69
and 84 scheduled commits still outstanding in 6, 9, 11 and 14.
Peak live audit lag was 65 including initial debt, and the oldest
unchecked transaction was under 548 ms.

The independent audit checked all ledgers and regenerated every
event on arm 5, the first loaded O selected before timing:
**26,536 transactions, 103,072 events, 100,000,849,208 logical B**.
The consumer had acknowledged through 26,535 and was owed 26,536.
The maximum sampled trial file length was 430,958,105,332 B.
After verifying inventories, the audit pin and all 48 trace
digests we removed the owned generated trial.

**Keep Overlap as a receiver control. Pivot from using the longest
pause alone to pricing the busiest intervals of the writer.**
Reducing receiver wait did not meet the caller limit. Require the
original queue and transfer bounds, both host conditions, exact
selection and continued audit. Do not shorten the protected
history or defer work past the deadline to manufacture a pass.
The one-worker bound is independent of copy size, but the copy,
prefix audit, retained indexes and diagnostic traces grow with
history or activity. This is one rotation on a shared host, not
a live enrollment, independent device or power-loss test, an
unbounded renewal proof or a 1–10 TB operating result.
