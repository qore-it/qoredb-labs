# Ballast finite controls

Labs `08732f73`, 2026-12-30. Bounded independent control for
[Ballast](ballast-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/ballast/finite.rs) with
[orientation](../../crates/goals/tests/ballast/finite/graph.rs) and
[transcript](../../crates/goals/tests/ballast/finite/transcript.rs).
Generated cases only; no hardware, qualification or deployment claim.

## Saturated-core orientations

Each token is a simple bipartite edge assigned to one endpoint with
capacity `b`; vertices are `2b` core left, `2b` core right, and two
outside left leaves. Its neighbors are `b-1` distinct old core-right
vertices plus one other core-right vertex. All endpoints and neighbor
sets are verified distinct and simple. Feasible assignments are found by
exhaustive enumeration of every orientation.

| `b` | stage | edges | orientations | feasible | forced on leaves | off leaf |
|---:|---|---:|---:|---:|---:|---:|
| 1 | before new edge | 4 | 16 | 2 | 2 | 0 |
| 1 | after new edge | 6 | 64 | 2 | 2 | 0 |
| 1 | one core edge removed | 5 | 32 | 6 | — | 2 assignments |
| 2 | before new edge | 18 | 262,144 | 90 | 90 | 0 |
| 2 | after new edge | 20 | 1,048,576 | 90 | 90 | 0 |
| 2 | one core edge removed | 19 | 524,288 | 459 | — | 153 assignments |

The intact `K_(2b,2b)` core consumes all core capacity, so every feasible
assignment places every leaf edge on its leaf; both graphs also have an
explicit constructive placement (before leaves are one short, after all
vertices are full). Removing core edge `L0-R0` admits a low-load
counterexample: at `b=1`, a leaf edge sits on core with leaf load 0 and
core load 1; at `b=2`, leaf load 1 and core load 2 against capacity 2.

Simple non-orientable control: `K_(2,3)` with `b=1` has 5 vertices,
6 edges and capacity 5. All 64 orientations are infeasible (0 feasible,
edge excess 1). Total orientations checked across both controls:
1,835,184; total feasible 649.

## Old-leaf transcript counting

Model: `old_slots` fixed global positions bijectively hold the old leaf
names; a history is a permutation. For `b=2`, a visible leaf reveals one
distinct exact old name-to-position pin; for general `b` it reveals
`b-1`. The transcript also names the visible leaves. Fixing `s` visible
leaves therefore leaves at most

```
(old_slots - s*(b-1))!
```

compatible permutations per distinct transcript per scope. Two independent
scopes multiply the bound. The adaptive selector visits distinct leaves
in ordinal order and emits their cyclic successors. Conditioning on
the visible leaves and pins can only shrink a transcript bucket.

Exhaustive permutations (`N=old_slots`, `b=2`); `dist` is
`compatible_count x transcript_count`.

| scopes | N | s | selector | histories | transcripts | max | bound | dist |
|---:|---:|---:|---|---:|---:|---:|---:|---|
| 1 | 4 | 1 | fixed | 24 | 4 | 6 | 6 | 6×4 |
| 1 | 4 | 1 | adaptive | 24 | 12 | 2 | 6 | 2×12 |
| 1 | 4 | 2 | fixed | 24 | 12 | 2 | 2 | 2×12 |
| 1 | 4 | 2 | adaptive | 24 | 20 | 2 | 2 | 1×16, 2×4 |
| 1 | 5 | 1 | fixed | 120 | 5 | 24 | 24 | 24×5 |
| 1 | 5 | 1 | adaptive | 120 | 20 | 6 | 24 | 6×20 |
| 1 | 5 | 2 | fixed | 120 | 20 | 6 | 6 | 6×20 |
| 1 | 5 | 2 | adaptive | 120 | 60 | 2 | 6 | 2×60 |
| 2 | 4 | 1 | fixed | 576 | 16 | 36 | 36 | 36×16 |
| 2 | 4 | 1 | adaptive | 576 | 144 | 4 | 36 | 4×144 |
| 2 | 4 | 2 | fixed | 576 | 144 | 4 | 4 | 4×144 |
| 2 | 4 | 2 | adaptive | 576 | 400 | 4 | 4 | 1×256, 2×128, 4×16 |

At `b=3,N=6` the test also visits all 720 assignments for each
selector and `s=1,2,3`, now with two pinned ordinals per leaf.
Zero rows exceed the factorial bound. Minimal arithmetic: at `N=6,b=2`,
`s=1` gives `5!=120` per scope (`120²=14,400` for 2 scopes); `s=2` gives
`4!=24` per scope (`24²=576` for 2 scopes).

## Caution and limits

This counts only old leaf-name permutations compatible with the revealed
ordinals and named visible subset. It does **not** include or charge a
full old-page read, prebuilt transfer state, other information sources,
metadata/search, or reuse of an audit or repair read. Finite enumeration
fixes `b=2,3`, small `old_slots` and generated selectors; factorial
arithmetic is a counting bound, not a byte, hardware or promotion claim.
