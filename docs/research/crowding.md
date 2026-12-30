# Crowding: when a shared write becomes a private one

**The two-page rule itself can prevent sharing.** With 28 slots
per page and 43 cold names in an owner, each of its two pages must
hold at least 15 of those names. Two such owners cannot share a
page. There are still **13 empty slots** across the pair. The
problem starts before the owner is full.

At the 2 PB checkpoint, one fixed input forces at least **80,604,383,256**
membership outputs in a week. Even giving away every lookup, old
input, selector, seal and proof, and allowing cheaper protection for
new outputs than for old stock, the modeled total is **8,014,291,886
B/s** against 8 GB/s. This is not a claim about all occupancies,
adaptive splits, or all ways of serving two probes.

[Protocol](crowding-protocol.md) · [Mixed files](inlay.md) ·
[Trace](../../crates/goals/tests/crowding/trace.rs) ·
[Small checks](crowding-finite.md) · [Price](../../crates/goals/tests/crowding/bill.rs) ·
[Replay](inlay-replay.md)

## Which pages must be different?

An owner here is an identity prefix, not a machine, customer or
transaction participant. Its whole cold membership must be covered
by at most two selected sectors. Each holds up to `b` disjoint exact
entries, including a **globally unique ordinal**. Allow arbitrary
placement and movement, no ordering rule, free verification and no
per-owner file requirement. Count a new immutable sector output even
when reusing an address. A fresh entry cannot exist before its offer.
Do not evict earlier cold entries to the hot front.

With `a` entries in the owner, the other sector can take at most `b`.
At `a ≥ b + floor(b/2) + 1` every selected sector therefore gives a
strict majority of its slots to this owner. That sector cannot later
count as an output for a different such owner: the two majorities
would have to share an ordinal. This argument would not apply to
mutable sub-sector writes or jointly encoded entries. At 42 entries
two owners can instead both have a private page of 28 and share the
last page 14/14. The next entry cannot keep that arrangement.

Start `M=floor(N/a)` owners at this first strict majority, with any
remainder in another owner. This forces at least `2M` old pages.
At 2 PB, `N=3,586,439,360,000`, `b=28`, `M=83,405,566,511`.
All can accept another two names without overflowing. Each prefix
has more than enough distinct suffixes. This is an admissible adverse
population for fixed public owners, not a forecast about production.
Unlike [Dogleg](dogleg.md), an owner does not owe a separate directory
page per output. Unlike [Toll](toll.md), no scan cost is needed.

## Two cuts of the same buffer

`T=108,924,480,000` names arrive. Start empty and allow at most
`H=15,560,640,000` names still pending after every arrival, including
the last one. Visit `m=min(M,T)` owners once and then the first
`r=T−m` once more, in the same order. At 28 slots there are
25,518,913,489 second visits. Give the planner the whole sequence.

Relax the problem to one unit per owner publication clearing any
number of its pending names. Unnecessary partial clears can't help.
Write `d` for the number of pairs cleared together and `h` for final
pending names. There are `T−h−d` charged units. At the round boundary,
`d` first visits must be waiting, so `d≤H`. Also:

* At most `H−d` **other first visits** can still be pending at the
  end. At most `r−d` second visits can remain. Thus `h≤H+r−2d`.
* Combine with `h≤H`. Then `h+d≤H+floor(r/2)` as well as `H+H`.
  A unit clears at most two names, so the cost is at least
  `ceil((T−H)/2)` too.

Together, for `H≤T` the exact relaxed cost is

```
d* = min(H, floor(r/2), floor((T−H)/2))
outputs = T−H−d*
```

Hold the first `d*` pairs' first visits for their mates and reserve
`max(0,H−r+d*)` other first offers to stay hot at the end. There are
enough such owners and the boundary fits by the three bounds on `d*`.
Clear all other firsts immediately. Clear the chosen pairs as their
second offers arrive; fill the remaining final allowance from the
other repeats. This attains the expression in the **relaxation**.
On drain the result is `T−min(H,r)`: no final pending set competes
with the `d` pairs. The [enumeration](crowding-finite.md) matched
both in all 125 cases; the boundary-only estimate was slack in 62.

With feedback choose only an owner with no pending request. Visit
distinct owners first and then pick distinct repeat targets still
eligible. `M≥H+r` on the price grid suffices. Now no pair can be
cleared together. At least `T−H` outputs are necessary. This is
[Thinnest's](thinnest.md) pressure with a two-visit cap, not the
offline trace or an assumption of revealing a private random mapping.

## What if owners can split?

Exempt any `E` original owners, chosen with hindsight. Give them
free partitioning, translation and installation, and ignore their
offers in the two-cut calculation. Removing a repeated owner is at
least as helpful as removing a single-visit owner: it deletes one
more arrival from the remaining two-round pattern. Use
`m'=(m−E)₊, r'=(r−E)₊` and the same `H`, with zero cost if everything
can wait. Keep at least `max(2(M−E),ceil(N/b))` old pages and at
least `ceil((T−H)/b)` outputs globally, **not** a sum of these
constraints. This is a concession to the challenger, not a split
algorithm or a bill for moving all those owners in the final week.

## Joint rates

Use [Recompose's bill](recompose.md) with 88 B ordered answers, the
original hot and point work, 3× ranges, the extra temporal read and
audit, 20% reserve, one home and two cold sites lost, monthly audit,
weekly restoration and growth with target readback. Retain fixed old
stock, archive `T−H` new answers and charge only the forced membership
outputs. First minimize the worst of five failure classes over
`31 × 44 × 44` point/index/answer placements. Then relax even that:
nine spokes minimize the retained per-byte cost in **every** class,
fourteen minimize checked growth. Give those prices simultaneously
to both planes, without a conversion fee. No choice depends on the
actual failure. The all-sources repair helper check still fits;
this isn't a foreground link or recovery-time result.

| 2 PB, free probes | 21 slots, either trace | 28, fixed | 28, feedback |
|---|---:|---:|---:|
| Old owners at threshold | 112,076,230,000 | 83,405,566,511 | 83,405,566,511 |
| First outputs | 93,363,840,000 | 80,604,383,256 | 93,363,840,000 |
| Affordable, same code per plane | 62,395,590,688 | 76,014,155,846 | 76,014,155,846 |
| B/s, same code per plane | 8,108,611,245 | 8,016,098,757 | 8,060,848,477 |
| B/s, independent old/new prices | 8,106,483,323 | 8,014,291,886 | 8,059,041,606 |
| Exemptions needed, same code | 20,995,423,262 | 2,324,165,777 | 7,009,973,396 |
| Exemptions needed, independent | 20,628,732,745 | 2,066,650,157 | 6,810,601,018 |

The code checks both neighbors of the cost and exemption thresholds.
One fewer exemption costs at least 8,000,000,001 B/s. Surviving
this test does not pay for **performing** the splits. On the same-code
28-slot fixed trace, pretend the old stock were perfectly dense:
7,983,843,381 B/s. Omitting the extra clock duty instead gives
7,898,931,553. With neither waiver, draining costs 8,070,357,757;
charging one direct fresh probe without drain gives 8,108,309,957.
Increasing capacity from 29 to 30 changes the fixed-input result;
even 32 does not rescue feedback. Each width uses its own initial
population and is a sensitivity, not a proposed encoding.

## What can still work?

Change the population and grant perfect packing. Pay the **full**
week's steady writes. With 28 slots one exposed fresh probe costs
7,830,473,840 B/s. Two [linked](dogleg.md) probes cost 7,922,685,040,
leaving **77,314,960 B/s**. This grants two different direct pairs
for every owner, not proved for arbitrary sharing graphs. Two
independent worst probes on the same code cost 8,048,196,054.
Even three direct sectors cost 8,000,426,735 with fixed codes;
separate old/new protection changes that to 7,999,216,187.
Neither grants a sustainable third access. These are different
assumptions, not extra charges on the adverse lower bound.

With two explicit pointers per occupied owner, 38 page bits without
reuse through one feedback week and five bits each for start and
count, one densely packed locator copy takes 1,000,866,798,144 B
at 2 PB. One 32 B seal per old sector alone would take
5,337,956,256,704 B. At the same output count a second week won't
fit the 38-bit address space without reuse or format rollover. At
10 PB both traces fit the larger rate allowance at 26,763,747,920
B/s with free probes, but this pointer layout needs 5.231 TB. The
test grants a 40-bit owner prefix there in place of 37 bits. Neither
bit split is a permanent solution.

**Decision:** keep coalescing as a sparse-case control. Change the
coverage or update unit before tuning packing. [Tandem](tandem.md)
tests the other extreme, unlimited repartitioning with stable replay
handles. Neither calculation is a hardware or release result.
