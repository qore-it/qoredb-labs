# Ballast: two destinations can leave no choice

**A nearly full home isn't the hardest case.** At 2 PB, increasing
membership capacity to 36 entries per sector brings the nearly full
case under 8 GB/s if old input is free. But give each leaf **19**
old requests instead of 35. Now more leaves exist and can be changed
individually. The same service needs at least **8,077,201,115 B/s**,
even without charging for a single lookup, input or seal. No leaf
overflows, and no correction to an old replay hint is necessary.

[Protocol](ballast-protocol.md) · [Population](../../crates/goals/tests/ballast/saturation.rs) ·
[Finite controls](ballast-finite.md) · [Prices](../../crates/goals/tests/ballast/screen.rs) ·
[Dense alternative](ballast-service.md) · [Replay](rivet-replay.md)

## A feasible input, even for a planner with hindsight

Split an opaque 128-bit ID into two public, labeled 64-bit tokens.
Each scoped pair is a distinct request. It can be stored under
either endpoint. Keep all assignments at a token on **one** 512 B
sector: a probe knows the token and needs only the opposite half and
an exact, nonzero six-byte decision ordinal. With an eight-byte header
this gives `b=36`. Compare `b=28` with wider entries. Grant even
sharing between endpoints with free labels and selectors, any
reorientation, and any ordering of disjoint slots. Keep the original
cold set covered. Count whole immutable sector outputs, not the number
of distinct physical addresses. A new decision cannot have been
installed before it was offered.

1. Fill a core with all `4b²` pairs of `2b` left and `2b` right
   tokens. Assign `(i,j)` to the left if `(i+j) mod 2b < b`, else
   right. The core is feasible and consumes **every** slot of its
   tokens in every placement.
2. Give each outside left token (leaf) `a` distinct old neighbors
   among those right tokens. A weekly offer to a leaf connects to
   one more, previously unused neighbor. Even a controller that can
   move every old member must store all these edges at their leaves.
   Use `b/2 < a < b`, so a leaf already owns a strict majority of
   its sector. Two such leaves cannot share a sector before or after
   the update. This differs from [Crowding](crowding.md): the other
   choice is blocked by **other requests**, not a prescribed owner.
3. Use `N` old names, `T=108,924,480,000` weekly arrivals and
   `H=15,560,640,000` cold placements allowed to wait. Split each
   1,801-position frame 1,351/450 between two scopes or use one
   scope. In each active scope set `Lᵢ=floor((Nᵢ−4b²)/a)`,
   `Mᵢ=min(Lᵢ,Tᵢ)`. Target `Mᵢ` distinct leaves once each. Remaining
   names can use disjoint unused tokens. These populations fit both
   alphabets and the absolute ordinal at both checkpoints. No
   rejection, duplicate ID or random workload is needed.

For `L=ΣLᵢ`, `M=ΣMᵢ`, `s` active scopes and final backlog `h`, count
`L+4bs` old sectors, ignoring the old remainder. At least `U=(M−h)₊`
target leaves must be published. Each carries its `a` old assignments.
Even giving all unused space to other new members, this forces

```
outputs ≥ U + ceil(max(0,T−h−U(b−a))/b).
```

This increases with `U`. At `a=b−1` each published leaf is full.
At the first strict majority and both tested widths `M=T`, hence
at least `T−H` outputs. With an unsaturated core this argument fails:
removing even one edge permits some leaf work off the leaf in the
[small enumeration](ballast-finite.md). There were 649 feasible
assignments among 1,835,184 tested, including the intact, relaxed
and impossible cases.

## Price the same week

Keep [Recompose](recompose.md) and [Crowding](crowding.md) duties:
100 MB/s useful ingest, one hot day, points, clock read and audit,
3× ranges, old movement, one home and two cold sites missing, 20%
reserve, monthly audit, seven-day replacement and growth with target
readback. Use 88 B per old and per archived fresh answer and keep the
full hot charge. Recheck the original 4,805 point/receipt/loss rows
per size. The fixed-code comparison minimizes the worst of all five
classes across 60,016 layouts. The cheaper screen grants nine-spoke
stock and fourteen-spoke growth independently even on the same plane:
these minimize the respective charges in **every** class. No conversion
cost. No installation, lookup, ranking, proof, hit or additional input
traffic in this table. Prices rounded up once.

| 2 PB, two scopes | 28, `a=27` | 36, `a=35` | 36, `a=19` |
|---|---:|---:|---:|
| Old sectors | 132,831,087,398 | 102,469,695,990 | 188,759,966,057 |
| Output sectors | 93,363,840,000 | 87,088,355,266 | 93,363,840,000 |
| Fixed codes B/s | 8,032,544,614 | 7,985,245,671 | 8,079,130,876 |
| Cheaper screen B/s | 8,030,927,996 | 7,983,799,044 | 8,077,201,115 |
| With separate input floor B/s | 8,048,438,390 | 8,005,430,327 | not needed |

At 36/35, **not all** `T` leaves fit. There are 102,469,695,702.
Give all `H` deferrals to them, then pack the 6,454,784,298 other
arrivals densely. Draining raises the cheap bill to 8,047,752,922.
At 36/19, even granting dense old stock costs **8,003,453,332**.
Dropping the clock duty instead gives 7,960,033,910. Keep it.
At 10 PB the majority case is 26,850,096,485 against 40 GB/s, but
one 32 B seal per old sector alone needs **30,306,424,176,992 B**.
At 2 PB those seals already need 6,040,318,913,824 B. They cannot
be assumed resident in a 2,048 GB pool.

## How much old information must the updater get?

Take the full-leaf case only. Grant every ID, every future offer and
the positions allocated to leaf members in each scope. Permute those
`Sᵢ=(b−1)Lᵢ` old names among their positions. Fix the workload and
all other free inputs independently of these permutations. A visible
full output names its leaf and the old neighbor/position pairs. For
`hᵢ` deferred targets it fixes `(b−1)(Mᵢ−hᵢ)` old assignments.
Hence one such output transcript is compatible with at most

```
max ∏ᵢ (Sᵢ − (b−1)(Mᵢ−hᵢ))!   histories
    0 ≤ hᵢ ≤ Mᵢ,  Σ hᵢ ≤ H.
```

Even a history-dependent pending set is allowed: the output itself
identifies the visible targeted leaves. Include selected addresses,
coverage and any side information in the transcript. If the updater
can leave the selection implicit in a different representation the
count need not apply. For two scopes the remaining counts sum to a
constant at full relief. Moving a unit from the smaller to the larger
increases their factorial product. Check both endpoints of the joint
feasible interval, not two independent hot budgets. Enumeration
matched 33,110 small maxima.

Divide `∏ Sᵢ!` by this maximum. Its base-two log lower-bounds bits
distinguishing transcripts. For a fixed correct controller (fix its
coins), these bits can come from initial memory and subsequent input.
Use a worst-case fixed-length or padded, prefix-decodable bit budget.
Commands and writes derived deterministically from those bits do not
multiply the budget. Charge any data-dependent external advice,
lengths, timing, persistent staging, helpful reads at other machines,
storage-side computation inputs or metadata; no uncharged transfer
of old fields. This is **not** automatically network or device I/O.
Use [directed logs](../../crates/goals/tests/folio_pilot/logs.rs);
enclose `ln(n!)` by `n ln n−n+1` through that value plus `ln n`
for `n≥1`. Round the lower endpoint outward before the bit ceiling.

At 36/35 and 2 PB, the two scopes permute 2,690,327,354,785 and
896,111,994,785 names. The maximum leaves 544,622,400,000 unseen
in one scope. The count requires at least 121,044,798,441,131 bits.
Even after crediting **all** RAM once that leaves 13,082,599,805,142 B
over the week. If this work needs its own transfer it costs at least
21,631,283 B/s. To avoid that exclusion at least 3,284,261,405,897 B
must come from duties already paid, e.g. a suitably scheduled repair
or audit. Reading a sector per changed leaf separately instead gives
8,057,372,848 B/s total. The 36/19 rejection does **not** depend on
input disjointness.

## What would change the result?

At 36/19 only 71,351,539,494 outputs fit. Holding all other charges
fixed and granting linear pricing, a uniform changed unit must cost
at most **391 B** before protection: 7,999,816,923 B/s; 392 B costs
8,000,456,462. This is not a device offer. Even free extra backlog
would have to reach 34,344,469,765 positions in total.

Or permit `e` arbitrary assignments outside the rule for free. An
exempt core member frees one core slot, which can displace at most one
leaf assignment. A core endpoint that loses its majority consumes
at least one such slot **not** used to shelter leaf work. Thus remove
up to `e` from stock (retain at least `ceil((N−e)/b)`), from `U`
and from total new work in the output formula. Even with this triple
concession, 17,810,694,081 exceptions are needed at 36/19. One fewer
costs 8,000,000,001 B/s. These are membership exceptions, not a
required number of endpoints or machines.

Sweep `b=20…80`, changing the population at each width. The first
non-excluded full case is 35, or 37 with disjoint input. The majority
case first survives at **66** (65: 8,010,088,914; 66: 7,996,233,696).
Even zero header and eight-byte slots yield only 64. These are
sensitivities, not encodings of a half-name and ordinal. A new public
bijection on the whole ID space alone still admits the same input.
Adaptive repartition, non-public or restricted inputs, an independent
change unit or a different coverage rule could invalidate it. Do not
add [Vise](vise.md) or [dense](ballast-service.md) costs to this
history. No physical or production decision follows.
