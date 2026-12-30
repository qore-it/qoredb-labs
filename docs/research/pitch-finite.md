# Finite controls for Pitch vacancy spacing and growth

Labs `36c60c4e`, 2026-12-30. Independent finite control for
[Pitch](pitch-protocol.md) and [Shuttle](shuttle-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/pitch/finite.rs) with
[`model.rs`](../../crates/goals/tests/pitch/finite/model.rs),
[`scope.rs`](../../crates/goals/tests/pitch/finite/scope.rs),
[`grid.rs`](../../crates/goals/tests/pitch/finite/grid.rs),
[`leaves.rs`](../../crates/goals/tests/pitch/finite/leaves.rs) and
[`vacancies.rs`](../../crates/goals/tests/pitch/finite/vacancies.rs).
See [Pitch](pitch.md) for the analytic bound and the `QOREDB_PITCH` scale rows.

These are exhaustive abstract finite enumerations, not a proof outside the
listed grids, not a workload frequency and not hardware, qualification,
promotion or deployment evidence.

## Model and exhaustive comparison

Ordered leaves have capacity `b`, cuts equal to current leaf minima, and
route a key to the greatest cut not above it, defaulting to the first leaf
for keys below every cut. A cold insertion uses free room in the target; if
the target is full, it uses the nearest partial leaf within `d` leaf steps
(right on ties), carrying the maximum right or minimum left and replacing
one slot per full leaf, with the incoming name passed instead of rewriting
a slot when it is itself the extreme. With no partial in range it creates
an immediate right sibling and carries to it. Leaf intervals are sorted;
physical slots inside a leaf are unsorted and arbitrary. Each occupancy
class keeps a representative, and every rank transition is additionally
checked against a mirrored-slot copy.

The grid is `b=2..5`, `d=1..3`, `n=0..24`. Each expanded state checks partial-leaf
separation by at least `d` full leaves, sorted leaf intervals, no duplicate
or lost name, every member lookup, and every interior and exterior miss gap
(`n+1` gaps, including below-minimum and above-maximum). Actual cold rank
insertions are compared with independent occupancy-vector transitions,
including transition kind, direction, distance, destination and tie choice.
The rank targets cover every leaf at each state.

Across all 12 grids there were 4,392 deduplicated occupancy states, 69,345
rank transitions and mirrored-slot checks, 65,908 member checks and 69,345
gap checks, with zero invariant, lookup or transition mismatches. Observed
carries: 13,068 left, 29,193 right, 8,343 equal-distance ties resolved right,
15,678 births, and 16,231 passed-incoming transitions (10,236 carries and
5,995 births). Maximum changed slots was `d+1` for every grid (`2,3,4` at
`d=1,2,3`), maximum crossed cuts was `d`, and maximum births on one path
was 15. There were 3,410 states with unsorted physical slot order; states
with first, last and both-end partial leaves were observed (30, 2,129 and
30 respectively). The first leaf is partial only in a one-leaf scope.

| `b` | `d` | states | rank transitions | left carries | right carries | ties right | births | max changed slots | max births/path |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 1 | 1,432 | 22,621 | 3,808 | 7,910 | 2,710 | 7,177 | 2 | 15 |
| 2 | 2 | 428 | 6,895 | 1,840 | 2,657 | 226 | 1,622 | 3 | 13 |
| 2 | 3 | 236 | 3,768 | 1,060 | 1,626 | 182 | 740 | 4 | 13 |
| 3 | 1 | 914 | 14,411 | 2,193 | 6,397 | 2,640 | 2,978 | 2 | 11 |
| 3 | 2 | 242 | 3,833 | 1,020 | 1,686 | 126 | 611 | 3 | 9 |
| 3 | 3 | 138 | 2,137 | 585 | 1,027 | 102 | 295 | 4 | 9 |
| 4 | 1 | 431 | 6,846 | 876 | 3,398 | 1,452 | 1,128 | 2 | 8 |
| 4 | 2 | 131 | 2,040 | 512 | 967 | 60 | 266 | 3 | 7 |
| 4 | 3 | 82 | 1,272 | 324 | 654 | 60 | 134 | 4 | 6 |
| 5 | 1 | 220 | 3,484 | 370 | 1,839 | 755 | 511 | 2 | 7 |
| 5 | 2 | 83 | 1,258 | 295 | 616 | 15 | 144 | 3 | 5 |
| 5 | 3 | 55 | 780 | 185 | 416 | 15 | 72 | 4 | 5 |

## Max leaves and real slack

The first formula checks spacing alone: for `n>=1`, the maximum
`L>=1` satisfying

```
b*L - (b-1)*ceil(L/(d+1)) <= n
```

with `L=0` at `n=0`. It counts at most `ceil(L/(d+1))` partial leaves
(including the ends) and gives each partial leaf deficit at most `b-1`.

For every `n=0..24` and every grid, actual reachable maximum `L` is at or
below the formula. The formula is **not tight**: of 300 cells, 223 are
tight and 77 have real slack, always exactly one leaf in this cap. The
largest actual-minus-formula min-`n` gap for a leaf count is larger (up to
4). Examples: `b=2,d=1` is slack at `n=4,7,10,13,16,19,22` (formula one
leaf above actual); actual first reaches `L=3` at `n=5` versus formula
minimum 4. `b=5,d=1` is slack at 12 cells; actual first reaches `L=3,5,7`
at `n=11,17,23` versus formula minima `7,13,19`. At `b=5,d=2,n=24`
formula allows `L=7` (minimum `n=23`) but the enumeration reaches only
`L=6`. Once `L>=2`, replace `ceil(L/(d+1))` by `ceil((L−1)/(d+1))`
because only the leaves after the first may be partial. The corrected
[bound](pitch.md) agrees with **all 300** maxima. The table retains
the original spacing-only comparison.

| `b` | `d` | tight cells | slack cells | actual max at cap | formula max at cap |
|---:|---:|---:|---:|---:|---:|
| 2 | 1 | 18 | 7 | 16 | 16 |
| 2 | 2 | 21 | 4 | 14 | 14 |
| 2 | 3 | 22 | 3 | 14 | 14 |
| 3 | 1 | 15 | 10 | 12 | 12 |
| 3 | 2 | 19 | 6 | 10 | 10 |
| 3 | 3 | 21 | 4 | 10 | 10 |
| 4 | 1 | 13 | 12 | 9 | 9 |
| 4 | 2 | 19 | 6 | 8 | 8 |
| 4 | 3 | 22 | 3 | 7 | 7 |
| 5 | 1 | 13 | 12 | 8 | 8 |
| 5 | 2 | 19 | 6 | 6 | 7 |
| 5 | 3 | 21 | 4 | 6 | 6 |

## Counterexample: ignoring an available vacancy

At `b=2,d=1`, insert three increasing cold ranks. The reachable occupancy
is `[2,1]`; the fourth key rank 1 routes to full leaf 0, which has partial
leaf 1 at distance 1. The rule carries the maximum right, producing `[2,2]`
with 2 changed slots and 1 crossed cut. If the full target ignored that
neighbor and made a new right sibling, the result would be `[2,1,1]`: its
partials at indices 1 and 2 have 0 full leaves between them, violating
`d=1` separation, and it uses one extra leaf. This is a reachable-state
counterexample to ignoring available vacancy.

## Regular `2d+1` vacancies and repeated fills

Increasing insertions build `1+3*(2d)` full leaves: `7,13,19` for
`d=1,2,3`. Opening right siblings targets old full leaves in decreasing
index every `2d` leaves: `[6,4,2,0]`, `[12,8,4,0]`, `[18,12,6,0]`. The
resulting four partial leaves are at spacing `2d+1` in leaf indices
(`2d` full leaves between them): `[1,4,7,10]`, `[1,6,11,16]`,
`[1,8,15,22]`, with each partial holding one name.

From the rightmost vacancy, target the leaf `d` positions left and insert
`b-1` keys between the target's original first and second smallest names.
Each step is a right carry of distance `d` to the vacancy, changes exactly
`d+1` slots and crosses exactly `d` cuts; every inserted key lies between
the original first and second smallest, and the target keeps its original
minimum. After `b-1` steps the vacancy is full and total changed slots are
`(b-1)*(d+1)` (for `b=5,d=3`: four steps, `4` changed slots each, `16`
total). All 12 `(b,d)` constructions passed. Repeat with spacing `2d`
by reducing the opening step to `2d−1`. Each fill now has an equally
near vacancy to the left. All 12 additional cases take the right tie
and preserve the same changes, order and lookups.

## Limits

Exhaustive only on `b=2..5`, `d=1..3`, `n<=24`, cold insertions. Occupancy
classes are deduplicated to one representative; mirrored physical-slot
order is checked on every rank transition, not every permutation. Key
space is rank-abstract opaque order; no 16-byte name encoding, byte layout,
hot mutation, hardware timing, workload frequency, scale arithmetic or
qualification is modeled. The max-leaf enumeration is empirical to
the cap only. The regular
vacancy construction and counterexample are explicit finite witnesses, not
reachability beyond the stated grid.
