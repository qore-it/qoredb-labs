# Pay for the key separately from the outcome

**Keep the separation. Do not adopt the sorted directory.** A fresh
ID needs a definitive negative, not a copy of an unrelated outcome.
Keeping those reads off the outcome plane allows a cheaper repair
layout for that plane. In the best packed 2 PB model this saves
**37.18 MB/s** over the joined control. With scattered sector
replacement the best paid 24-byte route still exceeds the shared
budget by **8.13 MB/s**, before search or the extra temporal index.

[Plan](slot-protocol.md) · [Checked file boundary](slot-files.md) ·
[Repair geometry](spoke.md) · [Aligned updates](line-share.md) ·
[Replay](slot-replay.md)

## What has to survive

The ordinary protected log still makes the decision. Move the **name
and position** to a checked dictionary and append the **answer** in
decision order. Scope the directory to the domain and branch. A cold
match locates a candidate, not permission to serve it. Check the name,
ordinal, original intent, current policy and selected generation.
Keep every uncovered decision in the protected tail, including
conflicts and read-only decisions at unchanged event heads. During a
split the old index remains selected until the new one has been
checked against the ordered input. Never release a pre-switch miss
as current on the far side.

[Keyspace](keyspace.md) moved 128 B with every key. Here use **24 B**
for a 128-bit ID and a 64-bit ordinal, and **104 B** for the capsule.
Also give an ideal directory 16 B with 112 B left in the log. That
row is a sensitivity, **not** an implementation of an exact pointer
in zero additional bits. Even assigning `N` arbitrary distinct
128-bit names to `N` known positions has `∏(2^128−i), i=0..N−1`
possible answers, almost 128 bits per member. As the assignment
grows, buying another address bit is not a rollover protocol.

Controls get the same permissions and packing. The [checked filter](run-labels.md)
can exclude a run on a clear bit only after complete installation;
ambiguous positives still need verification. The base-plus-delta
control already charged two probes and 118.05 MB/s with daily input,
without paying for renewal of the base. We do not inherit a free
trusted base or use that result as a bound on different update units.

## Why narrow entries can still scatter

The [old counting argument](keyspace.md#a-week-that-forces-isolated-page-writes)
used four-slot pages. It does not exclude 21 or 32 slots. Here is a
different test, allowing a planner to choose the final order of the
whole cold dictionary again at each checkpoint, with hindsight.

Let `N = 1,801 F` initial cold names remain covered. During a week
`T = 7D` new decisions arrive, where `D = 15,560,640,000`. Divide
the week into `m` equal intervals, `1 ≤ m ≤ 7`. At the end of each,
allow any `D` names to remain outside the cold index. A cold page
spans at most `w` consecutive ranks of the cold set in the chosen
order. For each interval discard the other intervals' arrivals for
the following reasoning; doing so can only remove separators.

In that order, select the first new name, skip until `w−1` **old**
names have passed and repeat. Of the `Y` selected, not even two
can share a page. At least `max(0,Y−D)` outputs must have been
written **during this interval**. They contain fresh entries which
could not already have been written before arrival. The same page
rewritten in a later interval costs again. Counting only the pages at
the boundaries grants free intermediate work and order changes.

* One predetermined order: space all `T` new names with `w−1` old
  separators. Even at width 32 there are enough old names at 2 PB.
  At least `6D` output pages are needed.
* A menu of orders: assign a fixed set of names randomly to the old
  history and the arrivals of each interval. This proves existence
  of an adverse assignment; it is not a workload forecast. Use one
  or two scopes with a constant mix per frame. For each interval,
  condition on the union of old names and that interval's arrivals.
  For any predeclared order of this union, put `A=T/m`, `M=N+A`.
  Mark names independently new with probability `p=A/M`, then
  condition on exact counts. Each scope's required count is a mode
  of its binomial, so this conditioning costs a factor at most
  `(M+1)²`. Fixed per-scope orders can be concatenated.

Generate the unconditioned sequence from two independent streams
of Bernoulli draws. For exactly `M` steps, use the first stream
while eligible to select, the second while skipping. This choice
depends only on past draws, so the combined draws are still iid.
The scan may end mid-skip. If `Y ≤ u` and the counts are correct,
the second stream consumed at most `(w−1)u` old names. The first
stream therefore consumed at least `N−(w−1)u` old names and at
most `u` new ones. Among its first `L=N−(w−2)u` draws there are
at most `u` new names, even filling any unused suffix with successes.

Use the binomial lower-tail bound with `μ=floor(pL)>u`. Rounding
the mean down is conservative, since `(x−u)²/x` increases for `x>u`.
With `e > 2` this gives

```
Pr[Y ≤ u | counts] ≤ (M+1)² · 2^(−floor((μ−u)²/(2μ))).
```

The [integer search](../../crates/goals/tests/slot_price/interval.rs)
charges the union over `2^b` orders, 28 intervals across the seven
subdivisions, three widths and two menus. Find the last `u` for
which the resulting bound is strictly below one; check its neighbor.
Some assignment therefore needs at least `m·max(0,u+1−D)` outputs.
Take the strongest subdivision, not their sum. The result covers
choosing **one global order at each boundary** from the fixed menu,
not different orders per page, history-dependent permutations
outside the menu, unordered packing or deferred overlays outside
the one-day allowance.

At 2 PB the 24 B directory forces 52,419,827,640 outputs with a
256-bit seed (two intervals), or 46,042,937,632 with up to
648,360,000 bits of order selection (one interval). These bits
identify a permutation, not the route's memory charge. The finite
check compared greedy separation to exhaustive subsets on 11,510
words and 1,294,114 choices of buffered members. It checked 11,270
first-stream implications and found 6,961 tight buffer cases.

## Charge both planes once

Start with [Folio's ledger](folio-service.md), cyclic points, 3×
ranges, one home and two cold sites unavailable. Retain the same
hot, point, range, conversion, audit and repair duties and 20%
reserve. Remove **only** the original cold receipt stock's audit
and repair, first writes with readback, and receipt probes. The
[replacement accounting](../../crates/goals/tests/slot_price/planes.rs)
reproduces all 4,805 original placement/loss prices exactly per size
when the joined receipt is put back.

For a plane with `S` retained bytes, `G` new output bytes in the
week, redundancy `c`, repair source fraction `a` and probes `q`,
the rates added in a given loss class are:

```
monthly audit                 c S / 2,592,000
repair and target readback    (a + 2c/16) S / 604,800
new outputs with readback     2c G / 604,800
independent requests          512 q × requests/s
```

The 31 possible triangle masks use `c=7/3`, `a=3/16` plus
`1/(24·mask_size)` if hit, and one or three probes. Uniform
[stars](spoke.md) of width `k=2..14` use `c=2+1/k`,
`a=3/16+(k−1)/240`, and at most `k` probes. The **worst** fresh
stream can target the unavailable pair. Do not charge an average
hit rate for independent adversarial names. Keep P on the same
31 cyclic triangle masks as the control. Try all 44 choices for
each receipt plane, including a star on the joined control. Compare
the worst of five classes for each of **60,016** split assignments
before choosing a winner. Keep a triangles-only control.

Even routing all repair inputs to one helper would cost at most
1,098,386,771 B/s at 2 PB and 5,432,932,920 at 10 PB, below the
respective 1.6 and 8 GB/s link caps. This bound includes a whole
home, `11/48` of P and `58/240` of up to 144 retained receipt bytes
per name plus a sector. It is **not** a foreground network model.
P target writes alone exceed the urgent 500 MB/s rate at both
sizes. This is not proof of completion in 900 s.

### Ordered renewal, 2 PB

Grant dense stock, no input, proof, route or split charge, and one
day of slack on **both** new planes. Count only `6D` new capsules
and the forced index outputs. Keep one cold sector lookup per new
ID before degradation. Rates below are **minimum peak B/s in the
modeled menu**, not elapsed times or attainable upper bounds.

| Index / capsule | One fixed order | 256-bit order choice | Large menu | Large menu + temporal |
|---|---:|---:|---:|---:|
| 128 / 0 | 8,156,085,509 | 8,120,120,608 | 8,077,570,514 | 8,194,737,719 |
| 24 / 104 | 8,195,077,500 | 8,033,323,377 | 8,008,130,726 | 8,125,297,930 |
| 16 / 112 | 8,198,076,884 | 7,998,840,132 | 7,970,867,491 | 8,088,034,695 |

The 24 B large-menu peak with triangles alone was 8,044,060,335.
The best split instead assigns four directions to P, one to the
directory and a ten-spoke star to outcomes. Even then a forced
output could cost at most **489 B**, not 490, at the same output
count. Removing **all** receipt probes changes the result: the
large-menu 24 B case is no longer excluded (7,881,922,160 B/s),
but the fixed order still fails (8,047,885,113). The narrower
16 B case is not excluded on its own. Adding just the [extra
direct clock read and one monthly audit](clock-page.md) excludes
all three. At 10 PB, the same 24 B large-menu screen needs
27,184,622,277 B/s against 40 GB/s. More proportional resources
later cannot cover an earlier shortfall.

The new four-slot test is not a retraction of Keyspace's sharper
four-slot bound. This test also admits different coding for receipts.
Neither test permits earlier votes to rely on a future archive.

### A different update unit

Now remove the ordered replacement constraint. Charge an entire
week's new slots and capsules, **no** backlog growth. First grant
bulk-average coding for every changed byte and perfect density.
This is a device requirement, not a claim that scattered operations
can use such a service.

* A densely updated joined control costs 7,894,820,443 B/s. Splitting
  24/104 with triangles alone ties it. Using ten spokes for outcomes
  costs 7,857,642,140, leaving 142,357,860 B/s for all omitted work.
  Each new slot could cost at most **193 B** before coding, or **53 B**
  with the extra temporal work. These are not free routing budgets.
* Additional exact retries do **not** replace fresh requests. Price a
  directory probe and up to two capsule sectors, each at its own
  degraded maximum. This safely covers straddles but may overcharge
  correlated reads. With another 1,801 retries/s the best packed
  layout uses eight spokes (7,874,640,012 B/s); at 18,010/s separate
  triangle directions win (7,935,704,903 B/s). The joined control
  costs 7,895,742,555 and 7,904,041,563 respectively. A cheaper
  archive is not always cheaper to serve.
* An index with one 24 B separator per 21 slots would itself need
  4,098,787,840,008 B at 2 PB, above 2,048 GB resident total. With
  the temporal work, paying just one extra direct directory sector
  per new request misses even with free index writes. This is not
  a lower bound on all directory encodings.
* Isolated updates are worse than bulk pricing. [Line sharing](line-share.md)
  tests why an apparently affordable 32 B transfer can fail even
  with free packing choices.

**Decision.** Keep verified membership separate from original
outcomes as a control. Do not refine a sorted sector directory or
train another layout picker under these assumptions. Reopen for
genuinely non-local packing, coalesced changes with paid coverage or
different transfer and placement evidence. Include route renewal,
skew, misses, actual retry demand, publication, retirement, repeated
growth and the remaining duties. No measured service, production
format, candidate or qualification follows.
