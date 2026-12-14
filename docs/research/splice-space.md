# Splice space — what must a late edit open?

Two planning commands, both with `--plan FILE [--json]`. Neither
authorizes an edit. The [study](splice-022.md) separates bytes
supplied late, bytes already protected, and the cost of serving the
result later.

## `qoredb-goals splice-space`

How many bytes and hashes are needed to prove this specific edit of
a pinned base? Give each candidate the same earlier knowledge.

```json
{
  "schema":"qoredb-goals/splice-space/v1",
  "task":{"task":"example","failure_family":"position"},
  "base_bytes":100000,
  "pages":[1024,4096],
  "access":"Pinned",
  "limit_ns":13896,
  "flight_ns":5297,
  "edits":[
    {"at":1,"remove":0,"insert":1},
    {"at":99999,"remove":1,"insert":0}
  ]
}
```

All edits are in **original** coordinates. `insert` is a count, not
the new bytes. Insert at offset 1 and remove the last original byte:
the length stays 100,000 but the intervening suffix moves. At 1,024 B
open just 1,696 bytes, carry a 2,232 B local proof, and finish exactly
at the deadline. One more ns of propagation blocks the plan. The
4,096 B alternative misses even at zero delay.

The canonical [frontier](../../crates/goals/src/splice/cover.rs)
is a cut of the **old** tree. Make consecutive pages, splitting the
leaf count in half at each branch, smaller half first. For an interval
unbroken by an interior cut, `Keep` inherits the whole measurement;
`Drop` also needs its old summary to reconstruct the anchor. `Open`
supplies an entire cut leaf, even if only one byte is retained. A cut
at a boundary does not open either leaf. Multiple cuts within one
leaf open it once. Reassemble retained subtrees, exposed fragments
and literals in order, splitting the output list in half recursively.
This gives the coarsest proof under those rules, not an optimum over
all dynamic strings, commitment schemes or tree shapes.

`inherited_bytes` in the command report counts just unopened reused
subtrees. `body_hashed` includes the old open bytes, the retained
fragments of those leaves and all new literals. It excludes the
separately priced command hash. `new_nodes` counts materialized new
leaves plus output merges; `base_index_bytes` is the prior directory
if used. See the [frozen rates](splice-protocol.md#prices-and-measurement).
`site_ns` includes 160 ns of binding; `zero_ns` adds the larger of
local proof fetch and command delivery. `ready_ns` adds one flight.
The three sites are assumed to have independent resources.

`access` may be `Pinned`, `Missing`, `Withdrawn` or `Foreign`.
Only `Pinned` permits reuse. A separately supplied replacement with
no copied bytes does not need a base. This assumes a separate valid
grant to write the new object; **it cannot bypass a denied write**.
Output eligibility and the time ceiling are distinct. A null
`max_flight_ns` means ineligible or too costly even at zero.

Inputs: 1–32 distinct positive page sizes, base and output in
1…16,777,216 bytes, at most 65,536 leaves per base and at most
1,024 nonempty edits with strictly increasing starts and disjoint
removals. Oversized pages can represent a single short leaf; page
size itself is bounded to 16,777,216 bytes. The two clocks below
and above are nonnegative integers at most 10¹² ns.

## `qoredb-goals field-space`

How many possible columns could **one prior binary layout** serve
when each equal-sized record gets a one-byte overwrite of the same,
as-yet-unknown column?

```json
{
  "schema":"qoredb-goals/field-space/v1",
  "task":{"task":"example","failure_family":"column"},
  "records":8,
  "row_bytes":12500,
  "max_depth":16,
  "flight_ns":0,
  "limit_ns":13896
}
```

All records use the same ordered partition. One leaf per record
opens and is resealed whole. At depth `d` in a record, each proof
needs `d` siblings. The [price](splice-fields.md) is monotone in
leaf length and depth. Find the largest passing length `L[d]` by
integer search. Then distinguish two bounds:

* `F[d] = max(L[d], 2·F[d+1])` is the most bytes entirely serviceable
  in the subtree. Any smaller positive capacity can be realized by
  shortening leaves or using one leaf. Cap this bound at the row length.
* `G[d] = F[d+1] + G[d+1]` bounds passing bytes when room is also
  needed for an unserviceable remainder. At least one child must
  contain a gap. The other child cannot cover more than `F[d+1]`.
  The last level has `F = L`, `G = 0`. An uncovered leaf alone
  also gives zero. Use `G` only when full coverage is impossible.

If the row fits `F[0]`, split as needed to cover it fully. Otherwise
construct one full child and put the residual in the other,
recursively. This attains `G[0]`: the [implementation](../../crates/goals/src/splice/fields.rs)
returns an ordered witness and checks its coverage. It also tests
all 677 binary tree shapes through depth four on smaller instances.
The selected witness need not minimize bytes among tied winners.

The example gives `F[0] = 1056` but **904** affordable columns,
not 1,056, in a 12,500-byte row. The other 11,596 bytes still need a
leaf. `min_trees = ceil(row_bytes / covered)` is a necessary count
of concurrently prepared alternatives, **not** an achievable packing,
an index-sharing guarantee or a reason to train. When none fit,
the count is null. `prior_index_bytes` prices a complete directory
for this witness, including the joins between records.

Inputs: 1–256 records, nonempty rows, at most 16 MiB together and
depth 0–16. The result is exact for one specified family of
templates and serialized proof work per site. It does not constrain
other encodings, joint multiproofs across records or more independent
verification resources.

## Verdicts and trust

Exit 0 requires **some** eligible page for the requested splice, or
**all** columns for a field layout. Exit 3 reports a valid blocked
plan, including any partial witness. Exit 1 rejects invalid input or
reports a command error. Reports bind the exact plan bytes and have
`qualification_evidence:false`.

The [byte implementation](../../crates/goals/src/splice.rs) checks
openings against a separately trusted root. Relative hashes are not
signatures or content-independent object identities. Verify the
current grant, scope, predecessor, request and complete ordered
projection together. A plan's geometry cannot prove any of those.
No proof supplies an absent base, authorizes a private fork, or
establishes retention, erasure, freshness or durable publication.
