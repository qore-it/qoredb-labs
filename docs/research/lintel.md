# Lintel: a boundary that answers also needs a position

**Storing the minimum only once does not make it free to find its
answer.** With 32 high bits, 29 slots and radius two at 2 PB,
the old cut-only lower bound is 1,986,303,969,113 B. Returning the
global decision position from the resident route raises the bound to
**2,662,631,338,557 B**, over the entire 2,048 GB allowance. This
counts information before the first storage read. A directory that
only locates an independently stored position need not pay this
second amount in memory.

[Protocol](lintel-protocol.md) · [Calculation](../../crates/goals/tests/apron/lintel.rs) ·
[Small histories](lintel-finite.md) · [Tenon](tenon.md) · [Replay](tenon-replay.md)

## Keep the cuts fixed and change the answers

Take [Fret](fret.md)'s reachable histories. In one scope an active
prefix `i` starts with `Fᵢ` full leaves, then opens `Pᵢ` singletons
in descending target order. Its `jᵢ=Fᵢ−1+Pᵢ` noninitial minima
are all real members. Give away the first pivot, singleton owners,
occupancies, addresses, allocation, CPU and all other free inputs
independent of the specific assignment. No old position or caller
hint is supplied. A query on any current minimum must return the
correct ordinal without inspecting a leaf or the ordered log.

First build the initial full leaf of each active owner. Treat the
next `Fᵢ−1` full leaf builds as blocks of `b` insertions each, in
increasing key order. The first insertion in each block issues a
minimum. The next `Pᵢ` blocks are single insertions in the reserved
gaps, each opening a singleton. Complete the extra filler after these
blocks without changing any minimum. No later operation in this
construction moves a previously issued minimum out of the directory.
The **next** week's carries can move it; the bound is at the old cut.

Shuffle blocks across owners, preserving their order within each
owner. Fill that scope's preassigned decision positions in this
order, preserving the 1,351/450 mix. Block sizes can differ. Sorting
the returned pivot positions recovers the complete word of owner
indices. Distinct words must therefore have distinct resident states.
If `J=Σjᵢ`, there are

```
J! / ∏ jᵢ!
```

such words. A weaker witness groups owners of equal construction
shape and permutes one issuance layer at a time. A group of `a`
owners with `j` noninitial minima each then gives `(a!)^j` words.
These are alternatives, not two independent charges.

Now vary the actual minimum in each of Fret's dedicated suffix
intervals, keeping the local insertion order and future coordinates
unchanged. The exact-minimum route distinguishes the cut vectors on
queries, including nonmembers. For **each** vector the same shuffle
choices remain available. Multiply these counts and combine the two
scopes independently. This does not equate a digest of the layout
with coverage, or add a maximum from a different history. For the
29-slot case the largest joint witness has 179,462,420,224 leaves.
The separate largest tested stock is 188,668,304,016. A fixed design
must accept both histories.

## Checks and decision

The [layer checks](lintel-finite.md) covered 129,536 combinations,
including unequal layer sizes and a separate mixed-scope toy example.
The [block check](../../crates/goals/tests/apron/shuffles.rs)
exhausted all 20, 560 and 1,680 interleavings for owner lengths
`[3,3]`, `[3,3,2]` and `[3,3,3]` including their different physical
lengths. Sorting the first positions recovered each word. The scale
calculation never permutes across the fixed scope assignment.

Use [directed logarithms](../../crates/goals/tests/folio_pilot/logs.rs),
summing factors through 4,096. For larger `n`, enclose `ln(n!)`
between `n ln n−n+1` and that amount plus `ln n`. Subtract upper
denominators from lower numerators; round logs down in Fret's
1/65,536 bit units. Use the stronger of the two certified counts.
Maximize the *combined* count per scope, add, then round up to bytes.
With one active owner the order term vanishes, as checked at `h=0`.

| 2 PB, 32 high bits, radius two | Last excluded slots | First not excluded | Required B at that point |
|---|---:|---:|---:|
| Position retrieved later | 28 | 29 | 1,986,303,969,113 |
| Equal-shape layers | 36 | 37 | 2,042,285,509,220 |
| All order-preserving shuffles | 37 | 38 | 2,041,463,084,611 |
| Explicit 48-bit field in addition to cut state | 43 | 44 | 2,039,320,576,733 |

At 37 the combined count is still 2,086,431,866,649 B. Across
23,790 geometries at 2 PB the single-copy screen leaves 15,577
with delayed position lookup, 12,899 with immediate lookup and
9,924 with an explicit six-byte position. Four complete copies
leave **none** for immediate lookup. At 10 PB even the one-copy
cut-only screen excludes the tested grid. A passing lower bound
is not an implementation. Adaptive reads, extra paid information
or a placement not determined by the same local history can change
the decision. [Apron](apron.md) prices both choices.
