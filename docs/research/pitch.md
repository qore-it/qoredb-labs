# Pitch: the cost of always finding room nearby

**A carry never changes more than `d+1` slots, but every new name
in a week can cost that much.** The same history can start the week
near the sparsest state the rule permits. At eight slots per leaf
and radius two the 2 PB example starts with 626,493,741,174 leaves,
against a maximum of 632,901,063,528. Each of 108,924,480,000 new
names changes three slots. These are logical changes, not physical
write commands.

[Protocol](pitch-protocol.md) · [Arithmetic](../../crates/goals/tests/pitch/spacing.rs) ·
[Enumeration](pitch-finite.md) · [Files](shuttle.md) · [Prices](thimble.md) ·
[Paired cuts](clamp.md) · [Replay](shuttle-replay.md)

## Why the first leaf matters

In one scope keep ordered intervals with `b≥2` member slots in
arbitrary physical order. Use the greatest leaf minimum not above
the ID, default first. With space in that leaf append there. Otherwise
seek the nearest partial leaf within `d≥1` leaf steps (right tie).
Pass one maximum to the right, or minimum to the left, until reaching
space. Replace only the displaced member. If the incoming member
is itself the extreme, pass it on without a replacement. With no
reachable vacancy, create an immediate right sibling and apply the
same rule. That costs at most two slots. The extrema preserve the
total order **between** leaves; nothing requires sorted slots inside.

Only a birth creates a partial leaf. The chosen full target had no
partial neighbor within `d`. Inserting immediately to its right
cannot reduce the new leaf's distance from a prior partial below
`d+1`. Filling a vacancy can only remove a partial. Moreover, once
the second leaf exists **the first is always full**: a birth cannot
empty its source. For `L≥2` there are at most `p=ceil((L−1)/(d+1))`
partial leaves and at least

```
least(L) = bL − (b−1)p
```

members. Set `least(0)=0, least(1)=1`. This is tight: first fill
`F=L−p` leaves by increasing IDs. Target original full leaf indices
`1+(p−1)d, …, 1+d, 1` in descending order, one-based. They exist
because `F≥1+(p−1)d`. A name just above the old maximum but below
the next cut opens a singleton on the right. Previously opened
siblings are too far away. The construction costs exactly `least(L)`.
For any `n` take the last `L` with `least(L)≤n` and spend the
remainder (less than `b`) at a partial leaf. Use separate counts
per scope. This assumes inserts of distinct names, not deletions or
instant repacking. The first-leaf correction closed all 77 slack
cases of the simpler spacing bound among 300 [small maxima](pitch-finite.md).

## A simultaneous construction

Split each old and fresh frame of 1,801 positions into 1,351 and 450
for two scopes. The old total is 3,586,439,360,000 or 17,994,439,360,000.
In a scope with `n` old names and `t` weekly arrivals reserve `K=ceil(t/(b−1))`
working vacancies. Start with `F` full seed leaves. Open `P>K`
singletons using the same decreasing-index method. Place the first
after original leaf 1. Use `d` original leaves between opening targets
in the sparse part, then `s−1` for the last `K` gaps. The resulting
working vacancies are `s` steps apart. Choose

```
s = 2d+1 (unique nearest) or 2d (right tie)
P = floor((n + b(d−1) − bK(s−1−d))/(bd+1))
F = floor((n−P)/b)
```

This is the largest `P` for which `F≥1+d(P−1)+K(s−1−d)`.
Add the remaining `n−bF−P` names at the **first**, nonworking
opening; filling it completely is harmless. Leave gaps `4b` between
initial keys, so openings, filler and subsequent arrivals all fit in
128 bits. This does not assume an initially convenient placement.

Target the full leaf `d` steps **left** of each working vacancy.
Offer up to `b−1` different names strictly between that target's
original smallest and second-smallest IDs. Use exactly the needed
count in the last group. The vacancy to the left is farther away
or tied; filling it cannot make it nearer. Thus every arrival goes
right. At each step the target retains its minimum and still has an
original member above every offered name. Each intermediate full
leaf receives something smaller than its original minimum and still
has an original maximum to send. All displaced old members are
distinct. Each group changes different slots from the previous step:
full leaves lose seed slots from the end, the destination fills from
slot one (zero-based). The working paths are disjoint.

The argument survives reordering or leaving any `H=15,560,640,000`
new names hot, provided the same rule handles the remainder. For the
eight-slot, radius-two witness, at least **280,091,520,000** distinct
cells still change. On drain 217,848,960,000 old members move and
31,121,280,000 distinct lower cuts change. Several changes can share
one publication or transfer line. Do not charge a physical write
per crossing without specifying that tariff.

All 174 `(b,d)` points per scale cover both spacings. At 2 PB `b=8,d=2`
even the unique-nearest variant has 620,086,418,824 leaves. The
right-tie population is the primary price input. Neither is claimed
to maximize stock among all possible expensive traces. They do not
constrain a different insertion order rule, extra indirection, or
free global redistribution.
