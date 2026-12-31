# Pleat: smaller writes, more bytes to read

**Keep the one-base check; reject the direct layout.** On the
dispersed Keel workload, replacing one differential instead of a
complete index page cut encoded output by **53.3%**. Total modeled
traffic at 4 KiB per touched block **rose 19.4%**. The reader often
needed both a differential and its base, and the writer still paid
for separately addressed slots.

There is a useful distinction from [Tuck](tuck.md). If unrelated
writes could be packed for free, the new output and its checks would
fit the generous planning ceiling. But even with perfect foresight
about when to renew bases, **removing just one class of input is
insufficient**. Change what the transaction has to fetch and what
the index has to reconstruct together.

[Protocol](pleat-protocol.md) · [Representation and failures](pleat-layout.md)
· [Price code](../../crates/reference/src/next/tree/pleat/price.rs)
· [Hindsight checks](../../crates/reference/src/next/tree/pleat/bounds.rs)
· [Reproduction and pins](pleat-replay.md)

## Paired observation

On Labs `f02707d6` plus the test, replay [the unchanged Keel
fixture](../../crates/reference/src/next/tree/tuck/workload.rs).
Both intervals submit 257 triples on the same history. The first
also forks, subscribes and advances the cursor once. The next
updates 18 dispersed entities per triple. The two access digests
match Tuck. The changed mix as well as the depth matters. Compare
rows **within** an interval. This is generated evidence, not a
sample of customer demand or an end-to-end service measurement.

The actual store is Weft Paired. The experiment substitutes a
checked in-memory layout for every captured index page, not a new
database executor. A read may reuse a verified record within one
publication. Otherwise each selected record, its full dependency
if any, each output and a fresh verification of that output are
separate charges. Readback can reuse the same already checked
immutable base. Keep actual control and pack traffic, including
both payload copies and readback. The direct model adds a 128 B
allowance per publication for changes to decimal address and size
fields in control records. It is not a measured control format.

One debug observation, bytes except counts. Domain IDs affect
serialized lengths. Darn and Tuck are separate matched runs of
the existing controls, not subtractions from the new trace.

| Counter | First growth | Dispersed updates |
|---|---:|---:|
| Selected calls / new page versions | 8,823 / 3,837 | 46,672 / 12,591 |
| Whole encoded output | 4,552,883 | 14,619,625 |
| Pleat encoded output | 2,122,032 | 6,833,987 |
| Full / first / second / third differential | 1,084 / 974 / 908 / 871 | 3,494 / 3,205 / 3,023 / 2,869 |
| Fresh homes / replaced bases | 336 / 748 | 614 / 2,880 |
| Of replacements, forced at the age cap | 676 | 2,682 |
| Additional base fetches / bytes | 2,462 / 2,779,134 | 9,814 / 18,346,465 |
| Pleat selected / output at 4 KiB | 25,034,752 / 15,945,728 | 99,786,752 / 51,806,208 |
| Index extent forces in model | 632 | 2,050 |
| Other input / writes including checks | 212,966 / 2,515,310 | 24,838,919 / 7,022,444 |
| Whole direct total | 51,482,964 | 197,048,947 |
| Darn direct total | 58,249,221 | 218,743,177 |
| Tuck modeled total | 30,807,295 | 127,435,354 |
| **Pleat direct total** | **59,687,764** | **235,293,427** |

For example, the last row on dispersed updates is `99,786,752 +
2 × 51,806,208 + 31,861,363 + 32,896`. Direct placement avoids a
new locator service but does not make a 200 B change cost 200 B.
Even the private-slot count increases from two to three per home.

## Give all layouts every compatible advantage

For this screen take **34,247,640 B per 771 decisions**, the entire
8 GB/s at 180,100 fresh decisions/s. Give both alternatives exact
byte packing, no cross-record gaps and no payment for the new
placement, cleaning, or extra control fields. Sum output bytes per
publication and round up once to 4 KiB, then charge that much again
for verification. Round selected inputs once per birth revision per
publication. This assumes immutable publication packets and no
cross-publication read cache. It gives a lower price, not a layout
that achieves it. In particular the three-slot proof does **not**
authorize reusing a shared block while another member survives.

| Optimistic price, dispersed interval | Whole | Pleat |
|---|---:|---:|
| Output, before readback | 15,159,296 | 7,397,376 |
| Selected index input | 26,341,376 | 38,301,696 |
| Total with unchanged other traffic | 88,521,331 | 84,957,811 |
| Total with all input free | 37,341,036 | 21,817,196 |

Output fell from 3,701 to 1,806 blocks. Of the 15,523,840 B saved
including verification, **11,960,320 B** went back into selected
index reads. For the observed policy, even perfect packing would
leave only 12,430,444 B for 63,140,615 B of input. Avoiding **80.3%**
is necessary before funding any additional duties. That is a byte
target, not a cache hit rate. The first interval's pooled cold
totals were 17,989,972 B for whole and 15,716,692 B for Pleat.

## Can better renewal decisions remove the shortfall?

Give each page an independent offline choice of renewals. Its state
is `(length of full image, age)`. First placement and reset cost
twice the complete Weft frame plus one tag byte per copy. An edit
at age below three may instead pay just `2 × 89 B` for the envelope,
age and base pin. Even the recipe is free. The full frame length is
independent of other choices because the child pins have fixed width.
Discard block rounding. For each distinct pre-write page read in a
publication pay the base size and, at nonzero age, another 89 B.
Separately minimize with all index inputs free. Keep the least cost
for each reachable state in each calculation. At the interval
boundary let **every** feasible starting state cost zero so no bad
earlier choice is forced. Do not sum the two interval minima.

| Hindsight case, dispersed updates | Index, including writes and checks | Other work | Total |
|---|---:|---:|---:|
| Cold | 28,327,947 | 31,861,363 | 60,189,310 |
| All index input free | 8,983,796 | 31,861,363 | **40,845,159** |
| All pack and control input free | 28,327,947 | 7,022,444 | **35,350,391** |
| Both kinds free | 8,983,796 | 7,022,444 | 16,006,240 |

The two one-sided shortfalls are **6,597,519 B** and **1,102,751 B**.
Do not add them. Both hold for this access trace, base rule and
retained non-index writes. They do not apply to a different guard
path that also avoids order-tree probes, or to a representation
that shares the underlying proof across pages.

**Checkpoint comparison.** Start fully current. Minimize over
partitions into one or two triples. For each rotation, charge only
the final whole frame per changed home, round the sum up once,
and pay verification. Give away journaling, all reads and rotation
coordination. Including the same non-index writes and checks takes
**24,061,804 B** drained or **23,906,156 B** leaving six decisions.
Compare those two figures **only to the all-input-free rows**.
Restoring just the 24,838,919 B of pack and control input raises
the prices to **48,900,723 B** and **48,745,075 B**, respectively.
Neither optimistic rotation pays for [actual catalog redo](../redo-compaction.md#timed-result),
which previously reduced bytes without meeting its separate latency
gate. A third triple would exceed eight if the older cut had not
advanced. The test compares the two optimizers with exhaustive
choices on 256 small length histories and 780 checkpoint schedules.

The final debug and release panels reproduced both decisions. Their
respective dispersed prices were 40,826,912 / 40,863,406 B with
index input free and 35,346,279 / 35,354,503 B with non-index input
free. The latter runs separated pack input (24,616,464 / 24,644,220 B)
from control input (208,320 / 208,834 B). These are file-byte counts,
not proof that every pack read is logically required.

## What remains live

At the two boundaries 336 then 950 logical pages needed 632 then
1,760 selected records including bases. Active bytes were 430,129
then 1,227,776. Peak live plus staging reached 440,191 then
1,250,895 B. Previously touched slot blocks retained 4,120,576
then 11,636,736 B, within reserved spans of 75,497,472 then
226,492,416 B. These are modeled address and reuse charges, not
filesystem measurements. The largest single stage was 19,877
then 40,104 B. Cold checking the changed set needed at most 39
then 99 records, at most 31,598 then 84,785 B. This is neither
the number of unresolved decisions nor an audit of all history.
Cold restart is a separate fault probe, not a healthy-path fee on
every publication. Each real control reopens and checks early pins
and pending delivery; these semantic checks run outside capture.
The representation test compares every changed node and traverses
all live nodes at the boundaries. It does not run independent
historical queries on a new persistent engine.

The local profile still needs verified SSD service, the AWS profile
verified EBS service. No S3 or RustFS operations were executed.
Disposable NVMe is not durable authority. Packing, cache refill,
recovery after actual loss, repair and the remaining [joint
workload](../baseline-multipb.md) cannot all spend the same residual.
No production eligibility, timing or learned-policy result follows.

**Decision: pivot.** In the [guard path](../../crates/reference/src/next/guard.rs)
even an unconditional mutation asks for the latest version. A
[state entry](../../crates/reference/src/next/read.rs) sends the
reader through the position tree to an entire decision pack.
Determine which guarded operations actually need the body and which
could use checked predecessor metadata already on the version path.
Test the position reads **and** body reads removed, not just a smaller
output. Charge changed links, storage, split, proof, fallback and
retirement. Keep the original outcome for exact retry, historical
delivery and recovery. A digest or stale index entry alone cannot
prove that no intervening version exists.
