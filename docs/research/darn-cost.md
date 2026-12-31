# Darn: fewer bytes can mean more transfers

**Keel wrote 56.8% fewer index bytes and moved 10.6% fewer file
bytes overall on the generated growth workload.** Charging 4 KiB
for each index block touched per call instead raised traffic 9.2%.
Leave the policy opt-in. The comparison measures local file work,
not throughput or media latency.

[How it works](darn.md) · [Replay](darn-replay.md) ·
[Growth](../../crates/reference/tests/darn/trial.rs) ·
[Cost arithmetic](../../crates/reference/tests/darn/compare.rs)

## Charge both sides of the change

All five arms used [Weft](weft.md)'s 771 decisions, 1,028 events
in 257 packs, an early branch and one lagging consumer. Each had
260 publications including the fork, subscription and ACK, 3,837
new index page versions and 3,501 retired pages. Each run used
486 index syncs across all three extents. A fresh pair
always starts with a full write. Repeated overwrites do not create
another extent or need a pre-read in prediction mode.

* **v2 whole** is the existing paired layout. **v2 compare** first
  reads the inactive slot up to the candidate length, then writes
  the shortest span covering the differing bytes in each 512 B
  sector. Adjacent spans can share a call. This is a paid read,
  not a free measure of similarity.
* **v3** adds a 28 B change map to the header, bringing it to
  64 B. All three writers maintain the map. **v3 predict** combines
  the last two [page-local changes](darn.md#what-is-written)
  to choose 64 B stripes, with one bit for the remaining suffix.
  It makes no destination pre-read. The map costs bytes even on
  full writes and cannot prove anything about the inactive slot.
* After sync, read back and check the **complete** page regardless
  of how much was written. Include every control write, both data
  copies, their readback and all selected reads. Growth cost ends
  before relocation and the retry/replay challenges. All file
  figures below are from debug unless otherwise noted. Sizes can
  vary with serialized store identity.

| Layout / writer | Index writes B | Extra pre-read B | Full index readback B | Index write spans | Metadata writes B/decision |
|---|---:|---:|---:|---:|---:|
| v2 whole | 4,552,890 | 0 | 4,552,890 | 3,837 | 6,423 |
| v2 compare | 1,648,905 | 4,309,178 | 4,552,904 | 6,345 | 2,657 |
| v3 whole | 4,660,361 | 0 | 4,660,361 | 3,837 | 6,565 |
| v3 predict | 1,965,577 | 0 | 4,660,312 | 5,678 | 3,065 |
| v3 compare | 1,732,652 | 4,407,206 | 4,660,340 | 6,108 | 2,765 |

Metadata writes are actual index writes plus control writes,
divided by 771. Prediction saved **52.3%** of this combined cost
versus v2 whole. It partially wrote 2,259 pages. But selected index
reads rose from 9,383,517 to 9,630,525 B and the full-frame check
grew as well. For v3 predict the control writes were 397,344 B,
payload writes 857,738 B and total readback 5,915,394 B. No
corrective passes were needed during healthy growth. The v2
comparison wrote even fewer bytes but incurred 3,501 extra probes.
Counting all four index duties (selected reads, probes, writes
and verification), prediction saved 2,232,883 B against v2 whole.
That more than paid for the map on this workload.

## When does the advantage disappear?

For each actual index call at offset `o` and length `n>0`, charge
`u ceil(((o mod u) + n)/u)` at `u=512` or `4096`. Count probe,
write, selected read and readback separately. Keep controls and
payload at their actual file bytes in all columns. This isolates
index sensitivity. A positioned write is not necessarily one
device command or an atomic operation. The model assumes no
cross-call caching or read-modify-write fee, and makes no claim
about a provider's minimum.

| All file traffic B | Exact | 512 B index tariff | 4 KiB index tariff |
|---|---:|---:|---:|
| v2 whole | 21,221,968 | 25,211,007 | 73,257,599 |
| v2 compare | 22,636,001 | 28,706,517 | 98,108,629 |
| v3 whole | 21,704,488 | 25,739,355 | 73,278,043 |
| v3 predict | 18,978,764 | 24,043,054 | 79,997,486 |
| v3 compare | 23,170,725 | 29,294,298 | 97,102,681 |

Prediction used **1,841 more write spans** than v2 whole.
The 512 B tariff saves 4.6% overall. If every additional span
costs the equivalent of 634 B, that saving just survives; at
635 B it is gone. On exact bytes the corresponding boundary is
1,218 vs 1,219. Under the 4 KiB tariff even a free command does
not rescue it. Sparse spans in different sectors can land in the
same 4 KiB block. Index writes alone then cost 23,486,464 B
against 16,736,256 B for whole writes.

The comparison also weights writes at four and readback at two,
or the reverse, keeping both types of input at one. In the first
case v3 predict costs 34,556,135 versus 44,472,400 weighted units
on exact bytes but 172,213,462 versus 145,241,495 at 4 KiB.
These are sensitivities, not prices. On AWS the mutable authority
requires separately verified EBS service; locally it requires
sync-honoring SSD storage. NVMe scratch is never sole evidence.
The unchanged online payload role here uses real local files, not
an S3 or RustFS adapter. Remote fees, failure-domain exposure and
physical write amplification must be measured independently.

## Serving, repeated moves and interrupted work

The v3 predictive store had 336 selected index pages in three
18 MiB sparse extents: 283,966 B selected contents, 434,593 B in
the last frames of 309 previously used inactive banks, and
2,891,776 B allocated on this filesystem. That allocated amount
was the same in all five arms. Unused tails may retain older
bytes; no secure erasure is claimed. Peak predecessor frame bytes
held during a tree update were 9,096 B, excluding bookkeeping.
Cold open read 11,778 index bytes, the last retry 10,393 and a
new-ID miss 2,336. No lookup acquired a patch chain.

All arms also kept old pins and exact retries through four moves,
replayed 770 transactions after the first ACK, redelivered the
pending delivery and accepted position 772. A [fixed-population
test](../../crates/reference/tests/darn/reuse.rs) moved the first
of five packs 40 times, restarted and moved the last 40 times.
Prediction wrote 92,640 vs 92,992 index bytes for the first
series, then 24,632 vs 93,400 for the second. A change near the
front can shift the encoded suffix; the last entry is a different
case. In the second series the 4 KiB total still rose from
1,497,065 to 1,655,730 B in debug and from 1,502,099 to
1,658,247 B in release.

In the [abandoned-move challenge](darn.md#trying-to-break-it),
the exiting writer had already written and verified 4,601 index
bytes. The following attempt wrote 4,562 B of a 4,583 B frame,
including 4,011 corrective bytes. It read back 9,166 B and paid
two index syncs. That is a tested bad case, not a fault rate.
No measurement here establishes the 2 PB budget, end-to-end timing,
long-lived hardware endurance or a production default.

## Why not tune the stripe size or cache the input?

**Pivot.** Use the 4 KiB sensitivity as a planning test, not a
device claim. Suppose the same mix and number of page changes per
771 decisions persisted at [180,100 fresh decisions/s](selvedge.md).
Even giving this path the **entire** 2 PB budget of 8 GB/s buys
only `floor(8,000,000,000 × 771 / 180,100) = 34,247,640 B` per
such history. Do not add the other studies' overlapping prices.

Give both writers all 8,823 selected index reads for free. Assume
each of the 3,837 new page versions can use a single 4 KiB write
even when the page is larger. Keep the current full readback
and the actual non-index bytes. Fresh initialization and the new
revision in each inherited frame require a write; separate banks
do not share a block. In the healthy debug runs:

| Bytes for 771 decisions | v2 whole | v3 predict |
|---|---:|---:|
| Optimistic index writes | 15,716,352 | 15,716,352 |
| Index verification at 4 KiB | 16,736,256 | 16,736,256 |
| Control and packs, all duties | 2,732,671 | 2,722,350 |
| Total with free selected index reads | 35,185,279 | 35,174,958 |

Even the smaller total misses by 927,318 B, before paying for
input, independent loss protection, the concurrent query workload
or reserve. With non-index work unchanged that would take at least
227 fewer 4 KiB transfers just to reach this generous line. No
change to the skip predictor or input cache alone addresses that.
This is conditional on this grouping, page population, transfer
rule and workload, **not** a lower bound for other workloads,
devices or layouts. The trace is small and generated, not a
representative sample of a mature domain.
