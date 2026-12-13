# Release space: how much can become final before another durable dependency?

`qoredb-goals release-space --plan FILE --json` searches a finite
design space. It uses **logical positions**, not bytes, pointers or
ballots, as the unit of uncertainty. It has no engine dependency, does
not write the goal archive, and cannot qualify a design.

Use [synthesize](distinctions.md) to ask *which facts distinguish two
required answers*. Use this tool when the unknown is *how much progress
each possible observation could safely authorize*. An actual protocol
may not be able to realize the bound. See [Origin 015](origin-015.md)
for the experimental contract, extension and counterexamples.

## Inputs

```json
{
  "schema":"qoredb-goals/release-space/v1",
  "task":{"task":"toy","failure_family":"publication"},
  "recovery_positions":8,
  "payload_bytes_per_second":100000000,
  "useful_bytes_per_position":1000,
  "reserve_percent":20,
  "cycle_us":100,
  "layouts":[
    {"name":"three","marks":3,"quorum":2,"losses":[1,2,4]},
    {"name":"five","marks":5,"quorum":3,"losses":[1,2,4,8,16]}
  ]
}
```

One wave is a collection of irreversible endorsements of **one**
candidate extending one protected parent. All subsets can persist;
no mark waits for another mark in the wave. A common prior history,
interpretation, exact validation and recoverable state for every
possible cut are prerequisites, not consequences of the solution.
A set with fewer than `quorum` positives cannot release a position.

Bit `i` names witness `i` (starting at zero). Each `losses` entry
is a maximal set of witnesses whose states could be unavailable on
takeover. Include a mask for **each correlated failure**, not just
the number of copies. Every submask, including no loss, is implied.
Do not add masks together at runtime. The old epoch must be fenced
on the entire complement of an allowed missing set. Silence is not
a checked negative. A deployment requiring recovery from any majority
must include the corresponding losses, not just singletons.

Use 1–16 uniquely named layouts, 3–12 marks per layout, strict
majority or higher quorum, and 1–64 distinct nonempty maximal masks
covering every witness. No mask may hide a quorum. A surviving set
too small for progress can give a zero guarantee. Recovery allowance
is 1–1,000,000; rates and cycle are positive integers, reserve is
0–99%, CLI input at most 4 MiB. The integer ceiling is

```
required_positions = ceil(payload_bytes_per_second × cycle_us × 100
                     / (useful_bytes_per_position × 1,000,000 × (100 − reserve_percent)))
```

This prices a **non-overlappable** release cycle. Do not insert client
latency, a per-replica wait that can overlap, or total batch CPU time
as that cycle without evidence.

## Exact finite solution

Let `B` be the recovery allowance. `R(S)` is the cumulative number
of **consecutive** irrevocable positions when mark set `S` is present.
Require monotonicity and `R(S) = 0` below quorum. When witnesses `L`
are lost, `S` and `S − L` can look identical. Therefore
`R(S) − R(S − L) ≤ B`. Conversely, for visible positives `V` all
compatible sets lie between `V` and `V ∪ L`. Monotonicity makes
the endpoint checks sufficient for this uncertainty test.

Let `d(S)` be the fewest deletions of allowed missing sets needed
to leave a subquorum. For an eligible set:

```
d(S) = 1 + min d(S − L)    over losses L that intersect S
R*(S) = B × d(S)
```

The deletion sequence is a **proof**, not a schedule requiring
simultaneous failures. Each step relates two separately possible
histories under one allowed loss. Summing the inequalities along
any such sequence gives an upper bound. The shortest one is tight:
deletions that suffice on a superset suffice on a subset, and taking
one allowed deletion first can shorten the distance by at most one.
Thus the same table meets every constraint at once. It dominates
every other admissible table pointwise, not just in expectation.
The [solver](../../crates/goals/src/release_space.rs) uses subset
order, `O(2^n × number_of_losses)` work for the table. The optional
two-by-two trade search examines pairs of complements and assignments
of their differing bits. [Independent replay](../../tools/origin-check.nu)
instead enumerates unions of outages, then relaxes how many witnesses
may remain.

## Reading the result

`release[S]` and `count_only[S]` are indexed by positive mask.
`healthy` uses every mark. `guaranteed` is the minimum after losing
any permitted set. `chain` lists masks giving a shortest deletion
certificate from full participation. `worst_gap` is the largest
interval under loss. Use `Frontier::bounds(visible, missing)` only on a
checked observation; it returns no range for overlapping or unsupported
masks. `meets` compares the guaranteed width with the required width.

For a count-only rule, a maximum-size loss of `k` marks can remove
`min(k, s)` from some set of each size `s`. Therefore its best step
count is `ceil(max(0, s − quorum + 1) / k)`. A `trade` gives two
high sets that must reach the guaranteed width and two low sets
that cannot. Identical per-witness occurrence counts mean their summed
weights are equal, contradicting separation by a scalar threshold.
`null` does **not** establish weightedness. Arbitrary nested quorum
predicates can express the whole table: require `R*(S) ≥ j` for
position `j`. This is not an advantage over an equally flexible log.

Exit 0 means at least one layout was not ruled out, 3 means none,
1 means an invalid plan or execution failure. The report binds the
exact plan bytes. A digest is not a signature or proof that evidence
is independent. For the frozen example:

```sh
qoredb-goals release-space --plan docs/research/origin-plan.json --json > /tmp/opencode/origin-report.json
nu tools/origin-check.nu docs/research/origin-plan.json /tmp/opencode/origin-report.json
```

## Beyond independent waves

[`release_space::causal`](../../crates/goals/src/release_space/causal.rs)
also covers two active zones with arbitrary irreversible dependencies.
`bound(parents, a)` enumerates crash cuts for 2–16 topologically
numbered events. Each parent mask lists prerequisites; `a` selects
zone A. `path` gives indistinguishable cuts leading to a one-zone
history. `Depth::push(zone, parents)` takes zero-based prior event
indices, in one pass, and returns the exact bound in **multiples of B**.
It needs one height and zone per event, and two maxima. No enumeration
or learning is needed for the online calculation.

Only include an edge if the destination **cannot persist** without
the source having persisted. The same process issuing two asynchronous
writes does not establish that property. Overstating dependencies may
make an infeasible design look viable. Neither API issues marks,
commits data or authorizes service.
