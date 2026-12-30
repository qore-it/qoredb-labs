# Landing: when can the temporary index be retired?

**The one-time move fits on average only under generous assumptions.**
At the mature 2 PB tariff, writing a temporary index and turning over
one day's worth of names every day leaves **0.79–6.23 MB/s** for all
other work. Closing whole batches at once instead conflicts with the
memory requirement: the exposed service can fund at most 8–9 days
per closure, while the one-probe directory needs at least one batch of
10–12 days. Shorter batches leave too many permanent addresses to tell
apart. This result depends on the tariff and when work must be done.

[Protocol](landing-protocol.md) · [Byte codec](landing-codec.md) ·
[Routing proof](ferry.md) · [Service model](../../crates/goals/tests/landing/bill.rs) ·
[Replay](ferry-replay.md)

## Work that changes, work that stays

At 100 MB/s useful payload there are `D = 15,560,640,000` new decisions
per day. Use one hot day and the full [Slot](slot.md#charge-both-planes-once)
old stock: `N = 3,586,439,360,000` or `17,994,439,360,000` cold names.
For each 512 B temporary page, a 16 B name plus `j` little-endian
offset bytes identifies the immutable decision. For `j=0` the arrival
slot itself suffices. Larger offsets allow rearrangement *inside*
larger consecutive tiles. Let `S` be the [daily rounded bytes](landing-codec.md)
and `P(b) = 512 ceil(bD/21)` the bytes of permanent 24 B slots for
`b` days. Count each tile's tail; don't make the last tile full.

Keep [Folio's](folio-service.md) cyclic points, 200,000 successful
points/s, ranges at 3 × 64 MB/s, conversion, growth, one missing
home and two cold sites, seven-day replacement with target readback,
30-day audit and 20% reserve. Include [one extra direct clock sector
and its audit](clock-page.md#service-demand-placement-and-strict-loss-classes)
unless noted. Usable shared caps: 8 and 40 GB/s. The same ledger
reproduces all 4,805 original mask/loss prices at each size.

* Retain `512 ceil(N/21)` permanent bytes and `104N` capsule bytes.
  Publish and read back `104 × 7D` new capsule bytes **every week**,
  not again on settlement. Permanent stock is a mature checkpoint
  charge, not a reconstruction of the first 230 days' occupancy.
  Treat old stock as dense; no fragmentation beyond final rounding.
* Optimize over 31 point masks and 44 [triangle/star](spoke.md)
  choices **each** for permanent membership, temporary membership
  and capsules. For each of 2,640,704 placements check the worst of
  five loss classes **before** minimizing. New writes cost `2c` per
  byte including verification, independent of class; hence the fixed
  part can be minimized first for each pair of membership layouts.
  Keep the layout fixed through all windows. Independent fresh probes
  cost `180,100 × 512 × max(q_temp,q_perm)` B/s under exposed demand;
  direct grants `q=1` even under loss. A worst-case provision, not a
  claim that every arrival order causes every worst-case miss.
* **Smooth** charges `7S` temporary output, `7S` direct input and
  `7P(1)` permanent output. These are steady flows, not an actual
  schedule that resolves overlaps, validates coverage or repays debt.
* **Synchronized** charges `S` per open day. On the closing day
  read `(b−1)S` directly and publish `P(b)`, granting no temporary
  write for that last day. Give this work a **whole week** even
  though the switch itself can be tighter. The window ending on a
  `b`-day close contains at least `min(6,b−1)S` temporary outputs.
  Give away other cohorts' index work, not their capsule writes.
  Find the greatest surviving `b` by monotone search, verifying its
  successor. This tests draining and a fixed price at every closure;
  it does not rule out earlier construction, different resources
  during ramp-up, an open last batch or asynchronous transitions.

## Two limits on the same batch, 2 PB

Limit the longest edge in [Ferry's](ferry.md) dynamic program. The
first two columns give lower bounds on the maximum batch length in
days, not constructive fits. The first grants a completely general
target decoder with 2,048 GB. The second gives a single global prefix
map `5/7` as many member bits for the 1.4-cell implementation. Both
grant free page selection inside a target. A dash means *no length*
survives. Service columns are upper limits, with no charge yet for
the directory, capsule hits, temporary stock repair, seals or search.

| j | Ideal need | Prefix need | Exposed | Direct | Exposed, free conversion input | Exposed, no extra clock |
|---:|---:|---:|---:|---:|---:|---:|
| 0 | 12 | — | 9 | 15 | 10 | 44 |
| 1 | 12 | — | 9 | 15 | 10 | 44 |
| 2 | 11 | — | 8 | 14 | 10 | 43 |
| 3 | 11 | 35 | 8 | 14 | 9 | 42 |
| 4 | 10 | 28 | 8 | 14 | 9 | 42 |
| 5 | 10 | 27 | 8 | 14 | 9 | 41 |

For literal pages a nine-day closure costs at least 7,998,116,230
B/s in this exposed screen; ten days costs 8,001,455,226. With a
whole-day tile, eight days cost 7,999,579,899; nine cost 8,003,056,115.
Even free input does not close the exposed gap. Direct removes the
contradiction for an ideal directory, **not** for the global prefix map.
An already-required read that also resolves temporal navigation would
materially change this screen. Simply dropping navigation is not valid.

## Witness windows and temporary copies

Replay all consecutive seven-day windows of each variable-length
counting witness, not just an average. B/s, exposed demand, extra
clock included except column two. Last two columns are **separate**
sensitivities, not credits against one another.

| j | Smooth, no extra clock | Smooth | Worst witness week | Plus peak temporary repair/audit | With daily route write/check |
|---:|---:|---:|---:|---:|---:|
| 0 | 7,876,603,755 | 7,993,770,960 | 8,061,557,169 | 8,072,934,344 | 8,105,979,020 |
| 1 | 7,877,692,360 | 7,994,859,564 | 8,066,433,019 | 8,079,018,141 | 8,108,731,930 |
| 2 | 7,878,936,479 | 7,996,103,684 | 8,091,974,058 | 8,108,829,131 | 8,132,209,053 |
| 3 | 7,880,372,001 | 7,997,539,206 | 8,132,027,946 | 8,155,884,357 | 8,168,166,653 |
| 4 | 7,881,175,894 | 7,998,343,098 | 8,216,429,905 | 8,254,185,268 | 8,245,866,246 |
| 5 | 7,882,046,777 | 7,999,213,982 | 8,253,343,658 | 8,298,290,520 | 8,279,926,418 |

The exposed winners here put points on four directions, both
membership planes on the fifth and capsules on ten spokes. At that
placement a literal 28-day batch leaves **6.722 TB** temporarily alive
at handoff, **15.685 TB** protected. An 81-day whole-day-tile batch
leaves **26.557 TB**, **61.966 TB** protected. Column five holds
that maximum alongside full permanent stock and charges it like old
stock on the same layout. It is a stress, not a minimum. The repair
inputs still fit Slot's all-to-one helper bound; no foreground link
or 450 GB in 900 s completion is demonstrated. Column six reoptimizes
over windows including one uncoded prefix cell array written and
checked per day, no pilot or build reads. Even direct **without**
either sensitivity exceeds 8 GB/s on each witness. Witness prices
are not the optima over all schedules.

## Pay for naming a page

The [prefix model](../../crates/goals/tests/landing/routes.rs) merges
equal minimum weights in pairs, inserting their parents before taking
another minimum. An expanded priority queue agreed on 2,700 small
populations. Count one bit per member per depth, then at least 1.4
cells per bit, before headers, padding, failures or build scratch.
This projects the [file primitive](prefix-route.md) to one unrestricted
global tree; the actual test has two bounded regions. TB, 230 days:

| j | One map, free pilots | Two consecutive maps, free pilots | One with fixed-width page pilots |
|---:|---:|---:|---:|
| 0 | 2.494 | 4.962 | 23.770 |
| 1 | 2.433 | 4.823 | 23.702 |
| 2 | 2.240 | 4.447 | 23.707 |
| 3 | 1.982 | 3.940 | 23.721 |
| 4 | 1.567 | 3.104 | 23.680 |
| 5 | 1.441 | 2.854 | 23.664 |

The last column adds `ceil(log₂ pages)` bits per name inside each
nontrivial target, with the same cell factor. One flat page-label map
costs at least 23.800 TB on those witnesses. These relax the real width
and construction caps; they do not exclude different page selectors.
Even one 32 B seal per membership and capsule sector at overlap would
take **29.20–30.44 TB** if resident. The file trial's global transition
recheck also cannot be silently projected to these sizes.

For literal smooth turnover the entire margin can buy at most **62,290 B
per search** at 100/s, **or** 579 extra straddling retries/s at this
layout, **or** 269,094,560,591 B/day written once and checked. At `j=5`
these become 7,860 B, 73/s or 33,956,000,591 B/day. Retry pricing
includes a degraded membership read and two degraded capsule sectors.
These are competing allowances, not separate budgets. Unpriced work
includes route construction, authorization, staging failures, old pins,
seal renewal and erasure. No measured service or promotion follows.

At 10 PB the exposed witness weeks cost **27.554–28.316 GB/s** against
40 GB/s. The one-map cells alone require **8.109–12.875 TB** even with
free pilots. More proportional bandwidth later does not fund earlier
peaks or make the directory grow for free. Stop tuning offset widths
or predicting the next whole-batch closure. A different design must
bound the part that changes at once, including publication and recovery,
without introducing a second probe on every fresh name or discarding
the original retry answers.
