# A 24-byte update is not necessarily one 32-byte transfer

**Even the best packing needs 31 touches to change 21 full slots
individually.** Under the [Slot price](slot.md#a-different-update-unit)
with the additional temporal read and audit, one hypothetical
32 B transfer per update per duty fits. Actual 32 B **alignment**
in this model rules it out. Padding or mixing page fills does not
recover the margin.

[Diagnostic plan](line-share-protocol.md) ·
[Packing](../../crates/goals/tests/slot_price/lines.rs) ·
[Shared price](../../crates/goals/tests/slot_price/search.rs) ·
[Replay](slot-replay.md)

## A packing bound, not a particular array stride

Take `r` independent 24 B entries in a 512 B page of sixteen aligned
32 B lines. Let a planner split each entry arbitrarily, even into
bits, but not compress or jointly encode entries. A complete change
touches each line holding part of that entry. Do one isolated change
per entry: no combining updates, no overlapping readback credit.

Draw an edge from each entry to each line it touches. In any
connected component with `a` entries and `b` lines,
`3a ≤ 4b`. Consequently `2a ≤ 3b−1`: check `b=1,2` by integrality;
for `b≥3` use `8b/3 ≤ 3b−1`. With `L≤16` nonempty lines there are
therefore at most `3L−2r` components. Connecting every component
requires at least its vertex count minus one edges. The total number
of touches is at least `r+L−(3L−2r) ≥ 3r−32` and at least `r`.

This is tight. Up to 16 entries use separate lines. For `r=16+t`
use `t` sets of four entries each packed consecutively into three
lines (six touches), and `16−3t` isolated entries. Thus

```
entries        1 … 16    17   18   19   20   21
min touches    1 … 16    19   22   25   28   31
```

The test changes actual bytes and compares complete before/after
lines at each fill. An independent small search assigned each of
three eight-byte chunks to any available line, retaining the cheapest
history per sorted fill vector. It agreed on all 45 feasible cases
with one to eight lines. The argument above, not the chunk search,
covers arbitrary fragmentation.

## Why a mixture cannot win here

Keep the 24 B directory and dense 104 B capsules, one direct index
lookup before degradation for each new ID and all [Folio](folio-service.md)
obligations. Use the additional [temporal navigation](clock-page.md)
read and one monthly audit. Grant known empty slots and free routing.
An isolated change updates two copies and one parity; count three
writes with readback plus an old parity read. Give away the cost of
obtaining the prior slot bytes, switching generations and atomicity.
The isolated code-update charge replaces the bulk directory writes,
never the capsule writes or stock costs.

Let `s` be audit and replacement B/s per raw byte of directory stock
for this code and failure, `N` the old names and `q=180,100` new
names/s. For a fixed fill `r` the variable cost in B/s is

```
(512 N s + 32 × 7 q × max(r,3r−32)) / r .
```

Across all 44 directory layouts, five losses and 20 alternatives,
all **4,400** comparisons per scale favor `r=21`. The smallest
per-fill improvement at 2 PB is over 3.99 MB/s. This compares
fractional stock; the final bill rounds the number of full pages
up, less than one extra page. That changes the rate by less than
one B/s. Weight by the fraction of **entries** at each fill, not
pages. If old stock and the isolated change stream have the same
mix, a weighted sum cannot beat the pointwise minimum. This holds
before taking the worst class or picking the best placement. Waiving
the old parity read only reduces the advantage of low occupancy.

| 2 PB case, including temporal work | Best peak B/s |
|---|---:|
| One unaligned 32 B transfer per duty, 21 slots | 7,997,292,915 |
| Dedicated line per entry, 16 slots | 8,043,540,322 |
| Best aligned placement, 21 slots | 8,016,503,582 |
| Same, even waiving the old parity read | 8,007,996,001 |

The optimistic unaligned limit is 34 B per duty. At 35 B the
minimum for its best placement rises from 7,999,814,315 to
8,001,075,015 B/s. A fully packed aligned page instead requires
`32×31/21 ≈ 47.24 B` per isolated change per duty. A free layout
predictor cannot remove the difference under these conditions.

**Stop at this boundary.** The result says nothing universal about
devices, medium-sector atomicity or all index designs. Coalesced
updates, different write and stock mixes, partial modifications,
compression and alternative custody rules change the question. Any
subsequent repacking, proof work and backlog are still obligations.
