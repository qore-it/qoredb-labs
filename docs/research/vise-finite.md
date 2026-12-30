# Finite controls for Vise prefix costs and correction sectors

Post-screen controls for [Vise](vise-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/vise/finite.rs) with
[`model.rs`](../../crates/goals/tests/vise/finite/model.rs),
[`suffix.rs`](../../crates/goals/tests/vise/finite/suffix.rs) and
[`pages.rs`](../../crates/goals/tests/vise/finite/pages.rs).
`finite::verify()` returns the read-only JSON report; the parent test wires
the `QOREDB_VISE` envelope and protocol hash.

These are exhaustive enumerations on an abstract read-only model, not a proof
for arbitrary handle codes, not a hardware measurement and not qualification,
promotion or deployment evidence.

## Prefix orientations and suffixes

Four disjoint complete `b` by `b` components have `4b²` prefix labels, each
initially pointing at its left or right token; each token has capacity `b`.
All `2^(4b²)` orientations are feasible initially. A suffix chooses two
component indices `A` (six choices) and adds a complete `2b` by `2b` suffix
between `L_A` and `R_B`, where `B` is the complement. Its `4b²` new labels
are distinct from the prefix labels. Cost is the number of old prefix labels
initially pointing at a suffix endpoint, `L_A` or `R_B`; suffix labels and
late choices are not charged.

For each orientation the cost for suffix `A` is

```
2b² + sum_{i in A} x_i - sum_{i not in A} x_i
```

where `x_i` is the number of component `i` prefix labels initially pointing
left. Brute force over all orientations and all six suffixes gives:

* **`b=1`**: 16 orientations, 6 suffixes. Minimum worst cost **2 = 2b²**;
  maximum worst 4. Exactly 2 minimizing orientations (all left or all right),
  matching `C(1,0)^4 + C(1,1)^4`. Expected cost is **2** for every suffix
  (sum 32 over the 16 orientations); every orientation's average over the six
  suffixes is also exactly 2.
* **`b=2`**: 65,536 orientations, 6 suffixes. Minimum worst cost **8 = 2b²**;
  maximum worst 16. Exactly **1,810** minimizing orientations, matching
  `C(4,0)^4 + ... + C(4,4)^4` (1,810). Expected cost is **8** for every suffix
  (sum 524,288 over the 65,536 orientations); every orientation's average over
  the six suffixes is also exactly 8.

The all-left orientation (and symmetrically all-right) is a policy witness:
its cost is exactly `2b²` for every suffix. For any orientation, averaging over
the six suffixes gives `2b²` because each component belongs to `A` in three
suffixes and to `B` in three, so its average contribution is `b²/2`. Thus an
adversarial suffix can always force at least `2b²`; an oblivious uniform
suffix also has expectation `2b²`. No predictor using the same action set can
promise fewer than `2b²` in the worst suffix.

## Explicit final assignments and forced moves

Every suffix token in `L_A ∪ R_B` has capacity `b`; the `4b` suffix tokens
therefore have total capacity `4b²`, exactly the number of suffix labels.
Every suffix label has both endpoints in that token set, so any feasible final
assignment fills all of them with suffix labels and leaves **zero** prefix
labels there. The remaining `4b` non-suffix tokens also have total capacity
`4b²`, exactly the `4b²` prefix labels. Hence every prefix label initially at
a suffix endpoint is forced to move, and no prefix label initially at its
non-suffix endpoint needs to move.

The checker constructs an explicit balanced cyclic suffix assignment and, for
every orientation and suffix, checks every prefix and suffix label endpoint,
no repeated name, exact capacity `b` at all `8b` tokens, and that changed
prefix count equals the initial-label cost. It checked **96** final
assignments for `b=1` and **393,216** for `b=2`, with zero violations.
Separately, enumerating all balanced suffix orientations found **2** feasible
assignments out of 16 for `b=1` and **90** out of 65,536 for `b=2`.
For `b=1`, enumerating all 256 endpoint assignments of the complete 8-label
final graph for each of the six suffixes yielded exactly **2 feasible
assignments per suffix** (12 total), all with the prefix forced to its
non-suffix endpoint.

## Correction-sector pressure

This is a separate small `b=1` checker for two unrelated gadgets. Each gadget
has 16 prefix orientations and 6 suffix choices = 96 states; a narrow decision
is corrected in 48/96 states (1/2).

* **Packed page with one decision from each of two different gadgets**:
  all 16 component pairs, 16² orientation pairs and 36 independent suffix
  pairs were enumerated. Every component pair has 6,912 touched pages out of
  9,216 = **3/4**; every fixed orientation pair has 27/36 = **3/4** across
  independent suffix pairs.
* **Separated page with one gadget decision and unrelated positions**: touched
  fraction is **1/2** (48/96). Two decisions from the *same* gadget are
  correlated: 5/6 when their orientation sides agree and 2/3 when opposite.
  The 3/4 figure thus relies on independent unrelated gadgets, not merely two
  arbitrary old decisions.
* **Layout comparison**: eight decisions packed one from each game per
  sector use 4 sectors and have expected 3 touched; one per sector uses 8 and has
  expected 4 touched. All 105 perfect matchings of eight decisions, 256
  orientation pairs and 36 suffix pairs were checked against a free layout
  planner: its minimum worst touched sectors is **4** for every orientation
  pair (also the maximum of that minimum), so packing cannot beat touching
  all four used sectors in the worst case. With one per sector the
  worst over suffixes ranges from 4 to 8 depending on orientation. This bound
  assumes the correction layout is fixed before the independent suffix
  choices, with at most two gadget decisions per sector.
* **Prefilled/wide counterexample**: a previously issued wide answer needs no
  correction, so wide+narrow is touched 1/2 and wide+wide 0. With the
  first of two positions already corrected, the second still requires
  a sector rewrite when both are wrong (24 of 96 states for components
  zero and one, including all orientations). Do not count an earlier
  correction as a fresh write.
* **Charge separation**: only old prefix decisions enter the cost or sector
  touched count. Suffix edges, suffix choices and late encoding contribute
  **0** transferred counts; historical corrections are not promoted to a
  weekly rate here.

## Limits

The prefix grid is exhaustive only for `b=1,2`; the correction-sector checker
is exhaustive only for the stated `b=1` two-gadget model. It does not model
hardware timing, byte encoding, a weekly arrival rate, hot allowances, scale,
a general layout theorem, qualification, promotion or deployment. The parent
report handles the hot-allowance formulas and large-scale arithmetic.
