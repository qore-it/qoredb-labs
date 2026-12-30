# Tandem: a name and an old handle must meet on a page

**Unlimited regrouping doesn't give a free inverse index.** Keep
the original owner and arrival rank in each ordered answer. Let the
name choose two pages and the replay handle choose one. With 28
members per page and groups of 1,400 old names, some 2 PB histories
need at least **2,050,085,845,315 B** of routing state, beyond all
2,048 GB available. This grants even the unordered member set and
lets a planner place the entire history again with hindsight.

An identity-based hint in the ordered answer can move the cost.
Whether that hint can be **issued before knowing the future**, kept
useful after a split and checked cheaply is a different question.

[Protocol](tandem-protocol.md) · [Bounds](../../crates/goals/tests/tandem/bound.rs) ·
[Enumeration](tandem-finite.md) · [Handles](../../crates/goals/tests/tandem/hints.rs) ·
[Replay](inlay-replay.md)

## Count the pairing, not the partitions

Take `n` opaque names with the same initial owner, and `n` stable
chronological handles. Any of the `n!` pairings is possible. Grant
both unordered sets and even which global positions belong to the
group. The name and handle select at most `f` and `r` pages,
respectively, **before any membership page is read**. Both lists
must include the page with that entry. An ordinal lookup has
already obtained its handle. If other fields, the caller or a
previous probe supply placement information, count that too or
change the model. Do not assume an intent binding is a free route.

There is one logical membership copy, at most `b` entries per page.
No bound here on the number of pages per owner, how often an entry
moves, or how many owners can share a page. This drops the main
restriction of [Crowding](crowding.md). Nonmembers impose no
constraint; actual misses still require complete checked coverage.

Fix all shared advice, including any seeds, addressing program and
model. Choose an actual page for each handle in at most `r^n` ways.
Discard choices overloading a page. An ID now has at most `fb`
possible partners, since each of its candidate pages has at most
`b` assigned handles. Each assignment must be a perfect matching.
With `D=min(n,fb)`, the number compatible with this advice is at most

```
K(f,r) = r^n (D!)^(n/D).
K ≤ min(n!, K(f,r), K(r,f)).
```

The second orientation fixes the name choices instead. This is
Brégman's permanent inequality. Following the random-order argument
of J. Radhakrishnan, *An entropy proof of Bregman's theorem*, take a uniform
compatible matching with the pages on one side fixed. Reveal rows
in independent random order. For a row of degree `d`, its matched
column is one of the still-unused neighbors. Conditional entropy
is at most the log of their count. For any full matching, the row's
position among the `d` rows consuming these columns is uniform, so
that count is uniform on `1..d`. Summing over the rows bounds the
log of the matching count by `sum log(d!)/d`. This average log
increases with `d`; upper-bound each by `log(D!)/D`. A zero degree
leaves no matching. This uses the random reveal order only in the
proof, not a random workload.

For `g` independent groups, even mixed physical pages cannot
increase the product of the per-group maxima: ignoring the other
groups' occupancy only grants more room. Thus the advice must have
at least `g log₂(n!/K)` bits, rounded up. This is one joint budget,
not two separate maps to add. It is distinct from the fixed bank
incidences in [Crossbar](crossbar.md) and the permanent run
assignment in [Run Labels](run-labels.md).

## When the count is tight

For `f=r=1`, use [Page Colours](page-colours.md) directly:
`K=(b!)^floor(n/b) · (n mod b)!`. For `r=1` and `n` divisible by
`fb`, fix the handle layout in full pages and group them into
blocks of `f` pages. Tell each ID only its block. Every permutation
inside a block works, and none crosses blocks. The number of possible
ordered ID partitions is exactly `n!/((fb)!)^(n/(fb))`. With the
free set and no computational limit, their indices suffice. Swap
sides for `f=1`. This does not supply a quickly addressable dynamic
map, and the two-wide/two-wide bound need not be tight.

At `n=8, b=2, f=2, r=1` exactly 70 masks cover all 40,320 orders,
576 apiece. [Exhaustive checks](tandem-finite.md) also visited
26,062 list-pair classes and 622,496 permutation cases. Pairwise
overlap alone is insufficient: two entries may need the same final
slot. The one-page calculation checked 594 cases against independent
integer multinomials, including the power-of-two rounding boundary.

## How deep can the original groups be?

Use `g=floor(N/n)` full groups, giving away the last partial one.
`N=3,586,439,360,000` and `17,994,439,360,000` cold names. Use 37
owner bits at 2 PB and grant an extended 40 at 10 PB, with the rest
of a 64-bit handle recording local rank. Reject grids that do not
fit both fields. For each page capacity try `n=2bk, k=1..128`,
preceded by `n=b` when addressable. These are the first **excluded
grid points**, not a claim about the next integer, feasibility at
smaller sizes or application capacity. Four *complete* copies share
the same total RAM.

| Slots | Candidates name / handle | 2 PB, one | 2 PB, four | 10 PB, one | 10 PB, four |
|---:|---|---:|---:|---:|---:|
| 21 | 1 / 1 | 588 | 84 | 42 | 42 |
| 21 | 2 / 1 or 1 / 2 | 1,092 | 126 | 84 | 84 |
| 21 | 2 / 2 | 2,142 | 210 | 168 | 126 |
| 28 | 1 / 1 | 728 | 112 | 56 | 56 |
| 28 | 2 / 1 or 1 / 2 | 1,400 | 168 | 112 | 112 |
| 28 | 2 / 2 | 2,800 | 280 | 224 | 168 |

For 28 slots at 2 PB, the preceding 2/1 point (1,344) needs
2,023,761,105,128 B by the same calculation. At `n=4,096`, even
2/2 needs 2,294,814,516,347 B. Concentration here is **inside the
original handle groups**, not the number of names in a current
leaf. These are other histories than the 43-member stress. Do not
sum their lower bounds.

Use [directed log intervals](../../crates/goals/tests/folio_pilot/logs.rs),
summing factors through 8,192. Above that, enclose `ln(n!)` between
`n ln(n)−n+1` and that value plus `ln(n)`. For exclusions use the
lower numerator and upper denominator, with division rounded outward.
Refute the preceding integer bit count by cross multiplication and
check every earlier grid point against the *upper* enclosure of the
same bound. This upper enclosure is not a sufficiency result.

## What changes if the handle carries placement information?

Grant every name `h` freely chosen bits in its handle and let even
the forward reader use all such bits. This can remove at most `gnh`
bits of the advice requirement. It is an optimistic allowance for
an identity-based hint, not free capacity on an existing tape. For
28 slots and 2/1 probes at 2 PB, `n=4,096` would require at least
two such bits per name to erase the contradiction. At powers of
two give away **all** `27−log₂ n` spare bits after the owner and
chronological rank. At 524,288 names even the eight spare bits leave
2,294,013,879,579 B necessary. At 10 PB with 24 rank bits the first
such exclusion is 65,536 names per original group.

The constructive control grants the entire **final sorted set**
before issuing handles. Place members in name order and add the
index of the block of `r` pages to the owner and chronological rank.
The forward read knows its page from the free set; replay checks
the rank on up to `r` nominated pages. Across eight generated
cases all 262,144 packed handles recovered both directions. With
37 owner bits the last tested powers fitting one and two reverse
pages were 32,768 and 65,536; doubling requires 65 and 66 total bits.
With 40 owner bits both last fit at 16,384. The control refuses before
truncation. At maximum rank width a separate whole-byte tag costs
up to three bytes. In [Crowding's](crowding.md) dense 28-slot 2 PB
model, 88→91 B raises the one-exposed-read charge from 7,830,473,840
to 7,850,132,706 B/s, **without** supplying the sorted set, reverse
traffic, regrouping, publication or an upgrade of earlier handles.

**Decision:** retain identity-based hints as a comparison. Don't
scale a direct chronological directory by changing the partitioner
alone. A material change could use a paid adaptive read, a different
handle issued causally, separate protected copies with changed access
rules, or an enforced and funded concentration bound. Preserve old
retries when a hint no longer describes the current placement.
