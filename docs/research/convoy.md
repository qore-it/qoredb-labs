# Convoy: parallel guard reads, one recoverable transaction order

[Frozen comparison](convoy-protocol.md) · [Replay](convoy-replay.md)

**Keep the grouped writer as a correctness control. Do not scale
this design by adding more resolvers.** All eight generated 100 GB
trials recovered. Four reduced median independent resolution time
in all four raw comparisons, but only one comparison saved 10% of
protected service for those requests. The first-order constraint
is elsewhere: even removing the entire resolution interval in a
work-conserving replay leaves 23–189 callers for Four, against eight.
Only one trial met all operating gates, with One and no injected
writer. Neither placement passed both conditions and orders.

## One ordered history, different kinds of contention

All arms started from the same new 25,000-transaction base:
100,000 events, **100,000,000,000 logical payload bytes**,
25,482,212,179 stored frame bytes and 26,844,598,272 backup
payload bytes. Three of four generated fields compress well.
Each arm restored a new private writer. Before the clock the
auditor covered 99,744,000,000 B in 3,117 pages (131.56–147.20 s).
The live work included the last 64 base transactions. This is a
protected start, not initial backup of a running installation.

Each arm rotated these four group shapes on that history. Every
group had four callers sharing one fresh base. The guard range
for each caller covered 128 historical entity keys. Each successful
write had two events. The numbers below are **per completed arm**,
including replies after the deadline.

| Shape | Groups | Writes | Conflicts | New payload B |
|---|---:|---:|---:|---:|
| Independent, one range per member | 128 | 512 | 0 | 295,418 |
| Occasional shared write and dependent empty ranges | 128 | 448 | 64 | 258,514 |
| Atomic changes across two logical ranges | 128 | 512 | 0 | 295,448 |
| Same key and Head guard within the group | 128 | 128 | 384 | 73,862 |

The hot key is shared **within** each group, not the same key
forever. Another 512 writes updated `current` and one lane (283,071 B).
There were also 511 read-only decisions, 513 polls and 512 ACKs.
All 4,096 offers therefore represent **2,112 useful writes**, not
4,096 writes. Maximum offered useful rate was 32.23 writes/s and
18,407 B/s, not a maximum attained ingestion rate. This workload
tests pressure during a full backup, not sustained bulk ingestion.

All eight recovered after removal of the generated writer and
first private layer. Outcomes, retries, feed, ACK through 27,111
and the pending token through 27,112 matched. The preselected
loaded Four restore (arm 2) had a [second full walk](../../crates/engine/tests/breakwater/mooring/convoy/feed.rs):
**27,112 transactions, 104,224 events, 100,001,206,313 B**.
The [ledger audit](../../crates/engine/tests/breakwater/mooring/convoy.rs)
checked all eight selections, manifests and trace sets separately.

## What got faster?

Median resolution, ms. Each cell is **One → Four**, with the
same four physical work assignments on the same machine. Each
arm's medians use its 128 groups of the named shape. No pooling.

| One / Four arms | Competing writer | Independent | Occasional | Cross-range | Hot |
|---|---|---:|---:|---:|---:|
| 0 / 1 | Off | 1.222 → 0.577 | 1.220 → 0.584 | 1.234 → 0.580 | 1.186 → 1.157 |
| 3 / 2 | On | 1.346 → 0.579 | 1.318 → 0.589 | 1.266 → 0.575 | 1.159 → 1.177 |
| 4 / 5 | On | 3.510 → 1.353 | 5.049 → 2.311 | 2.916 → 1.805 | 1.412 → 1.323 |
| 7 / 6 | Off | 1.589 → 1.275 | 1.723 → 2.410 | 1.568 → 2.073 | 1.210 → 1.324 |

At least two worker intervals overlapped in every independent,
occasional and cross-range group with Four, and none with One.
Overlap counts wall time, not simultaneous CPU residency. In the
hot case the substantive reads stayed on one range, even when
other workers briefly overlapped it. A conflict saved no speculative
read retrospectively.

| One / Four arms | Independent protected service, total seconds | Saving | Independent scheduled p99, ms |
|---|---:|---:|---:|
| 0 / 1 | 3.290 → 3.836 | −16.58% | 7,169 → 413 |
| 3 / 2 | 2.391 → 2.870 | −19.99% | 1,232 → 357 |
| 4 / 5 | 3.765 → 2.849 | +24.33% | 758 → 630 |
| 7 / 6 | 2.089 → 3.989 | −90.97% | 94 → 3,790 |

Service counts each four-member publication once, including the
source and retained selection. The p99 uses all four original due
times, including formation and delays inherited from earlier groups.
This explains how group service can be worse while the caller tail
improves. **Zero pairs** had both complete foreground and audit
eligibility. These raw contrasts do not establish a matched speedup.

## Paid service and host conditions

Identical 16 ms schedule, 65.536 s horizon, 2,560 source calls,
2,048 protected publications and 4,094 required archive folds.
Columns for replies, folds and useful writes count only completions
by the deadline. Copy includes final sync, checking and publication.

| Arm | Writer | Load | Copy s | Replies | Folds | Useful writes | Peak callers | Scheduled p99 ms | Active s |
|---:|---|---|---:|---:|---:|---:|---:|---:|---:|
| 0 | One | Off | 63.521 | 3,664 | 3,664 | 1,890 | 432 | 7,183 | 56.667 |
| 1 | Four | Off | 64.112 | 4,096 | 4,094 | 2,112 | 32 | 387 | 49.936 |
| 2 | Four | On | 66.662 | 4,093 | 4,093 | 2,111 | 27 | 356 | 57.455 |
| 3 | One | On | 62.594 | 4,092 | 4,089 | 2,111 | 81 | 1,240 | 47.984 |
| 4 | One | On | 69.467 | 4,068 | 4,064 | 2,099 | 51 | 757 | 63.467 |
| 5 | Four | On | 63.688 | 4,088 | 4,088 | 2,110 | 43 | 636 | 53.003 |
| 6 | Four | Off | 67.494 | 3,893 | 3,890 | 2,009 | 214 | 3,801 | 60.508 |
| 7 | One | Off | 55.567 | 4,096 | 4,094 | 2,112 | 7 | 91 | 31.906 |

All eight had measured low entry and valid host coverage. Arms
2–5 delivered 6,916, 7,357, 6,671 and 7,094 synced competing
overwrites; minimum in any eighth was 795 against 256. All off
arms credited zero. This is a 256 KiB overwrite and sync every
8 ms when possible, not a customer workload. Even at low entry,
device busy time in the offer windows ranged from 65.0% to 98.3%.
Off arms 0 and 6 averaged 16.7% and 15.6% host CPU busy, versus
1.5% and 1.3% in 1 and 7. No counters identify a particular cause.

* Every receiver submitted at least 3,182 MiB by 8.192 s.
  Each overlapped 400 sync calls with later writes, never exceeding
  128 MiB unconfirmed. Only arm 7 completed by 60 s. Arms 2 and 4
  needed the switch after the last protected reply; arm 6 switched
  after 65.520 s. This does not overturn [Outrigger](outrigger.md):
  the writer and workload changed, and it is not a paired comparison.
* Unmerged recovery debt peaked at six to eight. The maximum
  verification age stayed below 609 ms and peak lag was 64.
  All acknowledged writes were verified at the horizon, but debt
  including late writes was 222, 0, 1, 1, 13, 2, 103, 0. Arms
  0, 4 and 6 therefore failed the audit limit. Reconstruction after
  writer removal took 28.75–39.45 s before reconciliation. The
  competitor covered the original offer window, not this later work.
* Across all offers, resolution took 0.9–3.3% of active service.
  File and directory sync inside protected publication alone took
  53.0–57.0%, **excluding** ordinary Store commit. These are wall
  times inside the live writer, not device service times or a claim
  that either sync is optional.

| Arm | Ordinary source s | Protection s | Of which file + directory sync s | Selection bytes including switch |
|---:|---:|---:|---:|---:|
| 0 | 23.453 | 33.021 | 32.223 | 35,881,034 |
| 1 | 22.488 | 27.259 | 26.463 | 36,624,641 |
| 2 | 23.877 | 33.390 | 32.572 | 38,849,929 |
| 3 | 20.005 | 27.798 | 27.035 | 35,542,310 |
| 4 | 27.587 | 35.679 | 34.797 | 41,508,982 |
| 5 | 23.021 | 29.798 | 28.989 | 37,433,896 |
| 6 | 24.944 | 35.365 | 34.507 | 38,548,362 |
| 7 | 13.542 | 18.198 | 17.529 | 29,899,139 |

Source includes resolution. Protection times count the 2,048
on-path publications. An extra end switch in 2 and 4 is charged
as a missed switch, not a timely reply. Neither column includes
capture, remaining call overhead or separate audit work. The archive
captured about 16.66 MB of changes per run for 1.206 MB of useful
new payload. The selection pays again for unmerged changes; these
are submitted application bytes, not device traffic.

## Would free resolution suffice?

For each group, take the later of its last due time and the
previous replayed completion, then add measured group service.
This [earliest replay](../../crates/engine/tests/breakwater/mooring/convoy/schedule.rs)
removes all between-group delays. Repeat subtracting the complete
resolution interval once per cohort. The excess is the largest
positive gap between a group's replayed finish and arrival of the
ninth caller starting with its first member. Skip deadlines beyond
the actual arrivals. Do not infer how service would change if the
schedule really moved.

| Arm | Earliest peak → free resolution | Excess ms → free resolution |
|---:|---:|---:|
| 0 | 432 → 416 | 7,096 → 6,762 |
| 1 | 32 → 32 | 374 → 373 |
| 2 | 27 → 23 | 290 → 233 |
| 3 | 81 → 75 | 1,164 → 1,064 |
| 4 | 51 → 38 | 677 → 470 |
| 5 | 43 → 41 | 552 → 522 |
| 6 | 214 → 189 | 3,712 → 3,174 |
| 7 | 7 → 7 | 0 → 0 |

### Where the remaining time went

Post-run diagnosis, not another gate. At the largest excess in
each Four replay with free resolution, walk back to the last group
that could start as soon as all its members were due. Sum each
source interval once, removing resolution from the first source
call of each block. The rest of group service includes capture,
protection, backpressure and overhead; it is not a sync timer.
Offers below identify the **first** member of the first and last
group. Times are ms.

| Arm | Offers | Groups | Available | Source less resolution | Other active work |
|---:|---|---:|---:|---:|---:|
| 1 | 2,265 → 2,265 | 1 | 80 | 227.789 | 225.058 |
| 2 | 3,086 → 3,702 | 309 | 9,968 | 3,825.542 | 6,375.119 |
| 5 | 497 → 502 | 3 | 160 | 183.890 | 498.343 |
| 6 | 3,206 → 3,969 | 383 | 12,320 | 6,676.269 | 8,817.927 |

In arm 1 **either side alone** exceeded the allowance. Simply
overlapping those two unchanged times would not work. In arm 5
both totals also exceeded the available interval. In 2 and 6
hundreds of consecutive groups accumulated the excess. The
architecture must handle both a single slow publication and
sustained shortfalls. These are conditional bounds at measured
costs, not a diagnosis of the operating system or a proof about
other storage.

**Decision.** Keep the range checks and the recovery oracle, not
a four-worker default. Reconsider the two stages of durable work
only with a concrete way to preserve source recovery and the
separately retained latest decision while changing the cost of
both. [Fused publication](../fused-publication.md) is a relevant
control, not a measured solution at this size. A new comparison
must also pay for the ongoing archive, full verified replacement
and every caller's original deadline.

## The ordering step

In a four-request group an earlier request might have changed
a key that the last one read. But if the earlier request was
itself rejected, treating its proposed change as real can reject
the last request incorrectly. In [Preorder](preorder.md), even
knowing both owners' local verdicts was insufficient.

Here each [resolver](../../crates/engine/src/commit/guarded/convoy/ranges.rs)
reads an actual indexed range of the same ordinary Store snapshot.
It returns the first failure on that snapshot and the first check
each earlier candidate write would invalidate. A range spanning
multiple owners is clipped at the exact half-open boundaries.
Head is checked once against all earlier writes. Point and implicit
write guards have one owner. Each worker also reports charged
range keys and decoded tombstone bytes. Missing coverage is an
error, not an empty range.

The [ordered reduction](../../crates/engine/src/commit/guarded/convoy.rs)
keeps one bit per new successful write, **not** per offered request
or per affected entity. Consider the occasional collision:

| Request | What the worker found | Ordered decision |
|---|---|---|
| 0 | No conflict | Commit two keys |
| 1 | First key would overwrite 0 | Reject on write 0 |
| 2 | Empty range would be invalidated by 1's second key | Commit: 1 failed |
| 3 | Empty range would be invalidated by 2's second key | Reject on condition 1 |

For each new member take the earliest of the parent failures and
the edges **from accepted writes only**, conditions before implicit
write checks. This gives the scalar reason by induction: all bases
are at or before the parent, so every accepted overlapping write
is newer than the base. Even a delete invalidates the checked
range. A write cannot turn a failed guard into a pass. This
argument is specific to these six predicates and implicit guards,
not arbitrary SQL, effective-time predicates or caller code.

Exact retries return their old outcomes without setting another bit.
Reusing an ID for changed intent rejects the call. The group can
refuse **more** work than scalar submission: speculative checks can
reach an error or budget before learning of a preceding conflict.
Count all worker reads, reserving one additional range probe for a
possible new phantom. Do not grant a new 1,024-key or 64 MiB
budget at every split. A malformed group or unavailable worker
cannot publish a subset.

## Where durability and scaling costs remain

* This is a local experiment behind `cfg(test)`, not a public
  transaction API. One exclusive writer pins the parent and holds
  it through publication. One visits four ranges inline. Four
  dispatches the same reads to four resident threads. Replies are
  bound to individual calls by private channels. No message can
  be reused against a changed parent. Worker setup precedes the
  offer clock; resolution timing includes dispatch through ordered
  decision, not request validation, registry, staging or commit.
* The order calculation does not scan payloads. It combines up to
  nine 16-bit reasons per member per range plus budget counters.
  These are not network bytes. The workers can see the whole input,
  and **the one writer still handles all payloads**. For `n` members,
  `r` ranges, the fixed-width result here costs `18rn` reason bytes;
  a wider group would need more edges, up to quadratic work. More
  ranges also increase fan-out, reduction and straggler exposure.
  This is not partitioned storage or evidence about adding machines.
* One durable source commit installs every accepted frame and its
  indexes in order plus all new guarded outcomes. Each intermediate
  business sequence remains readable. Conflicts and read-only
  results are bound by request ID and checked-through sequence;
  they are **not** new public feed positions. The separate recovery
  chain orders all protected operations. The normal Store does not
  acquire Keel's public non-write replay cursor.
* The [live driver](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/convoy.rs)
  keeps the Store private until the whole group has been captured,
  selected, synced and read back. Its private images share the
  group's final metadata. Only the complete checked selection is
  restorable; a partially folded layer is never exposed as a store.
  A local writer lock is not a distributed leader fence.
* Adding storage or replacing the receiver still requires a full
  base transfer, verification and enough space for both generations.
  The eight-record bound limits unmerged work, **not** the size
  of the growing archive, total restore or verified history. Key
  ranges are fixed, not live splits. Store counters remain finite;
  a future layout or format must preserve identity, cuts, outcomes
  and cursors through the switch. No automatic rebalancing, format
  migration, rolling enrolment of a live first copy or independent
  storage failure domain is demonstrated.

## Challenging the order and recovery

The [transaction controls](../../crates/engine/src/commit/guarded/convoy/tests.rs)
compare real scalar submissions with both resolver placements.
They cover widths one through eight, point and range boundaries,
stale pins, tombstones, conflicting preconditions and writes, exact
and changed retries, rejection of a later staged write, and reopen.
Removing an index entry or disconnecting a participant refused
publication. One range crossing all four owners could examine
1,024 keys; adding one more probe refused the group.

Four source-process exits (before and after commit in each placement)
kept either none or every new result, including non-writes.
[Five selection exits](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/convoy/tests.rs)
covered write, file sync, rename, directory sync and readback.
After removing the source the first two exposed zero new members,
the last three all four. For those three the recovery control also
closed and reopened the private archive after just **one** fold.
No intermediate state was served. These are process exits, not
power cuts. All four 32-offer controls restored the same 19 business
transactions, 34 events, ACK through 18 and pending delivery to 19.

## Reproduction pins

See the [replay instructions](convoy-replay.md) for the generated
fixture and [independent audit](../../crates/engine/tests/breakwater/mooring/convoy/evidence.rs).
`resolve.json` stores per block its index, accepted mask, start
and end of resolution and four worker intervals in key order,
all times in ns since first due. The other three traces contain
source and reply intervals, verification pages and receiver work.
The audit checks each trace digest, requires the resolution marks
inside the correct source call, and separately emits a timing
assessment. Structural hashes exclude timing and store identity.

| Artifact | SHA-256 |
|---|---|
| Frozen protocol | `52a65bdb5bf2693c9f7cfd8fa31483675e76bd56b2f3bd670a3e23b0ef083019` |
| QOREDB_CONVOY | `5ee054145f8c7516ab12c43872c26a4b54faacc3f731ba0e723d8be7966c0604` |
| QOREDB_CONVOY_SCALE | `e14bd06c43aca3a63be9923a06df2d50a4da5503f1f55e2fe08fabe97f9eea47` |
