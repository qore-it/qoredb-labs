# Ferry: can one index rewrite make the location permanent?

**Not indefinitely with fixed routing memory.** Let new request names
wait in an arrival index and move each at most once, in batches of
consecutive days. Varying the batch sizes matters: at 230 full cold
days the best regular interval already needs **2.503 TB**, but the
variable-interval counting floor is **1.767 TB** for literal pages.
That leaves a question at 2 PB, not a usable index. At 1,156 days even
grouping an entire day for free inside a target needs **5.654 TB**.
The total allowance is 2.048 TB, including everything else.

[Protocol](ferry-protocol.md) · [Calendar solver](../../crates/goals/tests/ferry/calendar.rs) ·
[Finite checks](../../crates/goals/tests/ferry/finite.rs) · [Replay](ferry-replay.md)

## Charge the worst live cut, not just the final directory

Unlike [Run Labels](run-labels.md), past days can lose their separate
addresses. Unlike [Youngest](youngest.md), the second placement is
restricted. Use `D = 15,560,640,000` distinct opaque names per cold day
after the hot day. Ignore the fractional last day. The arrival index
splits a day into consecutive tiles of sizes `k_i`, including the tail.
A closure replaces **all** days since the preceding closure with one
permanent target. Its last day may go straight there. Do not move event
bodies, capsule ordinals or the logical position of any decision.

At cut `t` give the decoder the unordered prefix set and the calendar.
Each member must select **one target** before reading storage. Give
away locating the exact page *after* this choice. It cannot tell the
decoder which target to choose. Count every history-dependent input to
the choice, including learned state, seeds or arbitrary address remaps.
Nonmembers impose no constraint. This is a necessary condition; a
real negative also needs checked coverage and a full-name comparison.

For a fixed calendar, let `s` range over already closed batch lengths
and let `l` days be open. For a uniformly permuted fixed set, conditional
on the unordered prefix, each target assignment occurs equally often:

```
A(t) = (tD)! / ( product_s (sD)! · (product_i k_i!)^l )
F(t) = ln((tD)!)         Q = sum_i ln(k_i!)
ln A(t) = F(t) − sum_s F(s) − l Q.
```

For each calendar take its own peak cut. At that cut `B` bits (at
most `2^B` states) work for at most `2^B / A(t)` of all permutations.
The conditional fraction also bounds the unconditional fraction.
Define `L` as the minimum over calendars of the maximum `ceil(log₂ A)`.
If `B < L − m` for an `m`-day horizon, summing those fractions over
at most `2^m` calendars still gives less than one. Thus **even the
calendar may depend on the full history**. Randomness with a guaranteed
answer cannot hide the selected state. An open final suffix cannot lower
the minimum peak: closing it only changes the final cut, replacing `l Q`
with `F(l) ≥ l Q`. This last argument grants free closure, not free I/O.

## Check the optimum

At each reachable closed day `u` keep just the largest credit
`S = sum_s F(s)` attainable under the trial bit cap. Larger credit
helps at every later cut. For the next closure `v > u` test both

```
F(v−1) − S − (v−u−1) Q       F(v) − S − F(v−u).
```

Open cost cannot decrease since `F(t+1)−F(t) ≥ F(1) ≥ Q`. A feasible
edge passes `S+F(v−u)` to `v`. Binary search the cap, check one bit
below each threshold and replay every cut of the recovered partition.
Limiting edge length gives the [minimum necessary batch span](landing.md).

There is also a greedy check for the exact counting problem. Take the
longest feasible next batch. To see why, consider any feasible suffix:

1. Adjacent lengths `a < b` can swap. Each open or closing cut of `b`
   moved earlier costs no more than its original cut, since the drop
   in `F(t)` is at least `F(a)`. This includes the old first closure.
   During the new second batch compare at the same time: the gain
   `F(b)−F(a)` pays for at least `(b−a) Q`. Final credit is unchanged.
2. After sorting, move one day from the second batch to the first
   while that longer first batch is feasible. Later open cuts cannot
   get dearer: the extra closed day earns at least `Q`. Convexity of
   `F` improves final credit. Delete an emptied batch and sort the
   remaining suffix again. Both first-batch tests are nondecreasing in
   its length, so this reaches the greedy choice. Repeat on the tail.

The certificate uses the dynamic program, not floating-point comparisons
or assumptions about ties. Use [directed logs](../../crates/goals/tests/folio_pilot/logs.rs)
through 128 factors. Above that, for `c(n)=ln(n!)−(n+½)ln n+n`,
the drop to `c(n+1)` is `sum_{j≥1} (2n+1)^(−2j)/(2j+1)`, between
zero and `1/(12n(n+1))`. The entire remaining drop is at most `1/(12n)`.
Round the numerator down and denominator terms up for exclusions and
reverse for a witness, including the division by `ln 2`.

## Results

For literal 32-name pages, `L` at 230 days lies in
`[14,134,425,404,942, 14,134,425,404,944]` bits. One witness, binding
on day 230, has lengths
`28,26,24,22,20,17,15,13,12,10,8,7,6,5,4,3,3,2,2,1,1,1`.
The best regular interval (last shortened as needed) is 13 days,
at least 20,027,443,075,561 bits. Closing daily costs about 28.079
trillion bits; closing only at the end peaks near 130.337 trillion
even though the final target needs no distinguishing bits.

Below, **bytes per copy** after the calendar allowance. The last two
columns are the first full-day horizons excluded by this count with
one or four equal copies, not operating lifetimes.

| Offset B | Names per full tile | 230 days | 1,156 days | One | Four |
|---:|---:|---:|---:|---:|---:|
| 0 | 32 | 1,766,803,175,589 | 9,122,396,398,504 | 267 | 70 |
| 1 | 240 | 1,723,187,631,407 | 8,927,255,408,182 | 272 | 72 |
| 2 | 65,520 | 1,584,422,520,740 | 8,260,562,324,248 | 297 | 78 |
| 3 | 16,777,202 | 1,396,732,484,520 | 7,383,388,136,397 | 333 | 88 |
| 4 | 4,294,967,275 | 1,103,386,078,859 | 6,098,940,979,785 | 412 | 113 |
| 5 | 15,560,640,000 | 996,030,989,796 | 5,654,436,386,846 | 448 | 127 |

For any fixed memory, the first batch cannot grow indefinitely:
its open cost diverges, and moving it later only increases that cost.
With bounded batches even a drained cut eventually requires unbounded
advice. The witnesses at different horizons need not extend one another.
They are not a streaming construction or a claim against adding memory.

## The previous map still matters

For a **global binary prefix code** with one symbol per target, the
number of member-bit equations `W(t)` is at least `ceil(log₂ A(t))`.
Fix the codebook: concatenating codewords in fixed name order gives
distinct strings for all `A` assignments, all the same total length.
Choosing a codebook after seeing the assignment cannot reduce this
bound. No calendar penalty is needed for this particular representation.

In one day `log₂ A` rises by at most `Δ = ceil((F(m)−F(m−1)−Q)/ln 2)`.
A closure earns at least the credit of an ordinary open day. At the
peak and its preceding cut we therefore need at least `2L−Δ` equations
combined. At **1.4 one-bit cells per equation**, publishing two complete
independent maps needs at least **2,763,602,556,113 B** even with
whole-day tiles at 230 days. Literal pages need **4,843,509,217,135 B**.
This excludes every calendar for this double-buffered representation,
not incremental updates, structural sharing or multiple local trees.

Independent enumeration checked 38 target-size profiles against actual
permutations, 15,318 calendars on 152 workloads, open-ending dominance,
the adjacent-cut inequality and 2,163 exact thresholds per solver.
Keep this as a control. Compare [actual prefix lookup](prefix-route.md)
and [synchronized versus smooth I/O](landing.md) before inferring what
one rewrite buys. No hardware, release or qualification result.
