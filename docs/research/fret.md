# Fret: what the high bits buy and what they split apart

**A longer prefix does not just shorten a record.** It also creates
more places where a single member needs its own leaf. At 2 PB, 28
slots and radius two, moving from 32 to 40 high bits saves one more
byte per suffix but raises the largest tested old leaf count from
195 billion to **1.65 trillion**. Both histories still incur two
old moves per fresh name for the entire week.

[Plan](fret-protocol.md) · [Cases](fret-finite.md) ·
[Population code](../../crates/goals/tests/fret/population.rs) ·
[Service](notch.md) · [Replay](spool-replay.md)

## Exact stock ceiling without a future constraint

An owner is a nonempty `(scope, h-bit prefix)` range. Divide it
into ordered leaves with `b` slots and use [Pitch](pitch.md)'s
radius `d` **inside** that range. Nothing can spill into another
prefix. An empty prefix occupies no leaves; knowing that it is
empty is a separate discovery obligation.

Let `most(n)` be Pitch's maximum leaf count for `n` distinct names.
For `p` nonempty owners in a scope with `n` names the exact maximum
is

```
p − 1 + most(n − p + 1).
```

To see why, give one initial name to each owner. Beyond that, `x`
additional leaves require at least

```
f(0) = 0
f(x) = bx − (b−1) floor((x−1)/(d+1))   for x > 0.
```

This is the [first-leaf correction](pitch.md#why-the-first-leaf-matters)
in another form. Combining the extra leaves of two owners never
increases the minimum additional names: the sum of the floors is
at most the floor for the sum. Thus no distribution beats one
large owner and `p−1` singletons. That allocation attains the bound
if `n−p+1` fits the suffix alphabet. With no fixed `p`, take
`min(n,2^h)` because removing one name from the large owner can
lose at most one leaf. Apply separately in each scope.

The [finite allocation check](fret-finite.md) matched 3,600 nonempty
and 7,500 empty-choice cells. A small suffix alphabet sometimes
lowers the maximum (8,672 of the bounded cases), but need not do
so. Here `h≤64`, so even the most concentrated tested scope fits.
No claim about future occupancy or width follows from that.

## Reachable stress with a full week of moves

Keep 1,351 and 450 positions per 1,801-position frame in two scopes.
For a scope with `n` old names and `t` new names partition the new
work into `K=ceil(t/(b−1))` working paths. Only the last path can be
short. For `k` paths in one active owner, initially budget

```
start(k) = b (1 + (2d−1)k) + k + 1
```

names. This seeds full leaves, opens one nonworking singleton
after the first and then `k` working singletons at distance `2d`
from their predecessors. With `e` additional old names in that
owner set

```
P = 1 + k + floor(e/(bd+1))
F = floor((start(k)+e−P)/b).
```

Build `F` full leaves by increasing IDs, then open `P` singletons
in descending order of original leaf index. Between the early
openings leave `d` original leaves and between working openings
`2d−1`. Add the final fewer than `b` names to the first opening.
This is [Pitch's right-tie construction](pitch.md#a-simultaneous-construction).
The required old keys, unused coordinates and future insertion
gaps fit inside each suffix range. No working path needs the
nonworking opening to stay partial.

Try active-owner counts `A=1,2,4,…` through the largest feasible
count, including that last count, bounded by `K`, `2^h` and the
old-name budget. Choose 0, a quarter and half the old names for
singletons, clipped to free prefixes and remaining stock, deduplicating.
Divide working paths and extra old members evenly over the active
owners, awarding each remainder to the first owners. Only three
distinct group sizes need evaluating. All combinations between
scopes are legal. These choices cover **115,113,774** pairs of
allocations at 2 PB and **110,554,014** at 10 PB across 23,790
geometries at each size. At zero prefix bits every population agrees
with the earlier two-scope calculation.

## Conditional routing information

Give away every owner identity, leaf address and all computation.
With `L=F+P` leaves inside an active owner, the exact-minimum rule
must distinguish `j=L−1` noninitial cuts. In sorted order give every
such minimum a dedicated interval of

```
C = floor((2^(128−h) − 1 − n_owner − k(b−1))/j)
```

possible values. Even reserving fixed coordinates for every old
and future name, including those we will vary, these intervals fit.
Varying the first name of each noninitial leaf changes its exact
transition point. It doesn't change any insertion rank, neighboring
order or working path. Thus one resident state cannot serve two
such assignments for all possible queries.

If any monotone separator in a gap suffices, instead use `j=F−1`
disjoint adjacent pairs, with denominator `2j`, as in
[Clamp](clamp.md#make-cuts-informative-without-changing-any-future-insertion).
Both counts ignore singletons and the first cut. Each contributing
owner needs at least `j log₂ C` bits in the product count. Sum
over owners and scopes before rounding up to bytes; the program
rounds logarithms **down** in units of 1/65,536 bit by normalized
integer squaring. Rounding a mantissa down at any step only lowers
the reconstructed log. Tests compare 4,064 small powers to exact
integer bit lengths and check all 128 binary shifts.

| 2 PB, `b=28,d=2` | No-week ceiling, leaves | Largest tested burst stock, leaves | Exact route floor B | Flexible cut floor B |
|---:|---:|---:|---:|---:|
| 24 bits | 188,791,754,722 | 186,880,798,933 | 2,133,199,481,531 | 1,430,592,145,566 |
| 32 bits | 196,897,799,084 | 194,986,843,296 | 2,057,153,670,838 | 1,369,843,976,147 |
| 36 bits | 318,965,290,655 | 317,054,334,865 | 1,965,070,423,222 | 1,308,079,579,859 |
| 40 bits | 2,079,350,771,576 | 1,652,965,711,359 | 1,872,987,175,606 | 1,246,315,183,571 |

Each column is a **different maximum**, not numbers to add. Every
burst population pays the same fresh slot visits. A fixed geometry
must handle all of them. For example, the 32-bit maximum exact-count
witness has 192,756,429,824 leaves, not 194,986,843,296. An initial
whole-bit-per-cut relaxation gave only 2,042,334,000,000 B for the
largest such lower bound. Keeping fractional information excludes
that configuration against 2,048 GB. The comparison does not rule
out changing the placement rule, partially resident routing or
paying an adaptive read.
