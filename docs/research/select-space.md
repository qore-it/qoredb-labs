# Select space — minimum switches between two history bands

`qoredb-goals select-space --plan FILE [--json]` tests whether a
piecewise-constant routing table can fit a given **segment count**.
It does not assume that this is the smallest byte representation.
[Select 024](select-024.md) compares it with storing the clocks directly.

## Example

```json
{
  "schema":"qoredb-goals/select-space/v1",
  "task":{"task":"example","failure_family":"correction"},
  "early":[3,8],
  "late":[5,8],
  "budget":3
}
```

Use two nonempty arrays of signed 64-bit event times, in **recorded
order**, totaling at most 4,096 positions. They represent one key on
one visible path. `budget` is a nonnegative 32-bit integer. A delete
also has a position; do not filter it out. Before the second band,
search only the recorded prefix of the first. Thereafter `j` denotes
the number of visible late positions, including zero.

At event bound `t`, return the greatest eligible `(event time,
recorded position)` with time `≤ t`. Find the last segment beginning
at or before `t`. Read late iff `j > through`; otherwise read early.
Apply the same selector **inside** the chosen band, respecting the cut.
Do not treat an arbitrary empty local result as proof of global absence.

| `t` | `through` | Reason |
|---|---:|---|
| signed minimum through 4 | 2 | No winner below 3; at 3 and 4 the winner must be early. |
| 5 through 7 | 0 | The first late position beats early 3 as soon as it is visible. |
| 8 through signed maximum | 1 | Early 8 wins until the second late position ties and wins on recorded order. |

This plan fits. Budget two returns exit 3 with the same witness,
not an approximate route. Exit 0 means it fits; invalid input returns
1. The JSON report binds the exact plan bytes, records the task,
`cells`, `segments`, `conflicts` and `fits`, and explicitly sets
`qualification_evidence:false`. Preserve signed integer endpoints
including `-9223372036854775808` exactly.

## Why the solver is exact

Split the bound axis at the distinct event times and the signed
minimum. Each cell begins at `from` inclusively. Let `a` be the
best eligible early time, if any. Let `h` be the zero-based index
of the first eligible late time at least `a` (any eligible time if
there is no `a`), or the late length if none qualifies.

* With `a`, late first wins at prefix `h + 1` and can never lose to
  early again. The only legal threshold is `h`.
* Without `a`, either band returns absence through prefix `h`. After
  that, late must be read. Any integer in `[0,h]` works.

Intersect consecutive legal intervals. Stop just before the first
empty intersection; take the largest lower bound in the accepted
block. A `conflict` names two cells with disjoint intervals that
prevent extension. Removing the longest feasible prefix from any
optimal partition leaves no more segments than removing its first
segment: delete covered segments and shorten the first surviving
one. Repeat on the suffix. This proves minimum count, not uniqueness.

The [solver](../../crates/goals/src/select_space.rs) takes quadratic
time in the worst case and linear extra space. Tests compare with all
partitions and directly evaluated prefixes on tiny sequences. The
[separate checker](../../tools/select-switch.nu) also uses dynamic
programming on the full study and tests interior bounds. This is
not a lower bound on arithmetic layouts, compressed timestamps or
an index spanning many runs. Neither the witnesses nor the hashes
grant access, select a branch, or certify that all history was supplied.
