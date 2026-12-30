# Toll: reading the changed region can still be too much

**Locality across regions isn't enough.** A full rebuild of every changed
region fails the [2 PB screen](recompose.md) even when all the routing
information is free. One fixed single-destination input misses by
**7.42 MB/s** with the reversible 88 B capsule, even with hindsight.
Under feedback, a choice of two destinations still misses by **130.95 MB/s**.
These are two different tests, not additive. Both allow a day of backlog,
give the cache the entire RAM budget and waive separate fresh lookups.

[Plan](toll-protocol.md) · [Pressure arithmetic](../../crates/goals/tests/toll/pressure.rs) ·
[Exact games](toll-finite.md) · [Replay](bobbin-replay.md)

## What is actually charged

Each old sector belongs to one fixed identity region, not an arrival
cohort. Region `i` has `p_i ≥ 1` old sectors. Even with perfect density
there are at least `P=ceil(N/21)` sectors, 170,782,826,667 at 2 PB.
`T=108,924,480,000` fresh identities arrive in order; at most
`H=15,560,640,000` are still outside the cold index after any arrival.
There is no limit here on how many names a publication can accept.

For a publication adding names to region `i`, charge just **one** changed
sector including protection and readback: `C=4` sector equivalents, below
every [tested price](slot.md#charge-both-planes-once). Also require
`q_i=ceil(α p_i)` old input sectors for this fresh reconstruction. Full
rebuild means `α=1`. Ignore work on later growth. Don't combine a
publication across different regions for one fee. A request offered
`d` regions may use any one, chosen as late as publication.

The initial cache is free: `Z=4,000,000,000` sectors of 512 B
(2,048 GB). Dropping bytes is free. A fill costs one sector; a read
for reconstruction can also fill the cache. More precisely, since
the last publication in a region, including the next refresh, if
`r` input sectors were paid, at least `(q_i−r)₊` sectors of useful
input must have remained resident throughout. This follows for a
fresh scan consuming its inputs at the decision: a page neither
retained nor fetched is unavailable. Count prefetches and any
earlier probes used to supply those bytes **once**. No free transfer
from another store, scan shared among successive rebuilds or stored
substitute for raw input. Reusing a smaller proof across publications,
switching boundaries, or starting from compressed sufficient statistics
changes this premise. This is not a bound on every regional dictionary.

## Online planner: a ticket expires early

Give each arrival a ticket at each offered region. Cancel **all** its
tickets at the first publication in **any** of them, even if the request
itself stays pending. Uncancelled requests must still be pending, so
before each arrival the sum of ticket counts `k_i` is at most `dH`.
For the current cache `z_i` let `x_i=max(0,q_i−z_i)`. Remove any `d−1`
regions. The sum of remaining `x_i` is at least

```
R = max(0, sum q_i − Z − sum of the d−1 largest q_i).
```

Offer `d` regions satisfying `C + x_i ≥ λ(k_i + 1)`:

* For `H>0` choose `λ=min(C, R/(dH))`. If fewer than `d` qualify,
  remove the qualifiers and enough others to remove `d−1`. On each
  remaining region `x_i < λ k_i`. Summing contradicts `R`.
* When `R > (C+1)dH`, take **`λ=C+1`** instead. Integer missing
  counts on any losing region would give `x_i ≤ (C+1)k_i`. The
  strict threshold matters. At `H=0` take `C+1` when `R>0`, else `C`.

Assign each cancellation to one publishing region in the offer.
At the **last ticket issued there** since its preceding publication,
`k_i+1` covered at least as many tickets as this publication could
cancel there. Later cancellations elsewhere only help the inequality.
The old input obligation is at least the missing amount at that offer,
including refills since then. Intervals for one region don't overlap,
and different regions don't share old pages. Thus total work is at least
`λ(T−H)`. No requirement to flush the whole front or to act only at overflow.

Use `ceil(α(P−(d−1)255))−Z`, clipped at zero, as a conservative `R`
for `d=1` (no region cap) or `d=2` (at most 255 **old** sectors per
region). This gives **466,819,200,000 sectors** at full input in
both cases at both sizes. The choice information remains entirely
free, unlike [Thinnest](thinnest.md). This is a visible-state stress:
the adversary sees cache and publication history and can pick any
`d`-subset. There need be no more than `N` nonempty regions; reserving
`T` unused IDs per subset plus `N` old IDs takes at most 120 namespace
bits at 2 PB and 124 at 10 PB for pairs. This proves a public mapping
can have enough names, not that every hash or application supplies them.

The 255-page paired case matches [Shoal's](shoal-files.md) label
limit, not a general assumption on the largest owner. At full input
one may instead subtract the actual largest old region. At 2 PB this
still guarantees five units per cancellation through **11,176,426,666**
old sectors in that region. One more reaches equality, not the strict
test. With two regions of `P−1` and one sector and every offer the
same pair, the remaining old requirement can be cached completely.
The paired argument then gives zero, **not** the single-owner bound.

## Fixed input: even the planner can see the future

Here `d=1`, `α=1`. As a first check, split the week into `m=1..7`
equal intervals of `A=T/m` names. For an integer `l≤5` with `lA≤P`,
assign at most `floor((p_i+4)/l)` names per region per interval.
These capacities sum to at least `A`. The first publication in
each region after its first such arrival pays for all its interval
arrivals at price `l`, less any cache at interval start. At most `H`
arrivals per interval need not see such a publication. This gives
`m(l(A−H)−Z)` sectors, best 236,970,240,000 at 2 PB.

For a stronger **single trace** put `x=T/P≤1`. Assign at most
`ceil(x p_i)` new names per region, stopping at `T`. Within each
region space them by `1/(x p_i)` starting at zero, sort the union
by these artificial times in `[0,1]`, and break ties arbitrarily.
This fixes just the **order**, not a clock for the machine. Place
actions between offers on the same axis. Aggregate ticket waiting
is at most `H`; integrated cache occupancy is at most `Z`.

Group each region's arrivals by their first subsequent publication.
For a group of `k` tickets and `p` old pages let `r` be reads since
the preceding such group, `u=(p−r)₊`. Include intervening empty
publications in that accounting. Let `W` be its tickets' total wait
and `A` the region's cache area during the interval. Then

```
W ≥ k(k−1)/(2xp)       A ≥ u(k−1)/(xp)       cost ≥ 4 + p − u.
```

First, `cost + 8xW + 4xA ≥ 4k`. Check `u=0,p` by completing
the square and linearity. This gives 283,854,614,174 sectors at
2 PB, **not enough** to exclude the 88 B case. A strengthening
uses what a singleton with zero old reads implies:

1. For `k≥2`, `cost + (25/2)xW + 7xA ≥ 5k+1`. At `u=0` the
   left side is at least `4+5√(k(k−1)) ≥ 5k+1`; at `u=p` it
   is at least `4+7(k−1)`. Interpolate. A singleton with `r≥2`
   also has one unit to spare.
2. A singleton costs at least five except when `r=0`. Its one-unit
   shortfall can be taken from the preceding group's spare unit
   if that group has one as above. A first-group shortfall requires
   initial residency; there are at most `Z`.
3. Otherwise the preceding group is also a singleton, with `r≤1`.
   Two arrivals imply `p≥2` since `x≤1`. Across the gap between
   those **arrival times**, both intervals retain at least `p−1`
   sectors. This costs at least `1/(2x)` cache area. These gaps
   are disjoint except at endpoints and charge no multi-ticket area.

Sum, count only `T−H` cancellations and round the lower bound up:

```
5(T−H) − x(12.5H + 7Z) − Z  →  320,904,648,820 sectors at 2 PB.
```

[Finite arithmetic](../../crates/goals/tests/toll/spaced.rs) checked
829,530 group/cache cases and 132,843 consecutive schedules. For fixed
reads, completion delays have affine cost; the latter test enumerates
both ends of each gap, minimizes over reads and checks every prefix.
The [minimax game](toll-finite.md) found no paid-cache violation in
3,366 cases. **Free refills break the result.** So does a genuinely
reusable proof: for one six-page region, `H=1,T=7`, one scan and
three checked outputs of two names each cost 18, not the transferred
floor of 30. This is a changed primitive, not its implementation.

**Decision:** bound how much of the old proof must be reconstructed,
not just the number of region switches. Don't train a better policy
for this action set. No physical or workload qualification follows.
