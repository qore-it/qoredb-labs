# Frontier 029 — where can the whole service fit?

**Do not build another local writer yet.** Keeping one canonical
body instead of two removed a major storage cost. It did not make
the current decision path affordable. Even a single 4 KiB local
overwrite and sync took **598 µs** at best. The tightest mixed
server calendar allows **32.003 µs** at the favorable preparation
price. Nor can a faster decision fix the independent 2 PB cold
service failure.

Keep **a directly queryable ordered log**, a **shared, independently
maintained index** over the same bodies and **exact scanning** as
controls. No single design is ready to refine for production.

[Protocol](frontier-protocol.md) · [prices](frontier-plan.json) ·
[resource equations](frontier-ledger.md) · [run and interpret](frontier-space.md)
· [primary-source review](architecture-frontier.md#what-changed-when-pricing-the-whole-system)
· [decision](frontier-029.json)

## What was compared

We verified the [Span](span-028.md) archive, including the full
40-cell service table, and reused the long Log history. Span's
best measured decision was 4,155,700 ns. Its covering image saved
execution on a learned crash but did **not** replace either the
command log or the installed catalog. Here we ask which *whole*
designs could work if those costs actually moved or disappeared.

| Design | Durable representation | Cost that does not disappear |
|---|---|---|
| Scan | One ordered body stream with transaction, retry, temporal and visibility evidence | Read all eligible bodies in the scoped search |
| Run | Same stream with postings built before publication | Build and protect the index; retain its witnesses and pay the pending-byte charge |
| Side | Same bodies, shared protected postings built after order | Reread for the builder; inspect up to eight learned positions on every indexed query, or fall back |
| Twin | Command stream plus a second durable serving payload | Store, audit, rewrite and repair the extra copy even with parallel publication |

The three indexed designs each use one of two dictionaries on
one to eight of eight equally sized populations. Literal stores
words. Borrow stores fingerprints and references into canonical
source bytes. Scan supplies the zero-index control. **49 designs**,
not 49 independent implementations. An ordinary conditional log
gets the same physical layout, batching and private execution as
Run. One representation is not one physical write: staged losers,
metadata, redundant copies, conversion and maintenance remain.

The [resource solver](../../crates/goals/src/frontier_space.rs)
prices 15 workloads (Span and seven mixes with and without private
overrides), three sizes, three placements and two helper prices.
Each of 13,230 rows includes five search distributions with cold
and idealized partial-cache maps. The [second calculation](../../crates/goals/src/bin/frontier-audit.rs)
rechecked all **132,300** resource decisions, minimum common
provision multipliers and maximum integer query rates, including
the adjacent failing prices.

## The cold service can fail before publication matters

At 2 PB the usable shared budget is **8 GB/s**. With three complete
copies, a 30-day scan of the three and seven-day replacement of
one require, before queries, new writes, indexes or other work:

```
3 × 2 PB / 30 days + 2 × 2 PB / 7 days = 8.929 GB/s
```

Both repair reads and writes consume this particular shared pool.
This rules out the raw layout **under those assumptions**, not
replication if storage channels are independent, verification can
be safely shared, or the provision changes. The corresponding raw
floors were 6.504 GB/s for Pair4 and 3.880 GB/s for Array8.

Three and Pair4 had **no** full all-cold fit on the declared grid.
Pair4 can fail on a source or repair link even when aggregate raw
bytes fit. Array8 uses eight independent cold domains, one lost,
another helper withheld and one available link at full or quarter
capacity. The hot authority is separate and still needs two active
voters. Pair the eight endpoints into four real failure domains
and remove two: only four endpoints remain, not the required five.
The [access checker](../../crates/goals/src/bin/topology-access.rs)
produced a nonzero word indistinguishable from zero for **all six**
paired losses. Do not count the conditional Array8 cases as a
deployable topology.

**Some design fits**, out of 15 workload profiles at each Array8
point, 100 scoped rankings/s, uniform access, all-cold routing.
These are physical resources only:

| Starting PB | Full helper | Quarter helper | Best provision scale for the hardest profile, full / quarter |
|---:|---:|---:|---:|
| 2 | 0 | 0 | 1.580 / 1.591 |
| 10 | 11 | 11 | 1.078 / 1.147 |
| 50 | 15 | 11 | 0.993 / 1.146 |

Bandwidth grows linearly with PB. Fixed-rate foreground demand
therefore consumes a smaller share at larger sizes. This is **not**
a reason to bypass 2 PB. A deployment growing from the floor needs
capacity at the floor too. No Twin option fit the uniform all-cold
budget. Giving a perfect selector all 49 designs allowed 48 of
270 resource scenarios, the same set as Scan alone. That equality
does not extend to all query rates or caches.

### A useful separation at the same placement

Hold the eight-site assumption and quarter helper fixed. Use the
1,888 B Span profile, full Borrow coverage for indexed arms, all
cold maps. The rate is the largest integer scoped search rate with
the other obligations still paid. A dash means **zero queries
already fails**. The storage column includes one full independent
backup at the [previous example price](capacity-economics.md)
of $0.020/GiB-month. No other service is included in that price.

| PB | Design | Live PB | Space with reserve, overlap and backup PB | Searches/s | Storage $M/month |
|---:|---|---:|---:|---:|---:|
| 2 | Scan | 3.78 | 10.06 | — | 0.141 |
| 2 | Run | 4.42 | 11.75 | — | 0.165 |
| 2 | Side | 4.42 | 11.75 | — | 0.165 |
| 2 | Twin | 7.70 | 20.48 | — | 0.287 |
| 10 | Scan | 18.83 | 50.04 | 410 | 0.701 |
| 10 | Run | 21.98 | 58.42 | 2,303 | 0.819 |
| 10 | Side | 21.98 | 58.42 | 1,851 | 0.819 |
| 10 | Twin | 38.31 | 101.84 | — | 1.427 |
| 50 | Scan | 94.03 | 249.91 | 2,469 | 3.503 |
| 50 | Run | 109.79 | 291.78 | 15,524 | 4.090 |
| 50 | Side | 109.79 | 291.78 | 12,613 | 4.090 |
| 50 | Twin | 191.38 | 508.62 | — | 7.129 |

At 2 PB Run needs **1.170186×** the common rates at 100 searches/s.
It bills 9.568 GB/s to the pool at the nominal prices. The multiplier
is smaller than 9.568/8 because the slow donor's quota also increases,
permitting more efficient reconstruction. Even with the idealized
2.048 TB map cache it still needs 1.159831×. One eight-byte coordinate
per version alone would take 33.90 TB, rising to 847.47 TB at 50 PB.

These ratios are **conditional** on compact evidence, dense ordinals,
scoped queries and a real directly readable layout. They are not
measurements of a new codec. The older Log physically used 14,261,394
frame bytes for 725,445 retained bytes. The new prices cannot be
substituted for those observations.

## The order budget belongs to the same workload

The [clock compiler](../../crates/goals/src/bin/frontier-clocks.rs)
regenerates the original 48 State calendars and 64 additional
mixes. Every 10 ms has 1 MB useful payload but between 209 and
1,801 separately positioned decisions. Include rejected bodies,
read-only outcomes, current dependencies, fresh values, burst
pressure and 20% reserve. The first reply costs 8 µs. Pipeline
can privately prepare known work. Mixed waits for a client turn
on every fourth hot edge. Turn waits on every one.

At 13,172 ns bulk preparation, optimistic eight stripes, **32 µs**
publication probe. Counts are feasible publication schedules only,
before the physical intersection.

| Eager term charge | Pipeline /48 | Mixed /48 | Turn /48 | Pipeline /64 transfer | Mixed /64 | Turn /64 |
|---|---:|---:|---:|---:|---:|---:|
| None (Scan or Side) | 48 | 40 | 32 | 64 | 52 | 40 |
| Borrow | 38 | 32 | 24 | 60 | 48 | 36 |
| Literal | 28 | 22 | 18 | 40 | 32 | 24 |

For example, in primary calendar 34 eager Borrow reserves
1,099,658 B at the origin, over the entire 1 MB pending budget.
It cannot launch the first wave fast enough to fix that. Separately,
the hottest mix has 450 hot writes. Even **449 × 24 µs = 10.776 ms**
of waiting for prior replies and client choices cannot fit 10 ms.
All eight hottest Turn calendars are impossible even with free
publication. A scheduler may not invent the missing inputs.

Across all three bulk prices and index prices, 456 of the **3,024**
clock rows failed on initial pressure, 222 more had no solution
even at zero step, and 1,972 passed the probe. A separate backwards
solver tested every boundary and the next nanosecond. The forward
proofs retain schedules, not just pass counts.

The [join](../../crates/goals/src/bin/frontier-join.rs) and
[independent intersection](../../crates/goals/src/bin/frontier-intersection.rs)
checked 8,890,560 design/calendar decisions in 3,240 contexts.
Mask bits name actual input IDs. Do not combine a timing fit on
one ID with a storage fit on another.

| Array8, uniform, primary, 32 µs | Pipeline /48 | Mixed /48 | Turn /48 |
|---|---:|---:|---:|
| 2 PB, cold | 0 | 0 | 0 |
| 2 PB, ideal map cache, either link | 16 | 16 | 16 |
| 10 PB, cold, either link | 32 | 32 | 24 |
| 50 PB, cold, full link | 48 | 40 | 32 |
| 50 PB, cold, quarter link | 32 | 32 | 24 |

This table allows free per-case choice and the favorable preparation
price. A fixed Side with full Borrow coverage reaches the 16 cached
2 PB cases. The heavier mixes still fail. With full links at 50 PB
the causal Fill control reaches all 48 Pipeline cases. Substituting
the earlier **28,322 ns** live assembly sensitivity brings the timing
ceiling down to 44 and Fill to 40, even before requiring a real
cross-site implementation.

### What would the device have to do?

For the all-48 Pipeline case, calendar 190 allows **32,003 ns**:
only 3 ns above the hypothetical probe. For a leader requiring two
confirmed rounds, model `2P + 4L + 2,000 ns`, with P per durable
marker and L per one-way flight. At L=5 µs, P must be at most
**5,001 ns**. At L=10 µs no nonnegative P suffices. At P=15 µs
and L=5 µs only 32/48 remain. The optimistic alternative `P+L`
prices a single required causal edge, not an implementation of
majority visibility. In the homogeneous Span case 120,832 ns gives
more room, but even that does not pay for the measured local step.

[Local marker test](../../crates/goals/examples/frontier-sync.rs):
Linux/x86-64, Threadripper 7980X, XFS, two preallocated files on
the **same** filesystem. One warm-up per case, rotated order,
31 timed samples each. Reopen and verify the bytes after each trial,
outside the interval. No network, validation, application, log growth
or pin installation. The second round waits for the first.

| Files | Dependent rounds | Min µs | Median µs | p95 µs |
|---:|---:|---:|---:|---:|
| 1 | 1 | 598 | 628 | 1,305 |
| 1 | 2 | 1,192 | 1,888 | 1,953 |
| 2 | 1 | 659 | 1,301 | 1,360 |
| 2 | 2 | 1,290 | 1,973 | 2,564 |

**0/124** met 120,832 ns. Even the most generous clock maximum
was 294,682 ns. This rejects that serialized operation on this host,
not other devices, overlap or a different recovery graph. Local
sync, an RDMA completion, a network sequencer and a replicated
power-fail-safe order are different facts. Neither a failover time
nor a power-fail hold-up interval was inserted as per-request
service. See the [review](architecture-frontier.md#what-changed-when-pricing-the-whole-system).

## Can term references replace a dictionary?

The [bounded falsifier](../../crates/goals/src/bin/frontier-terms.rs)
uses 384 Span transactions, 1,536 successful versions and 724,992
new text bytes. The pricing baseline counts 9,214 term-document
pairs, 1,839 distinct terms and 650,631 literal term bytes. Generated
long tokens make this **particularly unfavorable** to Literal.
There is no assumption that real text has this distribution.
Isolating the three branches gave 1,861 distinct (branch, word)
pairs and 653,384 literal bytes. The [second pricing](frontier-scope.md)
lost **31 individual fits** without changing the resource union.
The original price did not grant cross-scope access.

Build separate dictionaries for each branch, select by recorded cut
and effective-time bound, apply grants and the final erasure fence,
then compute exact scores using the selected corpus. No aborted
mutation is indexed as a write. With deliberately narrow eight-bit
fingerprints, trusting the bucket for `west` would add **12** wrong
root hits. A nonmatching insertion at 23 changed one existing `red`
score from 436,974 to 495,114 ppm. Blocking branch 1 must not drop
key 1 from the root. At cut 21 the original `berry` representative
is no longer selected; another version still matches.

All **437 queries** agreed across scan, Literal and checked Borrow,
including exact scores and ordering. Independent replay checked
the selected documents, corpus lengths and ordered IDs. Requiring
each source reference to be eligible in the selected view forced
329 fallbacks over 467 term lookups. In **119** of those the exact
scan found results. Neither the withdrawal nor a hash match tells
the caller whether a word is present.

The [follow-up](frontier-recheck.md) verified the union of candidate
IDs in the complete fingerprint bucket. On the same fallbacks it
found 173 empty unions, read 109,834 postings and identified 873
candidate documents across lookups. Removing an entry and rehashing
was detected on all three branches. Under the declared byte prices:

| Fallback only, verification probes common | Bytes |
|---|---:|
| Scan eligible bodies | 944,331 |
| Read lists and retokenize distinct candidates | 4,949,688 |
| Read lists and choose cheaper of remaining scan or candidate reads | 1,860,503 |

The lists alone can exceed the scan. These are application byte
charges on tiny corpora, not observed drive bytes or a measured
collision rate for a production fingerprint. The favorable 2 PB
cached Side case with 200 small offers, public inserts and a quarter
helper has only 73,250,279 B/s left. At 100 searches/s that permits
**78** extra random pages per query. One extra page per run costs
119,808,000 B/s over 128 runs. That would break the fit.

## Is there a prediction problem?

A free choice beat the best fixed design in **18/3,240 contexts**.
All used the primary mixes, a known hot population, 10 PB and full
links. The largest gain was 39 versus 32 cases. A post-hoc rule
used Scan except at 1,800 small offers without private overrides,
where it chose Run with one Borrow population. It closed those
18 gaps but lost to the best fixed choice in 134 other contexts.
There was no gap on the transfer set or paid daily rotation.

Of the 1,644 partial-index cases with finite notice, the smallest
required interval was **105,705 seconds**, over a day. In the
10 PB, 1,800-small, public, cold, full-link case the selective
layout left 122,898,750 B/s. Rebuilding one population needs
**20,939,716 seconds** there. Perfect advance notice and a free
choice of design are not interchangeable. Do not train a switching
policy on these cases.

## Decision

Keep the working service. **Pivot away from a blocking local
decision and a second durable body**, not away from strict transactions.
Before building a new authority, require a real degraded causal
path and a viable 2 PB placement. Test whether audit and repair can
share *verified* reads on the same protected generation, not just
overlapping time. Keep the interactive impossibility visible.

Nothing here qualifies G01–G09: no autonomous production cleanup,
measured distributed commit, sustained representative ingestion,
full-domain cold ranking, large branch graph, physical erasure,
independent subscriber fleet or complete cost and energy envelope.
The profile uses scoped rankings, uniform point traffic and
conditional wire sizes. The [joint gate](../baseline-multipb.md)
and organizational isolation requirements are unchanged.

[Evidence](../../tools/frontier-evidence.nu) · [34 negative controls](../../tools/frontier-controls.nu)
· [replay](../../tools/frontier-replay.nu). The source rebuild
reconciles original measurements rather than attempting to
reproduce timing noise.

Evidence SHA-256 `3067e0d5b059ec7a578d620a9c860b1e20577d04ff55d0cb4c1c7be12f03b5b1`.
Non-promoting observation 30:
`observation-7820ae6f421b7980c505117935ba05c17b45e4de0c21c97f90381525749467fe`.
