# Exact finite checks for two-sided candidate lists

Control for [Tandem](tandem-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/tandem/finite.rs) with
[`equality.rs`](../../crates/goals/tests/tandem/finite/equality.rs) and
[`examples.rs`](../../crates/goals/tests/tandem/finite/examples.rs).
Synthetic exhaustive checks only; no hardware, release or deployment claim.

## Model and bound checked

For a fixed advice state on `n` IDs and `n` chronological handles, every
ID nominates `f` pages and every handle `r` pages. A permutation
`ID -> handle` is covered when each pair can be placed on a page in the
intersection of its two lists, with at most `b` entries per page. The
oracle enumerates every permutation and uses a capacity-aware DFS over
the intersection choices, so coverage is a feasible placement count K,
not merely pairwise overlap.

Fix one actual page per handle (`r^n` choices). Capacity `b` implies
that in the resulting bipartite graph each ID has degree at most
`f*b`; Brégman's permanent bound gives at most
`((f*b)!)^(n/(f*b))` matchings per fixed choice. Thus

```
K <= r^n * ((f*b)!)^(n/(f*b))          (handle choices fixed)
K <= f^n * ((r*b)!)^(n/(r*b))          (ID choices fixed)
```

The code checks both exact integers with checked `u128` powers only on
shapes divisible by `f*b` and `r*b` (all listed grids qualify); no
overflow or fractional exponents occur. At `f=r=1` this reduces to the
[Page Colours](page-colours.md) cover maximum `(b!)^(n/b)`: the n=2 and
n=4 exhaustive rows have max covered 2 and 4 respectively. Lists are
enumerated at exact sizes; the bound covers "up to" sizes by padding a
shorter list with a private page used nowhere else.

## Exhaustive grids

All nondecreasing multisets of `f`-subsets (IDs) and `r`-subsets
(handles) over the fixed page universe are paired; ID/handle label
symmetries are collapsed and weighted back by multinomial counts, so
`labeled_states` is the full labeled count. Each state checks every
`n!` permutation. Across 7 grids: **26,062 states**, **2,409,057
labeled states**, **622,496 permutation checks**, and **0 bound
violations**.

| n | b | f | r | pages | states | labeled states | checks | max K | handle bound | ID bound | tight handle/ID | full-cover classes (labeled) |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 2 | 1 | 1 | 4 | 100 | 256 | 200 | 2 | 2 | 2 | 4 / 4 | 4 (4) |
| 4 | 2 | 1 | 1 | 4 | 1,225 | 65,536 | 29,400 | 4 | 4 | 4 | 6 / 6 | 0 (0) |
| 4 | 2 | 2 | 1 | 4 | 4,410 | 331,776 | 105,840 | 24 | 24 | 64 | 6 / 0 | 6 (36) |
| 4 | 2 | 1 | 2 | 4 | 4,410 | 331,776 | 105,840 | 24 | 64 | 24 | 0 / 6 | 6 (36) |
| 4 | 2 | 2 | 2 | 4 | 15,876 | 1,679,616 | 381,024 | 24 | 384 | 384 | 0 / 0 | 1,242 (45,630) |
| 4 | 2 | 2 | 1 | 2 | 5 | 16 | 120 | 24 | 24 | 64 | 1 / 0 | 1 (6) |
| 2 | 1 | 2 | 1 | 3 | 36 | 81 | 72 | 2 | 2 | 4 | 3 / 0 | 3 (6) |

"tight" counts equivalence classes attaining the corresponding bound;
where the bound exceeds `n!` (for example 384 at `n=4`) equality is
impossible. Full-cover classes cover all `n!` permutations.

## Tight equality layouts

With `r=1` and `n` divisible by `f*b`, partition the members into
`n/(f*b)` blocks of `f` pages: every ID in a block nominates all `f`
pages, and for each page `b` handles nominate that single page. All
within-block bijections fit with exact page load `b`, and no cross-block
pair does; K is `((f*b)!)^(n/(f*b))`, equal to the handle-choice bound.
The symmetric construction with `f=1` (handles nominate blocks of `r`
pages, IDs one page each) attains the ID-choice bound. Brute-force
counts match both formulas in all 10 checked rows:

| n | b | wide/f or r | tight side | pages | blocks | K = bound | bound strictly below n! |
|---:|---:|---:|---|---:|---:|---:|:---:|
| 4 | 2 | f=2 | handle | 2 | 1 | 24 | no |
| 8 | 2 | f=2 | handle | 4 | 2 | 576 | yes (576 < 40,320) |
| 4 | 2 | f=1 | handle | 2 | 2 | 4 | yes (4 < 24) |
| 6 | 2 | f=3 | handle | 3 | 1 | 720 | no |
| 2 | 1 | f=2 | handle | 2 | 1 | 2 | no |
| 4 | 2 | r=2 | ID | 2 | 1 | 24 | no |
| 8 | 2 | r=2 | ID | 4 | 2 | 576 | yes (576 < 40,320) |
| 4 | 2 | r=1 | ID | 2 | 2 | 4 | yes (4 < 24) |
| 6 | 2 | r=3 | ID | 3 | 1 | 720 | no |
| 2 | 1 | r=2 | ID | 2 | 1 | 2 | no |

The non-tight bound on the other side remains valid in every row
(for example at n=8, f=2, r=1: K=576, handle bound 576, ID bound 4,096).

## Covering all assignments

For `n=8, b=2, f=2, r=1`, fix the handle pages in pairs. Record
only which four IDs belong in the first two pages. Over the 40,320
permutations the encoder used exactly **70** masks, 576 assignments
each. Every pair was placed and checked. Since one state cannot cover
more than 576 permutations, this is also a minimum-size cover.

For `n=4, b=2, f=2, r=1` over pages `{0,1}`: IDs must all nominate
`{0,1}`; there are 16 labeled handle assignments in total. Exactly 6
labeled advice states cover all 24 permutations (the six choices of
which two handles nominate page 0, the block layout above), collapsed
to 1 class under handle relabeling. This is the tight n=4 instance.

## Witnesses and weaker counts

* **Overlap is not sufficient.** `n=2, b=1, f=2, r=1`: IDs both nominate
  `{0,1}`, handles both nominate `{0}`. Every ID-handle pair overlaps
  on page 0, but capacity 1 cannot hold both entries, so K=0.
* **Naive list product fails.** On the tight `n=4, b=2, f=2, r=1`
  layout, K=24 while the product of per-slot list lengths is
  `f^n r^n = 16`.
* **Ignoring capacity in the degree fails.** Using degree `f` instead
  of `f*b` gives `r^n (f!)^(n/f) = 4`, below K=24 on that layout.
* **Dropping the choice factor fails.** For `n=4, b=2, f=1, r=2` with
  IDs `{0,0,1,1}` (pages) and handles all `{0,1}`, K=24 while
  `((f*b)!)^(n/(f*b)) = 4` omits the `r^n = 16` handle choices.

## Limits

Exhaustive over the listed small grids and fixed page universes only;
this supports the general proof rather than replacing it. Counts are
combinatorial feasibility counts, not page bytes, timing, qualification
or deployment evidence.
