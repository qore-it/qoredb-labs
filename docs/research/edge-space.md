# Edge space — one placement for every page

`qoredb-goals edge-space --plan FILE [--json]` tests whether a
fixed partition of related versions can store every requested
window as **one self-contained data record per group**. It
returns a witness, a first-fit control and the minimum peak size
for each exact group count. It does not time the read, supply the
address or prove that the data can be shared. See [Edge 023](edge-023.md)
for separate costs of authorization, locating the group and repair.

## A case that separates first fit

```json
{
  "schema":"qoredb-goals/edge-space/v1",
  "task":{"task":"example","failure_family":"shift"},
  "record_bytes":4361,
  "views":[
    {"cohort":1,"windows":[[{"source":0,"start":1,"len":4096}]]},
    {"cohort":1,"windows":[[{"source":0,"start":2,"len":4096}]]},
    {"cohort":1,"windows":[[{"source":0,"start":0,"len":4096}]]},
    {"cohort":1,"windows":[[{"source":0,"start":3,"len":4096}]]}
  ]
}
```

The views contain four ranges of one immutable source. At width
4,361, two adjacent starts fit together. First fit in input order
pairs the middle two, then needs two singletons. The exact cover
pairs the outer starts with their immediate neighbors: masks
`[5,10]` rather than `[3,4,8]`. Bit `i` names the zero-based view
at index `i`. Minimum peak sizes for 1, 2, 3 and 4 groups are
4,387, 4,361, 4,361 and 4,348 B. At 4,347 even a singleton fails.

## Model

`windows[j]` is the sequence of immutable source intervals needed
for logical window `j`. Concatenate runs in the listed order.
Intervals are half open. Use different `source` identifiers for
different literals even if the bytes happen to match. A group is
legal only within one declared `cohort`. Membership is fixed over
all windows. Never infer permission from equal sources or cohorts.

For group `S` and page `j`, merge the union of the ranges **by
source** to obtain `U`. Let `R` be the original number of runs
before merging. The [serialized layout](../../crates/goals/src/edge/bundle.rs)
charges `64 + 16 + 160 + 8|S| + 4R + |U|` bytes: physical guard,
header, five proof siblings, member descriptors, ordered recipes
and distinct source bytes. Take the largest record over the
windows. Given arbitrary independent source bytes and no
payload-dependent side information, the answers expose `|U|`
bytes and require at least that many bytes of information. The
particular header and proof costs are layout assumptions, not
information lower bounds. A locator can carry some of `U`; charge
that redundancy elsewhere.

The [solver](../../crates/goals/src/edge_space.rs) prices every
compatible subset. To cover mask `M` with `k` groups, try each
nonempty subset `S` containing the lowest set bit. Minimize
`max(weight(S), best(M without S, k−1))`. Only the empty mask
can use zero groups. This enumerates every legal partition without
needing permutations of the groups. Equal peaks choose the smaller
first mask and a deterministic optimal suffix. Subset search costs
`O(n·3^n)` after pricing and uses `O(n·2^n)` state.

`frontier[k−1]` is null when no compatible partition into exactly
`k` groups exists. `best` chooses the fewest fitting groups then
the minimum peak. `first_fit` takes the first compatible existing
group that still fits, otherwise opens another. A null result is
not an empty answer to a query.

Inputs: 1–12 views, 1–32 corresponding windows each, 1–32 runs
per window, positive lengths totaling at most 4,096 B per window.
Offsets and source IDs are unsigned 32-bit, as is the exclusive
end. The record budget is 1–65,535 B. Exit 0 requires a fitting
cover; 3 means no fit, and 1 rejects invalid input or a command
error. `plan_sha256` binds the supplied bytes. All results have
`qualification_evidence:false`.

The [tests](../../crates/goals/tests/edge_space.rs) also enumerate
partitions over literal source-byte sets. The [independent verifier](../../tools/edge-cover.nu)
checks the full nine-view study. Neither decides placement balance,
cacheability, acknowledged durability, trusted root selection or
the meaning of an application's queries.
