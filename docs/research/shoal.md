# Batching competes with the space needed to find a batch

**Keep the one-page membership check, not a separate packed map per
shard at this price.** Large shards give requests time to share a
sector, but make local page numbers wider. Small shards have the
opposite problem. Even with no ordering constraint, the tested
representation cannot cover both costs.

[Protocol](shoal-protocol.md) · [Files](shoal-files.md) ·
[Finite schedules](shoal-finite.md) · [Online choice](thinnest.md) ·
[Unrestricted placement](youngest.md) · [Reproduction](shoal-replay.md)

## Where the work goes

The file trial extends [Slot](slot.md). The protected front holds
decisions until a batch can be installed. Unrelated names in the same
shard can share a page. Each changed shard gets a new retrieval map
over all its members, using the [Run Labels](run-labels.md) code.
This is **not** one new map per day. On lookup a member must reach
its exact page. Nonmembers may reach any page, but negative answers
require the complete scoped comparison, checked coverage, current
front and live permission. The ordinary log remains the authority.

One hundred and seven generated hits each read one index page and
then one or two outcome sectors; 76 misses read one page each and
no outcome data. The implementation paid for 34 map builds and
264,070 B of home writes plus readback. Changing just one shard
did not require scanning every old outcome. It **did** read every
page of the changed shard and rewrite a growing root. These are
real limitations even before considering the following bounds.

## How many destinations does a small route require?

Take `N` cold members distributed over `M` nonempty identity shards.
Assume one 512 B page probe per fresh request, 21 entries per page,
no extra information at storage outside the selected page and no
sector shared by multiple original shards. Within each shard allow
arbitrary grouping, fresh labels and free layout choice. Compare
explicit local page numbers, not every possible lookup algorithm.

For shard `i` with `n_i` names, allow a cost of just `w_i` bits per
member where `n_i ≤ 21 · 2^w_i`. Grant free local addressing,
including how to index that bit array. For every nonnegative integer
`j`, the line between `j` and `j+1` on the integer sequence `2^-w`
lies below or on every integer point. Thus

```
1/n_i ≥ 2^(-w_i)/21 ≥ (j+2-w_i)/(21 · 2^(j+1))
sum_i n_i w_i ≥ (j+2) N − 21 M · 2^(j+1).
```

The [bound](../../crates/goals/tests/shoal_price/memory.rs) takes
the maximum over `j`. It handles unequal shard sizes. At 2 PB,
`N=3,586,439,360,000`; even one ideal copy sharing **2,048 GB**
needs at least **7,640,827,620** shards. At that count the lower
bound is 2,047,999,999,920 B; one fewer requires 2,048,000,000,004 B.
This does not construct a route at that size.

The actual map uses `3 max(8,ceil(7n_i/15))` cells of width `w_i`
and a 20 B header, with up to 255 pages. Granting just 1.4 cells
per name and spreading each header over the largest shard at that
width still needs **2,109,167,909,334 B** per copy. The cheapest
per-member relaxation uses two-bit labels; mixing widths cannot
beat the cheapest ratio. Even this ignores page descriptors, seals,
build scratch and the hot front. The following screen **removes
the entire header** to see whether fixing that alone could help.

## One week of dispersed arrivals

Start with an empty pending set. Give the planner `T=108,924,480,000`
fresh names and at most `H=15,560,640,000` outstanding after each
arrival. Grant free staging, grouping and source reads. Cycle through
the `M` original homes, one name at a time. This needs enough
distinct names in each home and assumes assignment is known before
the trace. Splitting within a home is allowed; merging across homes
changes this test.

Every set of `k` names sharing a first output has used at least
`M·k(k−1)/2` pending-name ticks by the last arrival. At the final
cut `r` withheld names used at least `r(r+1)/2`. For `p` outputs,
the minimum group charge occurs at sizes `a=floor((T−r)/p)` and
`a+1` by convexity. With `s=T−r−pa` a necessary condition is

```
M · [p · a(a−1)/2 + s·a] + r(r+1)/2 ≤ sum(t=1..T) min(H,t).
```

Also require enough group capacity, at least one pending name for
each completely untouched active shard and, for a drained cut, `r=0`
and zero front on the last tick. [Search](../../crates/goals/tests/shoal_price/area.rs)
the convex minimum over `r` and check neighboring `p`. This is
necessary, not sufficient: on the [finite grid](shoal-finite.md)
it equaled the optimum in 1,361 of 1,600 cyclic cases and was
optimistic by up to two outputs. The exact dynamic program also
checked clustered, skewed and 14,808 all-schedule cases.

## Same resources as the previous decision

The [ledger](../../crates/goals/tests/shoal_price/price.rs) reuses
[Slot's two-plane bill](slot.md#charge-both-planes-once). Charge
`ceil(N/21) · 512` bytes of installed index, `104N` outcome bytes,
512 B per forced first output, and 104 B per new capsule outside the
allowed final hot day. On drain pay for all seven days' capsules.
Keep the original hot, repair, reserve, growth, point and 3× range
duties. Include the [extra temporal read and monthly audit](clock-page.md)
except in the named sensitivity. Give away search, route maintenance,
rewrites, padding beyond the rounded stock and failed work. No
claim of latency or a complete service fit.

As before, take the worst of five outage classes for each of 60,016
placements **before** minimizing. For fixed index protection the
output charge is the same across losses, so the best fixed intercept
can be found first. Compare the following billing assumptions:

* **Direct:** just one sector per fresh ID even under loss. This is
  an optimistic lower screen for the one-paid-probe design.
* **Exposed:** budget the layout's worst probe factor. It is a
  service envelope, not a proof that both a particular shard trace
  and that maximum amplification coincide.
* **Free:** waive every receipt read. **Two direct:** price a second
  direct sector on every fresh ID with no amplification.

| 2 PB, one hot day allowed unless noted | Maximum outputs/week | Largest shard count not excluded by waiting |
|---|---:|---:|
| Free | 45,668,822,337 | 29,218,939,280 |
| Direct | 19,432,699,007 | 8,110,390,910 |
| Direct, drain | 16,247,092,857 | 5,038,667,857 |
| Exposed | 13,741,580,446 | 5,348,852,774 |
| Exposed, no extra temporal work | 43,399,529,113 | 25,700,060,532 |
| Two direct | None, even with zero outputs | None |

At 2 PB with one ideal copy, the cyclic floor of 18,445,505,634
outputs leaves just 3,482,163 B/s under Direct. Draining needs at
least 22,971,658,655 outputs and fails. Charging even one resident
copy of a full day's 24 B slots in addition to routing raises
Direct to 8,032,807,608 B/s. This is a sensitivity, not a claim
that all protected hot data must also be resident.

| Route, no front RAM charge | Fewest homes | At least this many first outputs | Direct B/s | Exposed B/s |
|---|---:|---:|---:|---:|
| One ideal copy | 7,640,827,620 | 18,445,505,634 | 7,996,517,837 | 8,018,583,409 |
| One 1.4-cell copy | 18,539,701,361 | 36,122,018,737 | 8,058,728,836 | 8,088,416,547 |
| Four ideal copies | 79,325,215,239 | 75,049,346,950 | 8,195,254,008 | 8,242,203,522 |
| Four 1.4-cell copies | 101,122,962,722 | 85,562,322,722 | 8,232,124,913 | 8,283,736,266 |

At 10 PB one ideal copy already requires more shards than weekly
arrivals, so no two of these dispersed arrivals can share a page.
Even 93,363,840,000 first outputs fit the **larger proportional
bandwidth** in isolation; the actual map still needs at least
10.58 TB of RAM. Adding a day's worth of physical capacity does
not extend a fixed address table indefinitely.

**Decision:** do not tune this shard map or train a flush policy on
these schedules. The [feedback game](thinnest.md) closes the narrow
Direct loophole for causal single-home placement. The [age bound](youngest.md)
distinguishes the cost of the particular label representation from
the obligation to renew even a different single-probe directory.
