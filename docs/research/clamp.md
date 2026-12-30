# Clamp: the same history can exhaust either memory or transfer

**At 2 PB, bandwidth allows at most 18 slots per leaf on this grid.
Routing needs at least 19.** This is for one resident nondecreasing
route to a single leaf, a full scan of the name lane on each fresh
check, and isolated checked updates with an old parity read. It
does not assume that the two resources peak on unrelated workloads.
Even if we allow different exact separators in the gaps, the best
rate not excluded by the memory test is **8,005,186,712 B/s**, above
the usable 8 GB/s.

[Plan](clamp-protocol.md) · [Count and price](../../crates/goals/tests/clamp/joint.rs) ·
[Small histories](../../crates/goals/tests/clamp/small.rs) ·
[Thimble](thimble.md) · [Replay](shuttle-replay.md)

## Make cuts informative without changing any future insertion

Keep [Pitch](pitch.md)'s two scopes, right ties, rank order, addresses
and capacities. In each scope, for each of its original `F` full seed
leaves except the last, pair that leaf's largest old key with the
following leaf's smallest old key. This uses `k=F−1` disjoint pairs.
A full leaf has distinct first and last members. A singleton can be
the second half of one pair but never starts another. The future
gaps are **inside** full leaves, not between these pairs.

Keep all unpaired old and all new coordinates fixed. In sorted order
allocate each pair its own interval containing `2^z` disjoint pairs
of adjacent integers. With `n,t` old and fresh names in this scope use

```
z = floor(log₂(floor((2^128−1−n−t)/(2k)))).
```

This reserves more space than required, even counting the old pair
members again. The order of all keys is unchanged for every choice.
Thus every old construction, insertion gap, movement and stock count
still works. A one-page route has to send `x` to logical leaf `i`
and `x+1` to `i+1`. Monotonicity fixes that transition **exactly**.
It cannot also put the same transition at another coordinate. Even
if the route is unconstrained on misses apart from monotonicity, a
single state covers only one assignment of all pairs. Sum `kz` bits
across scopes **before** rounding up to bytes. Grant page addresses,
all computation, the physical permutation and the reverse index.
Every other history-dependent input to routing counts toward the
same 2,048 GB. This is for a fixed placement by rank, not arbitrary
offline regrouping as in [Cleft](cleft.md).

If the rule must implement exactly the leaf minima even on misses,
instead vary every noninitial minimum independently. Use `k=L−1` and
`k` rather than `2k` in the denominator. This second family of
histories gives the same movement bill. Do not add the two counts.
The small test replayed 234 different assignments over 12 grids.
The future IDs did not change, 3,852 slots changed and all required
cut vectors differed within each grid. With a gap the same cut 2
can serve both `(0,2)` and `(1,3)`; adjacency matters.

## Price before paying for the route itself

Use the same [service envelope](thimble.md), granting the cheapest
old protection and checked tape growth separately. Store `24bL`
old membership bytes across `L` leaves and `96N` old answer bytes.
Add `96(T−h)` new answer bytes with protection and readback. On top
of the fixed duties, the remaining weekly transfer in this relaxation is

```
16 b T + c · 24 (d+1)(T−h)
```

The first term is **one direct read** of the target's occupied names
per fresh ID, even under loss. No ordinal, movement input, hit,
read amplification, route renewal, seal, search or journal charge.
`c=7` means two copies and one parity written and read back, plus
one old parity input. `c=6` even waives that read. No rounding up to
an aligned unit. `h=0` drains; `h=H` leaves one final hot day.
Reusing a read, combining parity updates, omitting parts of a slot or
answering a negative without the lane changes this price.

| 2 PB minimum B/s after the memory screen | Seven, drain | Six, drain | Seven, final day | Six, final day |
|---|---:|---:|---:|---:|
| Arbitrary gap cuts | 8,005,186,712 | 7,992,219,512 | 7,981,986,892 | 7,970,872,149 |
| Exact minima on misses | 8,031,572,596 | 8,014,282,996 | 8,004,050,376 | 7,989,230,719 |

These are minima of lower screens, **not** feasible costs. At 18/2
(`b/d`), 7,998,878,955 B/s fits but even one route needs
2,170,757,120,407 B. At 19/1 the bound drops to 2,022,972,839,978 B,
but the bill rises to 8,034,833,841. At the best remaining 20/2
the information bound is 1,975,209,449,006 B. A changed unit at
that stock and read price could cost **22 B**, not 23
(7,997,622,512 vs 8,001,404,612). The current unit is 24 B.
Even the six-transfer concession still excludes the exact-minimum
rule on drain. One hot day cannot be spent anew each week.

## Can more capacity or a larger radius avoid the gap?

The main `b=4…32,d=1…6` grid gives 174 witnesses. Forty prices
pass before routing; none of the 79 not excluded by the paired memory
bound passes seven-transfer drain. Extending through `b=128,d=10`
gives 1,250 witnesses and the same best surviving price.

* For `b≥129`, start in increasing order and insert at the low end.
  The first leaf has at least 129 members throughout, even if a
  single huge leaf still has room. Scanning only 129 names plus
  the baseline and tape already costs 8,027,024,312 B/s with **no**
  membership stock or update charge.
* For `4≤b≤128,d≥11`, use a different ordered trace. Finish filling
  any initial last leaf. On each cycle add a new largest name to
  open the last leaf. Fill it with `b−1` offers targeted
  `min(d,number of full leaves)` positions to its left, each between
  that target's two smallest keys. The vacancy is unique. All leaves
  are full again. The finite insertion order can be relabeled by
  final ranks in advance; no infinite integer gap is needed. Count
  only complete cycles, give away opening and partial-cycle scans
  and changes, keep just dense old stock. Even at 12 cells per fill
  the minimum is 8,075,344,401 B/s. Unlike the main witness, this
  requires applying the specified order, not arbitrary flush order.
* Smaller leaves already fail [Cleft](cleft.md)'s independent
  single-page route test. At 10 PB the first grid is excluded by
  memory, not rate. Extending the grid leaves 297 pairs not excluded
  by either of these necessary tests, not proof of a scalable index.

**Decision:** stop changing just the radius, page size or predictor.
Change what bytes are independently renewed, what the lookup can
infer, or where the route is read. Pay for all dependent reads and
survival. Neither a new address format nor a device is qualified.
