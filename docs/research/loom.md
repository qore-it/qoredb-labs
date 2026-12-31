# Loom: the least work to retire local routing rules

**Let each arena choose its own replacement date.** In a balanced
2 PB history with 24 high bits and 24 names per page, replacing
all arenas at once takes 86,448,000 arena rewrites in a week.
Independent replacements reduce that to **39,907,921** in the
relaxed scheduling problem. Even that much work is too expensive.
The bound applies to a specific way of retiring the rules, not to
every possible one-page index.

[Plan](loom-protocol.md) · [Population](../../crates/goals/tests/selvedge/loom.rs) ·
[Certificate and schedule](../../crates/goals/tests/selvedge/calendar.rs) ·
[Independent check](../../crates/goals/tests/selvedge/finite.rs)

## Separate retirement from the transaction clock

Start with a fully settled checked membership index. A **fold**
replaces the base and outstanding diversion pages of one key
arena with a newly packed base. The incoming names can land directly
in this output. It never has to move the event payload, change an
ordinal or replace the immutable answer. A rule survives until that
arena folds. No merging the rules alone or changing arena boundaries
in this comparison. Those would change the rewrite obligation.

[Landing](landing.md) settled date batches; [Rake](rake.md) counted
path publications against one shared waiting limit. Here the entire
archive can stagger its folds and all arenas share a single RAM
allowance. Unlike [Toll](toll.md), an ordinary admission does **not**
have to rebuild or even read the rest of the arena.

Use `D = 15,560,640,000` new decision names a day. Keep application
and private scope separate. At each checkpoint use `N = 1,801 F`
old names, where `F` is the existing number of cold frames. Each
frame issues 1,351 names in one scope and 450 in the other. Number
the `m` groups of frames cyclically; each group uses its own
1,351 and 450 high prefixes. This gives `A = 1,801 m` equal-rate
arenas with `a = D/A` fresh names each per day. In `F` old frames
each arena receives `n = floor(F/m)` names and the first `F mod m`
groups get one more. Choose distinct suffixes in each. All fit
through 56 days and the separate hot day, even at six-byte positions.

| High bits | m | Arenas | n at 2 PB | a | Slots with 6 / 8 B positions |
|---:|---:|---:|---:|---:|---:|
| 16 | 40 | 72,040 | 49,784,000 | 216,000 | 25 / 22 |
| 24 | 12,000 | 21,612,000 | 165,946 | 720 | 26 / 24 |
| 32 | 2,880,000 | 5,186,880,000 | 691 | 3 | 28 / 25 |
| 40 | 8,640,000 | 15,560,640,000 | 230 | 1 | 29 / 26 |

These are four different reachable histories. A fixed geometry
must support its own history. They are not one experiment in which
the writer changes prefixes in response to tomorrow's traffic.

## Turn RAM into an age limit

Each 512 B page has an 8 B header and `b` slots of one suffix
and one position. For the literal route keep one `s = 128−h` bit
minimum for each **noninitial** page of a base. Let `S` be the
initial exact bits of these minima, summing `ceil(nᵢ/b)−1` in
each arena including remainders. Bases never shrink. For a free
base pilot set `s = S = 0`. `B` is the available RAM in bits
after reserving any per-arena pins, out of 2,048 decimal GB.

At day `i`, let `H = D` except `H = 0` on weekly drains. Pending
here means already protected, never unresolved at takeover. Let
`r` be the bits per active diversion and `z` the number of those
rules. No more than `H` names are outside the cold index. At least
`N + iD − H − z` names are in the current bases. Giving each arena
one whole page without a minimum gives two necessary tests:

```
S + r z ≤ B
s (N + iD − H − z − bA) + b r z ≤ b B
```

Use the smaller integer upper limit `Zᵢ` on `z`. A negative
right-hand allowance excludes the layout even with no rules.
`br > s` throughout. Ignore all within-day peaks. Move the last
fold of each arena in a day to the end of that day, letting it
clear the whole day; grant earlier same-day folds for free. This
can only shorten the time since a fold. If its age is `u` days,
the last `au` arrivals are either still pending or need diversions.
Therefore the sum of the ages is at most
`Cᵢ = floor((Zᵢ + H)/a)`. The limit is necessary, not a promise
that real memory use or the live transition fits.

## An exact prefix certificate for the relaxation

Let `Xᵢ` count folds through cut `i`, starting at zero. For any
`j ≤ i`, at least `A − (Xᵢ − Xᵢ₋ⱼ)` arenas have age at least `j`;
a repeated fold cannot clear two different arenas. Sum that fact
for suffix lengths one through `j`. Even if a term is negative
the inequality holds. It follows that

```
Xᵢ ≥ Xᵢ₋₁
Xᵢ ≥ ceil((j A + Σ(k=i−j…i−1) Xₖ − Cᵢ) / j)   for every 1 ≤ j ≤ i.
```

Use the preceding lower bounds on the right, since all coefficients
there are positive. Take the maximum. This is valid even for a
planner with hindsight and a nonmonotone list of limits.

A cyclic queue attains the bound. Increase all ages by one,
then reset the oldest arenas until the sum fits. Splitting a run
of equal ages is allowed. In any suffix the last `x` resets hit
exactly `min(A,x)` distinct arenas, so the number surviving that
suffix is the positive part of the bound above. These counts are
nonincreasing with suffix length; their sum is the maximum prefix
sum **without** clipping. Thus the inequalities are sufficient
for the queue as well as necessary for any schedule. The code
compares the queue and recurrence at every cut. A second solver
tried every labelled subset to reset at every reachable state for
2,530 finite limit sequences (9,975 prefixes). In 1,290 cases
independent retirement beat a synchronized reset. An additional
six-arena, 14-day check matched the labelled solver at every cut
through 55 resets, including three zero-age limits. It needed
84 resets under synchronization.

## The same certificate limits packing

Now count **any** per-arena publication that removes pending names,
not just a fold. Give one publication permission to clear the entire
arena's backlog, even when this would fill several physical pages.
Ignore routing memory. Check the pending count once a day if `a=1`,
otherwise three times daily, after complete visits of the same size.
For `v` intervals over the week each arena has `7a/v` arrivals per
interval. Set the age limit to `floor(D/(7a/v))` until the final
drain, then zero. The proof above gives these minimum publications:

| High bits | Intervals | Publications |
|---:|---:|---:|
| 16 | 21 | 258,964 |
| 24 | 21 | 77,688,712 |
| 32 | 21 | 18,645,290,639 |
| 40 | 7 | 44,088,480,000 |

At 40 bits the adversary only sends one new name to each arena
per day. The oldest-first solution pays for 0, 7,780,320,000,
four times 5,186,880,000 and finally 15,560,640,000 publications.
The first day and final drain matter. In the last two rows the
per-interval arrival count is one, so compare directly against
[Rake](rake.md)'s weighted drain bounds of 18,517,537,426 and
44,088,453,558 respectively. The exact result here is for the
**boundary** problem; neither the age relaxation nor its schedule
establishes intra-interval feasibility. Do not charge two outputs
when a fold performs a pending publication.

## When one week looks safe

The 17-bit tariff grants free origin, destination and framing to
the [page test](twine-protocol.md). The eight-byte stream instead
allows a four-byte arena-local source index, three bytes for the
test and a pack-end flag. The destination is the next sequential
page; replay can derive it. This buys a serial scan of the rules,
not fast random access or authority. An optional 64 B pin per
active arena is separate. None charges a second serving copy.

| 2 PB, one week | 17 bits | 8 B | 8 B + pin | Synchronized 8 B |
|---|---:|---:|---:|---:|
| 24 high, 26 slots | 0 | 20,520,416 | 20,584,452 | 43,224,000 |
| 24 high, 24 slots | 17,795,105 | 39,907,921 | 40,208,423 | 86,448,000 |
| 32 high, 28 slots | 0 | 1,955,903,493 | 5,153,747,154 | 5,186,880,000 |
| 32 high, 25 slots | 0 | 3,502,953,427 | 13,144,982,256 | 10,373,760,000 |
| 40 high, 29 slots | 0 | 385,091,429 | excluded | 15,560,640,000 |
| 40 high, 26 slots | 0 | 3,441,645,715 | excluded | 15,560,640,000 |

Both 16-bit layouts fail the literal memory test by the first
drain. So do all literal variants at 10 PB. In contrast, with a
free base pilot all eight 8 B layouts can defer the first week of
folds. At 40 high bits and 29 slots even the unpinned literal
8 B route needs **10,157,243,518** folds over two weeks, not twice
the first week's 385,091,429. The witness has a particularly
busy second week, but another schedule can bring work forward.
Use the cumulative floor for pricing, not the witness's peak as a
universal requirement. [Selvedge](selvedge.md) charges
the minimum work and the conditional alternatives separately.
