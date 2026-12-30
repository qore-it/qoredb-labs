# Finite controls for Fret allocation and full-ID prefixes

Independent finite controls for [Fret](fret-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/fret/finite.rs),
[`alloc.rs`](../../crates/goals/tests/fret/finite/alloc.rs),
[`owner.rs`](../../crates/goals/tests/fret/finite/owner.rs),
[`replay.rs`](../../crates/goals/tests/fret/finite/replay.rs) and
[`variation.rs`](../../crates/goals/tests/fret/finite/variation.rs).
These compact controls are not a production engine, scale model, hardware
evidence, qualification, promotion or deployment evidence.

## Fixed-prefix allocation and empty choices

For `b=2..5`, `d=1..3`, `n=0..24`, the minimum name cost of `L` reachable
leaves is `least(0)=0`, `least(1)=1` and
`least(L)=b*L-(b-1)*ceil((L-1)/(d+1))` for `L>=2`. `most(n,b,d)` is the
largest `L` with `least(L)<=n`. An independent DP over distributions of `n`
names into exactly `p` nonempty groups maximizes `sum most(n_i,b,d)`.

All 3,600 feasible `(n,p)` cells (`1<=p<=n`) match

```
max L at fixed p = p - 1 + most(n - p + 1, b, d).
```

The 3,600 cells with `p>n` are infeasible, as are `p=0,n>0`. A second DP
allows empty groups explicitly: all 7,500 `(p,n)` cells agree with both the
support-size DP and the closed form. Thus empty groups add no leaves; a newly
discovered prefix contributes one nonempty group and its first leaf while
removing one name from the concentrated pool.

| `b` | `d` | exact `(n,p)>=1` cells | empty-choice cells | suffix-domain cells |
|---:|---:|---:|---:|---:|
| 2 | 1 | 300 | 625 | 15,000 |
| 2 | 2 | 300 | 625 | 15,000 |
| 2 | 3 | 300 | 625 | 15,000 |
| 3 | 1 | 300 | 625 | 15,000 |
| 3 | 2 | 300 | 625 | 15,000 |
| 3 | 3 | 300 | 625 | 15,000 |
| 4 | 1 | 300 | 625 | 15,000 |
| 4 | 2 | 300 | 625 | 15,000 |
| 4 | 3 | 300 | 625 | 15,000 |
| 5 | 1 | 300 | 625 | 15,000 |
| 5 | 2 | 300 | 625 | 15,000 |
| 5 | 3 | 300 | 625 | 15,000 |

## Finite suffix domain

Model a per-prefix suffix alphabet of size `S=0..24`, so each nonempty prefix
has `1<=n_i<=S` and `n<=p*S` is required. Across 180,000 bounded cells,
76,560 are feasible, 103,440 are infeasible, and every feasible optimum is at
most the unbounded maximum. When `S>=n-p+1`, the concentrated allocation is
feasible and the bounded maximum always equals `p-1+most(n-p+1,b,d)`.

A smaller domain can reduce stock: 8,672 feasible cells are strictly below the
unbounded maximum, first at `S=2` (for example `b=2,d=1,n=4,p=2` gives 2
instead of 3). It need not reduce stock: 9,088 feasible cells with
`S<n-p+1` still attain the unbounded maximum by spreading names more evenly.
So the finite suffix alphabet constrains concentration exactly when its cap
prevents the needed concentration and no alternative distribution recovers
the same leaf count.

## Crafted full-ID replay across high prefixes

The full-ID control uses a 128-bit name with a high 32-bit prefix and 96-bit
suffix. Four prefixes are registered in order: active owner A `0x80000000`,
empty prefix `0x90000000`, active owner B `0xa0000000`, and singleton
`0xb0000000`. Initial seeds are ordered by full ID into those high-prefix
groups, with the empty prefix range lying between A and B. Only the active
owners receive bursts; the empty prefix and singleton are checked unchanged
before and after each owner.

For each `b=3..5`, `d=1..3`, each active owner starts with
`1+3*(2d-1)` full seed leaves built from increasing suffixes at spacing 64
(>= `4b`). Four right siblings are opened at original full-leaf indices
decreasing by `2d-1`, giving vacancies spaced `2d` leaves apart. The rightmost
vacancy is then filled from the full leaf `d` steps left by `b-1` fresh IDs
whose suffixes lie strictly between the target's original first and second
minima. Every fill is a right-distance-`d` tie carry (the left vacancy is
equally near), crosses `d` cuts, changes exactly `d+1` slots, and leaves the
original minimum in place.

| `b` | `d` | seed full leaves | final leaves | fills | changed/fill | fill changed/owner | both owners |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 3 | 1 | 4 | 8 | 2 | 2 | 4 | 8 |
| 3 | 2 | 10 | 14 | 2 | 3 | 6 | 12 |
| 3 | 3 | 16 | 20 | 2 | 4 | 8 | 16 |
| 4 | 1 | 4 | 8 | 3 | 2 | 6 | 12 |
| 4 | 2 | 10 | 14 | 3 | 3 | 9 | 18 |
| 4 | 3 | 16 | 20 | 3 | 4 | 12 | 24 |
| 5 | 1 | 4 | 8 | 4 | 2 | 8 | 16 |
| 5 | 2 | 10 | 14 | 4 | 3 | 12 | 24 |
| 5 | 3 | 16 | 20 | 4 | 4 | 16 | 32 |

Openings each change one slot in the new singleton. Both active owners use
the same suffix layout and hence report identical occupancy, leaf shapes and
changed slots while their full IDs remain disjoint. The empty prefix has no
leaves, no suffix extremes and rejects lookups; active and singleton inserts
never alter it. Suffix extremes are conditional on prefix: active owners
share minimum 0 and the same maximum below `2^96-1`; the singleton uses
`2^96-1`; the empty prefix has none. Gap embedding checks initial spacing
64, fresh offsets 0..32, opening offset 32, prefix/suffix widths and fit in
128 bits.

## Optional finite cut-pair variation

For the same 9 `(b,d)` grids, four disjoint adjacent full-leaf cut pairs are
embedded into separate intervals, giving `2^4=16` histories per grid. All
other old keys and all future fresh coordinates are kept fixed. Across all
144 histories every fresh insertion still takes the same right-tie target,
changes exactly `d+1` slots and crosses `d` cuts; all 16 cut-minimum vectors
per grid are distinct (1,296 total changed slots). This is a finite lower
check that conditional cut coordinates can vary without changing future
moves, not a full Clamp advice-width count.

## Limits

Allocation is exhaustive only on `b=2..5`, `d=1..3`, `n<=24`, `p<=24` and
suffix caps `0..24`, using `most(n_i,b,d)` as the per-prefix oracle rather than
re-enumerating Pitch microstates. The full-ID replay and pair variation are
explicit finite witnesses on `b=3..5`, `d=1..3` at fixed prefix/suffix widths,
not a proof beyond that grid. Key space is opaque rank order within each
prefix; no hot buffer, byte layout, hardware timing, workload frequency or
scale arithmetic is modeled.
