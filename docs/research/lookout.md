# Lookout: does a separate auditor help the protected writer?

**Keep the separate worker for verification freshness. The
comparison did not establish a reply-latency win.** In each of
four matched pairs, the oldest outstanding verification was
younger with Separate. Its longest observed age was 395 ms.
Inline reached 23.70 seconds in one loaded run. Yet Separate
lowered scheduled p99 in only two pairs and none of the four
comparisons qualified for a speed ranking.

[Protocol](lookout-protocol.md) · [Replay](lookout-replay.md) ·
[Finding](../findings/lookout.json)

## Why reopen this option?

The [retrospective](host-retrospective.md) flagged an experimental
audit worker that was kept opt-in, not removed. In [A03](../studies/audit-003.md)
one of four larger Scan pairs reversed three large gains. In
[A04](../studies/audit-004.md) the separate worker caught up
in every cell but seven inline baselines missed the audit limits.
Counting those seven as automatic wins would reward an
incomparable workload. Nor could those timings say what else was
using the machine.

This comparison changes the evidence, not the old verdict. Use
the protected writer on a 100 GB logical Scan history. Run both
placements with normal ambient work and with a metered competing
file process. Keep original due times, measure the actual
completion of every page, and count verification lag even if
it disappears before the next sample. This is not a replay of
the short A03 or A04 workloads or a comparison of recovery modes.

## The two paths

Both attach one `AuditReader` lease to the actual writer after
restoring it from the same verified, closed package. The existing
`AuditLane` owns the lease in Separate. Inline drives that lease
on the writer thread. The [test observer](../../crates/engine/src/audit_lane/timing.rs)
timestamps successful page credit and the two paths use the same
page validation. Neither skips to a stored cursor. Each starts at
zero and verifies 24,936 transactions before the first scheduled
arrival. That setup cost is separate, not assumed free.

The common initial debt is the last 64 transactions (256 MB).
The first offer publishes that target. Each group with a new
business commit advances it immediately after the checked reply.
An audit page takes its own short snapshot at the target and
advances only through the exact transactions verified. Both paths
allow coalescing targets and at most 32 rows, 32 MiB and 256
examined per page. Starts are at least 8 ms apart. Inline runs
pages due before the next group; a new cut cannot postpone an
already eligible page. Separate uses the product's normal worker.

End debt includes all scheduled changes, even a write that did
not get its reply in time. Live debt measures the acknowledged
part. Age starts at the epoch for the 64 old transactions and at
the common checked reply for each later commit. Count page
completions only through 65.536 s. The final drain is checked
for completeness but cannot improve the frozen result.

### Common transfer and host controls

All eight arms retain [Basin's](basin.md) immutable base,
paired decisions and independent selection. The 512 MiB/s
receiver also runs `sync_data` at every 64 MiB boundary. Split
even short reads at the exact boundary and record the submitted
bytes before waiting. Retain the final file sync, integrity check,
inspection, publication and manifest. A sync failure stops the
restore and cannot publish a partial destination. This changes
the receiver equally in both placements. It cannot establish an
improvement over [Crosswind](crosswind.md) by comparing old wall
times with new ones.

Keep the same [host evidence](../shared-host.md) on both sides.
Before the clock, look for the first measured low-contention
second within a 30 s observation budget. Record the wait and use
the actual last pre-start interval for classification even if it
changed by launch. Do not discard or repeat noisy cells. Off adds
no competitor and makes no claim of exclusive access. On uses
a separate bounded writer on the same filesystem, not another
database client. Even a passing contrast would be local to this
profile, not proof of the owner's everyday application mix.

## Results in the original order

The common 25,000-transaction base held 100,000,000,000 logical
payload bytes in 100,000 events. Three of four generated fields
are repetitive. Frames occupied 25,484,799,381 B; the verified
backup payload was 26,844,598,272 B. This was one history, not
eight separate 100 GB datasets. Both placements really walked
3,117 pages before the clock in **each** arm, taking 118.43–138.37 s.
The setup is not free; it is not evidence of live enrollment.

### Verification

The live target added 1,536 commits. All eight eventually checked
the same 3,328 events, 256,849,208 logical bytes and 257,653,594
decoded bytes from the common starting cursor, including the old
debt. `Pages` counts by-deadline / eventual pages. Page counts
differ because a lagging worker can group more changes per page.
`Live` counts acknowledged transactions not yet checked at the
deadline. `Total` also includes the scheduled commits that had
not yet been acknowledged. Neither gives late work timely credit.

| Arm | Lane | Extra writer | Pages | Live | Total | Peak lag | Max age (ms) | Audit limit |
|---|---|---|---:|---:|---:|---:|---:|---|
| 0 | Inline | Off | 1,300 / 1,300 | 0 | 0 | 64 | 1,051.9 | Pass |
| 1 | Separate | Off | 1,536 / 1,536 | 0 | 0 | 65 | 395.1 | Pass |
| 2 | Separate | On | 1,498 / 1,536 | 0 | 38 | 65 | 374.8 | Miss |
| 3 | Inline | On | 1,025 / 1,025 | 0 | 0 | 64 | 1,446.4 | Pass |
| 4 | Inline | On | 357 / 377 | 514 | 623 | 514 | 23,703.1 | Miss |
| 5 | Separate | On | 1,468 / 1,537 | 0 | 69 | 65 | 314.9 | Miss |
| 6 | Separate | Off | 1,538 / 1,538 | 0 | 0 | 65 | 327.0 | Pass |
| 7 | Inline | Off | 1,217 / 1,218 | 1 | 1 | 64 | 535.3 | Pass |

**Separate was current on acknowledged work in all four runs.**
In 2 and 5 the gaps were entirely in the upstream writer. Inline
4 had 109 missing commits *and* 514 already acknowledged but
unchecked. It cleared the starting debt in 489 ms, then fell
behind later. Its longest actual audit page took only 43.7 ms,
but the largest gap from one page finishing to the next starting
was 4.57 s. An old item may wait through multiple such gaps.
Moving the lease off the foreground owner removes that dependency,
not the writer's own storage waits.

### Caller and transfer deadlines

The first and second columns of counts below are bounded by 4,096
and 4,094 respectively. Scheduled p99 includes pair formation and
the caller queue. Occupancy includes all active service, the small
target-notification cost and, for Inline, foreground audit calls.
It does not charge concurrent worker time a second time.

| Arm | Timely replies | Timely folds | Max callers | Scheduled p99 (ms) | Occupancy (s) | MiB by 8.192 s | Copy (s) |
|---|---:|---:|---:|---:|---:|---:|---:|
| 0 | 4,096 | 4,094 | 18 | 217.8 | 45.81 | 3,069 | 63.90 |
| 1 | 4,095 | 4,093 | 18 | 226.9 | 52.58 | 3,775 | 67.56 |
| 2 | 3,994 | 3,992 | 164 | 2,541.3 | 44.91 | 3,776 | 61.35 |
| 3 | 4,096 | 4,094 | 81 | 1,217.0 | 39.05 | 2,862 | 60.90 |
| 4 | 3,804 | 3,803 | 295 | 4,669.1 | 61.04 | 3,797 | 70.02 |
| 5 | 3,912 | 3,912 | 192 | 3,017.2 | 48.26 | 3,830 | 64.23 |
| 6 | 4,096 | 4,094 | 6 | 70.2 | 40.80 | 2,861 | 62.56 |
| 7 | 4,095 | 4,093 | 13 | 165.1 | 52.00 | 3,823 | 67.32 |

Off, the raw changes for Separate were 4.2% worse (0 → 1) and
57.5% better (7 → 6). On, they were 108.8% worse (3 → 2) and
35.4% better (4 → 5). Both apparent wins had Separate first.
Every pair had at least one missed foreground count. The two
busy pairs also missed the total audit-debt test on at least one
side. **Zero eligible comparisons** means no defensible speed
ranking, not that the option was proved slower. Use the paired
results, not a pooled median.

### Host and receiver evidence

All entries met the declared low-contention thresholds. The observer
waited 5.76 s before arm 2 and 1.12–1.13 s elsewhere. Off had no
injected work. On completed at least 871 of 1,024 offered syncs in
**each** 8.192 s interval. The 30,585 credited syncs across the
four on arms followed 256 KiB overwrites on the same filesystem.
The longest sampling gap was 51.98 ms. No arms were excluded for
missing pressure or inadequate delivery.

| Arm | Credited syncs | Window CPU / disk busy (%) | I/O full pressure (%) | Periodic syncs (s) | Longest step (ms) | Final data sync (ms) |
|---|---:|---:|---:|---:|---:|---:|
| 0 | 0 | 0.5 / 80.5 | 18.69 | 11.305 | 59.3 | 8.31 |
| 1 | 0 | 13.0 / 87.3 | 2.80 | 13.429 | 84.8 | 5.15 |
| 2 | 7,825 | 17.1 / 83.0 | 3.28 | 8.373 | 123.6 | 7.95 |
| 3 | 7,821 | 0.6 / 74.5 | 16.98 | 8.242 | 58.4 | 2.47 |
| 4 | 7,325 | 0.5 / 91.3 | 30.10 | 14.436 | 63.3 | 5.53 |
| 5 | 7,614 | 0.7 / 82.5 | 22.64 | 10.491 | 61.9 | 6.60 |
| 6 | 0 | 0.6 / 75.5 | 16.66 | 9.484 | 53.6 | 2.81 |
| 7 | 0 | 0.3 / 87.3 | 23.70 | 13.200 | 62.1 | 5.17 |

Entry classification does not control the entire interval.
For example, average CPU use differed from 17.1% to 0.6% in the
first on pair. Aggregate counters cannot identify other processes.
There were **no individual ordinary source calls of 100 ms or
longer**, but the caller queue still reached 295. Accumulated
waits and a slow complete group matter as well as the single
longest call. No archive had more than five unmerged decisions
or waited for a free position.

All 400 periodic syncs landed at the specified boundaries in every
arm. The receiver spent 8.24–14.44 s in them; the final data sync
took under 9 ms. All eight missed the 60 s deadline. At unchanged
other costs, subtracting the measured step times would leave
52.59–55.59 s of copy time, or 4.41–7.41 s available for the whole
step budget. That arithmetic is **not** a result without periodic
syncs: the final sync and other waits can change with the policy.
An implementation that just moves waiting earlier must still pay
for it in the same end-to-end deadline.

## Recovery and decision

Each arm removed its generated writer and original first index.
The selected replacement, its sealed layer and the surviving
suffix recovered two pending archive records and materialized
6,935 and 6,933 rows. The original decisions, feed, retries and
delivery token reconciled. The [independent audit](../../crates/engine/tests/breakwater/mooring/lookout.rs)
checked all eight ledgers, pressure and page evidence and the
selected files. It regenerated every event in the predefined
Separate/on restore (arm 2): **26,536 transactions, 103,072 events
and 100,000,849,208 logical bytes**. The consumer had acknowledged
through 26,535 with a pending delivery through 26,536. Peak sampled
file lengths totaled 296,054,134,417 B, not physical device usage.
The scratch inventory and all 16 timeline and walk digests were
checked before removing the generated trial.

**Retain Separate as an opt-in freshness control.** Its oldest
unchecked work stayed below 396 ms in every arm and it ended with
zero *acknowledged* transactions unchecked. It did not fix late
foreground replies. The older decision not to promise a speedup
stands. These measurements cannot attribute a historical failure
to other processes or prove that this profile suits the user's
actual applications.

For continued-write recovery, keep the final sync and integrity
checks. Serial interim syncs at this interval spent more than
the available time in every arm. A viable receiver needs to
account for both how much work is waiting at the end and how much
of the copy period it spends waiting earlier. The new control
does not justify a higher operating rate, a larger production
trial or a change to the engine's default sync policy.
