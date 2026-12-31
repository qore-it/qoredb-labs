# Finite controls for Lintel layered minima and ordinals

Independent finite controls for [Lintel](lintel-protocol.md). Source:
[`lintel_finite.rs`](../../crates/goals/tests/apron/lintel_finite.rs) with
[`model.rs`](../../crates/goals/tests/apron/lintel_finite/model.rs),
[`owner.rs`](../../crates/goals/tests/apron/lintel_finite/owner.rs) and
[`histories.rs`](../../crates/goals/tests/apron/lintel_finite/histories.rs).
These are small constructed histories, not a production engine, scale model,
price, hardware timing, qualification, promotion or deployment evidence.

## Construction

Each independent owner is a prefix-conditioned Pitch scope at `b=3, d=1`
with full 128-bit keys (32-bit prefix, 96-bit suffix). Two full seed leaves
are built from six fixed ordered seeds in leaf 0 and leaf 1 except that the
first name of leaf 1 (the second full leaf's minimum, issued in layer 0) has
two reserved locations. Descending singleton openings follow Pitch's
right-tie target order: one-based targets 2 then 1 (zero-based old full
leaves 1 then 0). Layer 1 opens the right singleton above leaf 1's maximum;
layer 2 opens the left singleton between leaf 0's maximum and leaf 1's
minimum. An owner with only one opening stops after layer 1.

Every issued noninitial minimum is checked after the layered construction
(before next-week carries) to be the unique exact leaf minimum, the smallest
key of its leaf, at leaf index `> 0`.
The six choices over three events are disjoint and lie in fixed gaps; later
coordinates, opening order and leaf intervals do not change. Layer order is
`second_full_leaf_minimum`, `right_singleton_opening`, then
`left_singleton_opening`. Each layer reserves a fixed contiguous block of
global ordinals; every layer independently permutes its participating owners
over that block. Because blocks increase by layer and owners retain layer
order, every owner's ordinals strictly increase in every permutation.

## Exhaustive counts

`cut_vectors` are the concatenated final leaf-minimum suffixes per owner in
fixed owner/leaf order. They are exhaustively enumerated over both locations
for every issued minimum: `2^m` distinct exact vectors. `ordinal_vectors` are
exhaustively enumerated over all per-layer owner permutations: the product of
layer factorials. All combinations of the two independent sets are allowed.
For each base cut vector, all ordinal vectors are distinct, so identical
suffix cuts can give different ordinal outputs.

| case | owners / scopes | openings | layer sizes | issued minima | cut vectors | ordinal vectors | combined pairs | carry logs / steps |
|---|---|---|---:|---:|---:|---:|---:|---:|
| `equal_pair` | 2 / 1 scope | 2, 2 | 2, 2, 2 | 6 | 64 | 8 | 512 | 128 / 512 |
| `scope_triple` | 3 / 2 scopes | 2, 2, 2 | 3, 3, 3 | 9 | 512 | 216 | 110,592 | 1,536 / 6,144 |
| `unequal_layers_scopes` | 3 / 2 scopes | 2, 2, 1 | 3, 3, 2 | 8 | 256 | 72 | 18,432 | 768 / 2,560 |

Across the three cases: 832 cut vectors, 296 ordinal vectors, 129,536 combined
pairs, 2,432 owner constructions, 2,432 carry logs and 9,216 carry-step checks.
All carrier/factorial equalities are asserted, growth order is checked for
every owner in every ordinal vector, and the two-opening cases include an
unequal-layer and two-scope mix.

## Fixed next-week carry

Every cut history also performs fixed fresh-name carries. First, fresh names
at 1400 and 1450 lie strictly below the target leaf's fixed maximum and above
the varied second-leaf minimum. With two openings both singletons are partial
at distance one; Pitch's right tie fills the rightmost singleton at target
2 to destination 3, then the last-created left singleton at target 0 to
destination 1. Each carry changes two slots, crosses one cut, and displaces
the fixed old maxima 1600/1500 or 1200/1100. With one opening only the
rightmost singleton is filled at target 1 to destination 2, with the same
displaced maxima and two changed slots. The serialized carry logs are
identical across all cut choices; ordinal permutations only assign directory
ordinals and do not change owner state. The carries replace each destination
singleton's minimum by the fixed displaced value (1500 for the right
singleton, 1100 for the left), while every issued name remains a member and
the varied second-full-leaf target minimum stays a minimum.

## Limits

Exhaustive only over these constructed `b=3, d=1` histories with two full
seed leaves, one or two descending singleton openings per owner, exactly two
reserved locations per issued minimum, three small owner/layer cases and the
fixed right-tie carry sequences. Seeds, initial leaf minima, opening order
and future fresh coordinates are fixed. Ordinal positions are synthetic
contiguous reserved blocks, not physical file offsets. No exhaustive Pitch
state space, arbitrary interleaving, adaptive retrieval, byte layout, price,
hardware timing or scale claim is made.
