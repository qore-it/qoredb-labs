# Vise: an address can expire even when every request fits

**Half the old choices can be forced wrong.** This is true even if
every continuation has a collision-free placement and the database
learns that entire continuation before it has to move anything.
A planner that knew the continuation **at issue** would change none.
This separates predicting placement from paying for a change.

[Protocol](vise-protocol.md) · [Finite checks](vise-finite.md) ·
[Construction](../../crates/goals/tests/vise/pressure.rs) ·
[Files](rivet.md) · [Joint prices](ballast.md) · [Replay](rivet-replay.md)

## Two halves of an ID are two possible homes

In one scope an ID `(x,y)` is an edge between left token `x` and
right token `y`. Each token holds at most `b` assignments. Store one
copy of a member, under either token. The membership entry contains
the other half and its decision position. The ordered answer records
which token to consult to recover the ID at that position. Moving
across sides breaks that inverse unless something else is paid for.
Unlike [Tandem](tandem.md), this doesn't require a chronological
rank inside an initial owner. Unlike [Thinnest](thinnest.md), the
choice has consequences **after** placement.

Start four disjoint groups. Each is all `b²` pairs of `b` left and
`b` right tokens. Issue the `4b²` answers with no knowledge of the
future. Every orientation is legal. Pick two groups `A` out of four.
Add all pairs from the left tokens of `A` to the right tokens of its
complement. These are `4b²` different new IDs.

Those `4b` endpoints have exactly `4b²` slots. The suffix uses them
all. Every earlier member pointing there must switch sides. This also
gives a construction: put every old member on its other, non-suffix
endpoint if necessary. Number each side of the suffix from zero.
Put `(i,j)` on the left if `(i+j) mod 2b < b` and on the right
otherwise. Every endpoint is exactly full.

Under a uniform choice of `A`, each issued token is on the wrong
side in three of six continuations. The average is `2b²` moves for
**every** prefix policy. Some continuation forces at least that
many. Always choosing left attains that worst case. Fixing the
policy's random coins gives the same average, so even an oblivious
input distribution gives this expected cost. That does not rule out
prediction on a different distribution. The [enumeration](vise-finite.md)
found the exact minima 2 and 8 at `b=1,2`, including 1,810 minimizing
orientations out of 65,536 at `b=2`.

## A correction changes a sector, not just eight bytes

Take an even number of independent games. In each old 63-position
correction block place the corresponding offers of **two different**
games, at offsets 0 and 32. Fill other positions with unrelated IDs.
Use distinct numeric halves across sides. The two 88 B records never
share a tape sector, even at a straddle. The correction address is
fixed by position; endpoint pages may be laid out again for free.

Let `Q` be the number of these pairs. First grant no backlog.
Each pair has zero, one or two wrong tokens with probabilities
`1/4,1/2,1/4`. Pairs need not be independent of one another.
Expect `Q` wrong answers and `3Q/4` touched correction sectors.
These are **separate** lower bounds on worst cases, not quantities
to add. A tape rewrite instead needs at least one distinct sector
per wrong answer in this order.

Let `h` suffix arrivals remain hot, picked with hindsight. One
omitted edge frees at most **one** demanded slot. It can save one
answer and at most one sector. Each remaining sector covers at most
two wrong choices. The exact minimax counts for this final-placement
relaxation, for the even widths tested, are therefore

```
answers = max(0, Q−h)
sectors = max(0, 3Q/4−h, ceil(answers/2)).
```

For tightness cycle all four pairs of issued sides within each pair
of corresponding groups. `b²` is divisible by four. Every pair of
suffix choices then gives exactly the three histogram counts above.
The cyclic final assignment has `b` incoming suffix edges at every
demanded endpoint, enough to withhold a different edge for each
wrong early token we want to spare there. Spare the singles first,
then both slots of as many doubles as possible. No previously
untouched endpoint overloads. The checker matches these spare
edges for all 36 choices at both widths and checks the cuts around
`h=Q/2` and `h=Q`. This grants a final switch with full foresight,
not an online update algorithm with that rewrite count.

Starting wide changes the premise. Prepay `w=2d+r` old positions
before revelation (`r=0,1`). Removing a whole pair saves 3/4 of a
sector in expectation, removing only one position saves 1/4.
At least `ceil((3(Q−d)−r)/4)` sectors remain in some suffix before
hot relief. Also retain the answer bound `ceil((2Q−w)/2)` before
relief. If exceptions may be picked **after** revelation use `h+w`
instead. A published correction from an earlier week is not a fresh
write. The main trace starts with narrow, uncorrected answers and
no speculative copies of missing halves.

## Put the suffix in one week

Use the [same service](recompose.md) at both checkpoints:
`T=108,924,480,000` new names and `H=15,560,640,000` pending.
Give each frame 1,351 and 450 positions in two scopes. In each scope
take as many complete pairs of games as fit its weekly arrivals.
There are at most 58 designated old positions in any 1,801-position
frame, so either scope can supply them all. Fill spare positions and
the few unmatched weekly arrivals with disjoint names. The 64-bit
token alphabets and 48-bit total ordinal suffice on both panels,
not forever.

| Capacity | Old game positions = new suffix | Wrong answers after `H` | Correction sectors after `H` | Sectors on drain |
|---:|---:|---:|---:|---:|
| 28 | 108,924,475,520 | 38,901,597,760 | 25,286,038,320 | 40,846,678,320 |
| 36 | 108,924,476,544 | 38,901,598,272 | 25,286,038,704 | 40,846,678,704 |

At 36 slots, even prepaying one hot day's worth of wide old answers
(124,485,120,000 extra bytes) leaves at least 19,450,798,704 sectors
after `H`. **Order matters.** Pack the same old game offers into
the first complete frames instead and the touched blocks lie between
617,485,687 and 1,728,960,000 in the worst case. Space them one per
block and only 56,927,608,704 fit at 2 PB, forcing 12,903,164,352
touches after `H`. At 10 PB the whole one-per-block trace fits,
forcing 38,901,598,272. These figures count distinct affected blocks,
not passes over them or evidence that the database can reorder history.

**Decision:** do not train an endpoint chooser to guarantee no
recourse. Keep a one-step inverse or a wider answer as controls.
A differently encoded repair, a new source of free capacity or
paid adaptive coverage changes this question. It is not a bound on
all possible IDs, placements or ways of serving ordered history.
