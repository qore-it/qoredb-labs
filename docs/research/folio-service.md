# Can one placement cover every loss?

The [protocol](folio-protocol.md) keeps the workloads concurrent and
holds the placement fixed. At 2 PB the **same cyclic packing** costs
8.078 GB/s under shared failure classes but 7.895 GB/s after separating
their exposure, against 8 GB/s usable. This assumes full pages, 3×
range reads and free routing. [Decision](folio.md) · [Replay](folio-replay.md) ·
[Ledger](../../crates/goals/tests/folio_price/ledger.rs) ·
[Worst-case comparison](../../crates/goals/tests/folio_price/report.rs)

## What is billed

Fixed inputs: `g = 136,020,800 B/s`, `H = 86,400g = 11,752,197,120,000 B`,
old frames `F = payload/10^6 - 8,640,000` (`1,991,360,000` at 2 PB,
`9,991,360,000` at 10 PB). Shared and link rates are 5 and 1 GB/s per PB,
with 20% reserve held throughout, so usable caps are 8,000,000,000 and
1,600,000,000 B/s at 2 PB and 40,000,000,000 and 8,000,000,000 B/s at 10 PB.
Occupancies `q` are [1,000,000, 900,000, 750,000] ppm (full, 90%, 75%).

At point and receipt page occupancies `p,r` the source bytes per
useful MB are:

```
X = 900*1024 + 100352 + 57600 + 901*512/(6p)
Y = 1801*512/(4r)
```

`X` includes rounded small and bulk values and the private term. Each
512 B sector holds six 80 B version slots with 32 B left, or four 128 B
receipts. Unlike the file probe, this grants dense body storage even
when selector slots go unused. Let `C = F(X+Y)`. Use the [Triad live
bill](triad-service.md) minus the old 200 MB/s point term. Add:

* 200,000 answers/s, **1,000 B useful each**, at three sectors if
  the pair misses P or five cyclic/nine aligned if it hits P.
  180,100 fresh checks/s cost one sector if it misses R and three
  if it hits R. Ranges add 64 MB/s × {1,3}.
* Conversion read `g`, archive write and readback `2(7/3)100(X+Y)`,
  audit `(4H+7C/3)/month`. No audit credit.
* Home read, write and verification `3H/week`. Cold target and
  readback `2(7C/48)/week`. Source reads for a stream of size `D`
  are `(D/4)(3/4 + hit/(6m))/week`, for `m` assigned classes.
  One quarter is affected. When hit, `1/m` of that quarter reads
  `11/12` instead of `3/4`.

Each home helper sends half the home. Split each affected cold line
equally over its three helpers, or two if hit, over many stripes.
When both streams share a line their costs add on the same links.
No cache hit, request sharing, proof CPU, extra guard bytes, real
medium amplification, merge work or pilot cost is modeled here.

## Prechosen masks and worst class

There are 961 prechosen mask pairs `(P,R)` (`P,R` in 1..=31, nonzero subsets
of the five GF(4) affine-plane classes), not chosen after seeing the loss.
Each pair must pay the **worst** of the 5 possible failed-class bills and the
busiest link; `geometry.rs` verifies 16 points, 5 parallel classes, 4 lines of
4, 120 pairs in 5 classes of 24, and the neighbor partition. The census covers
961 × 5 = 4,805 class-mask configurations × 8 screens (2 sizes × cyclic/aligned
× range 1/3). Each configuration is checked at three loads. Threshold
occupancy is the first integer ppm where the worst class fits; the failed
neighbor `q-1` is verified (31,825 individual thresholds; 38,440 threshold
configs, the remainder unaffordable even at full). Across 115,320 occupancy
rows, links have 28,830 cyclic/range-1 cases, **0 misses**, maximum
2,819,397,130 B/s.

## Combined arithmetic results

`all_losses_fit` counts the 961 mask pairs that fit at [full, 90%, 75%]:

| PB | body | range | fit [full,90%,75%] | overlapping at full | min peak B/s at full |
|---:|---|---:|---|---:|---:|
| 2 | cyclic | 1 | [701, 105, 0] | 521 | 7,766,820,443 |
| 2 | cyclic | 3 | [105, 0, 0] | 0 | 7,894,820,443 |
| 2 | aligned | 1 | [0, 0, 0] | 0 | 8,176,420,443 |
| 2 | aligned | 3 | [0, 0, 0] | 0 | 8,304,420,443 |
| 10 | cyclic | 1 | [961, 961, 961] | 781 | 26,957,326,529 |
| 10 | cyclic | 3 | [961, 961, 961] | 781 | 27,085,326,529 |
| 10 | aligned | 1 | [961, 961, 961] | 781 | 27,366,926,529 |
| 10 | aligned | 3 | [961, 961, 961] | 781 | 27,494,926,529 |

Full-occupancy minimizers are the five 4 P / 1 R class splits
`[15,16], [23,8], [27,4], [29,2], [30,1]` in every screen. At 10 PB all 961
pairs survive at all three loads, including 781 overlapping; at 2 PB overlap
shrinks from 521 at full to zero at 90% and no pair survives 75%. The named
split is `p=15,r=16`; all-shared is `p=31,r=31`.

Named placements (occupancy threshold ppm, peak at threshold, peak at failed
neighbor `q-1`, full-occupancy residual B/s, residual per 100 searches):

| PB | body | rng | p,r | first ppm | threshold B/s | q-1 B/s | residual B/s | B/search |
|---:|---|---:|---|---:|---:|---:|---:|---:|
| 2 | cyclic | 1 | 15,16 | 835,251 | 7,999,999,868 | 8,000,001,562 | 233,179,557 | 2,331,795 |
| 2 | cyclic | 1 | 31,31 | 959,330 | 7,999,998,906 | 8,000,000,197 | 50,364,528 | 503,645 |
| 2 | cyclic | 3 | 15,16 | 918,299 | 7,999,999,120 | 8,000,000,522 | 105,179,557 | 1,051,795 |
| 10 | cyclic | 1 | 15,16 | 295,667 | 39,999,944,972 | 40,000,007,894 | 13,042,673,471 | 130,426,734 |
| 10 | cyclic | 1 | 31,31 | 295,016 | 39,999,996,420 | 40,000,058,283 | 12,866,315,820 | 128,663,158 |
| 10 | cyclic | 3 | 15,16 | 297,715 | 39,999,967,791 | 40,000,029,850 | 12,914,673,471 | 129,146,734 |
| 10 | cyclic | 3 | 31,31 | 297,100 | 39,999,978,759 | 40,000,039,757 | 12,738,315,820 | 127,383,158 |
| 10 | aligned | 1 | 15,16 | 297,702 | 39,999,949,277 | 40,000,009,701 | 12,633,073,471 | 126,330,734 |
| 10 | aligned | 1 | 31,31 | 301,790 | 39,999,944,331 | 40,000,003,448 | 12,456,715,820 | 124,567,158 |
| 10 | aligned | 3 | 15,16 | 299,835 | 39,999,983,342 | 40,000,042,909 | 12,505,073,471 | 125,050,734 |
| 10 | aligned | 3 | 31,31 | 303,970 | 39,999,994,028 | 40,000,052,300 | 12,328,715,820 | 123,287,158 |

At 2 PB with 3× ranges the shared cyclic design fails, but the
four/one cyclic split passes at full occupancy. Aligned bodies
fail at both range prices. At 10 PB, the shared design permits slightly
lower occupancy than the split for cyclic bodies, but the split has
the lower full-occupancy peak. Dividing the residual by 100 gives
bytes per search **only if no other omitted work uses that budget**.

## Urgency and boundaries

Put the first 450 GB on the cold target. Its weekly **write** rate
`7C/(48 × week)` exceeds 500 MB/s at both sizes (665,978,802 and
3,341,452,053 B/s). The shared pool also pays for an equal readback;
that second pass does not increase the number of restored bytes. The
home target alone would need another 480,568,458 B/s. This checks
rates, not completion of the first unit in 900 s. No hardware,
latency, independent fault domains or qualification are demonstrated.
