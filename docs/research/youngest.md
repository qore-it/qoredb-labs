# Even an unordered directory has to remember some history

**One sector write per member is not enough in the tested model.**
With arbitrary grouping, an offline planner and even the unordered
set of names for free, one-write placement for all 230-day histories
would need at least **2.4505 TB** of resident routing information.
At 2.048 TB some history forces at least **291,505,782,749** members
to be written again. This concerns the membership index, not
rewrites of immutable event bodies.

[Plan](youngest-protocol.md) · [Counting code](../../crates/goals/tests/youngest/moment.rs) ·
[Small histories](../../crates/goals/tests/youngest/finite.rs) · [Replay](shoal-replay.md)

## What a member on its final page tells us

Unlike [Run Labels](run-labels.md) a query need not recover an
arrival date. Unlike [Shoal](shoal.md) there are no fixed identity
shards. Let `N=mD` distinct names arrive in `m` cohorts of `D`
each. At each intermediate checkpoint at most `H` remain outside
the cold index; the final index is drained. The route names **one**
page for any member before reading storage. Charge all
history-dependent inputs to this function, including any seeds,
program, model or ordering. A nonmember's result is unrestricted.

Every sector output counts all the entries it contains, including
ones at unchanged addresses. No name can have been written before
arrival. Consider a name written exactly once, in a final page
whose youngest member arrived `g` cohorts later. It had to stay
pending for at least `g` checkpoints. Consequently the sum of
these lags over once-written members is at most `H(m−1)`. This is
one shared allowance, not `H` per shard. Let `R` count distinct
members written more than once. For any positive integer `L`:

```
score = sum over all names of max(0, L−g)
score ≥ L(N−R) − H(m−1).
```

The right side discards all credit from rewritten names. Each of
those contributes at least one additional entry output, regardless
of how many times it actually moved.

## Count histories, not just pages

Fix the unordered names. There are `A=N!/(D!)^m` possible assignments
to cohorts. A fixed advice string fixes the partition into pages
even if the decoder knows the set. With `b=21` and `P=N/b` full
pages, weight each assignment by `2^score`. Drop the constraint
on equal counts **only in the upper bound**. On a page of `j`
members, condition on the latest cohort `y` starting at zero:

```
S_y = sum(g=0..y) 2^max(0,L−g)
Z_j = sum(y=0..m−1) [S_y^j − (S_y−2^L)^j].
```

The subtraction excludes the case where nobody is that young.
Thus at most `Z_b^P / 2^(L(N−R)−H(m−1))` assignments can use that
advice and rewrite at most `R` members. With `B` bits of advice,
multiply by `2^B` and require the result to reach `A`. Equivalently:

```
L(N−R) ≤ B + H(m−1) + P log₂ Z_b − log₂ A.
```

The test maximizes the necessary floor over `L=1..20`. It normalizes
each power by `S_(m−1)^b`, rounds the positive term up and the
subtracted term down in units of `2^-40`, then uses the [directed
log intervals](../../crates/goals/tests/folio_pilot/logs.rs).
Factorial logs are bounded by the integral and the integral plus
half the last log. The first advice bit count not excluded by this
calculation and the preceding count were both tested. No claim
that these moments are optimal or construct a decoder.

**Slack.** The `S_y` are distinct integers. Extend the sum to
every integer from `2^L` through `S_(m−1)`. Cancellation at offset
`2^L` leaves at most `2^L` powers. The trivial bound also leaves at
most `m`; hence `Z_j ≤ min(m,2^L) S_(m−1)^j`. For up to `p` nonempty
pages of arbitrary loads the product is at most
`min(m,2^L)^p S_(m−1)^N`. This weaker expression still rules out
one-write placement at the 2 PB reference down to 50% occupancy
(at least 2,282,699,615,744 B of routing). It does not charge the
extra storage or audit.

**Optional static cost.** Remove the gift of the member set and
restrict a full layout to exactly `P` possible page labels. For
each fixed program, uniform independent identifiers fill every
page exactly with probability at most `N!/(P^N (b!)^P)` by
arithmetic–geometric mean on the page probabilities. Conditioning
on distinct 128-bit names loses less than one bit on this grid.
For each successful set the chronological bound still applies,
so multiply probabilities, not memory budgets. This is the
[Folio](folio.md) occupancy constraint, not a second charge on a
free-name decoder or an unrestricted sparse address space.

## Checks and limits

The finite control enumerated 5,143 balanced labelings over six
shapes, all pending capacities from zero to one cohort and every
subset allowed to wait for the final page. Other names can use
temporary singleton pages. For two pages each containing one
early and one late name, allowing zero, one or two pending names
requires two, one or zero rewrites. Independent enumeration of
single-page assignments checked all 168 small `(m,b,L)` moments.

Use the full days below each cold-stock checkpoint, trimming three
names per day for complete pages. Still grant all 15,560,640,000
pending slots. The table uses the free unordered set and one or
four complete copies sharing 2,048 GB. Percentages are **lower**
bounds rounded down, not expected traffic.

| Days | One-write advice floor, bytes per copy | Members rewritten at least once, 1 / 4 copies |
|---:|---:|---:|
| 90 | 734,809,914,877 | 0% / 14.29% |
| 230 (2 PB reference) | 2,450,511,045,471 | 8.14% / 51.35% |
| 365 | 4,337,791,428,858 | 32.70% / 61.52% |
| 1,156 (10 PB reference) | 17,293,689,578,061 | 65.92% / 74.52% |
| 4,096 | 75,109,308,736,546 | 78.41% / 80.55% |
| 16,384 | 360,994,265,103,412 | 83.27% / 83.75% |

At 230 days the levelized index output floor at 180,100 names/s
is 4,748,658 B/s for one copy of the route or 6,645,896 B/s for
four. A triangle write and check would cost 22,160,404 or
31,014,178 B/s. These are **cumulative** obligations divided by
the reference duration, not work forced in the last week. Do
not add them to the [shard floor](shoal.md), which already
charges first writes. Adding the optional static constraint raises
the 230-day rewrite floors to 9.82% and 53.84% respectively.

**Decision:** a more succinct route can still matter, but even
unrestricted grouping cannot promise no rewrites at this budget.
The bound alone does not exclude a paid amount of relocation.
Allowing more probes, sub-sector changes, external address
information, a different wait budget or more routing memory changes
the problem. No timing, operating capacity or qualification follows.
