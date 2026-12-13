# Envelope: price the publication step a workload can afford

`qoredb-goals envelope --plan FILE --json` answers a planning
question: **how slow can one shared, nonoverlapping step be before
some request has to miss its deadline?** It also computes the least
pending memory needed at a proposed price. It does not get to drop a
request, waive a dependency or count preparation as publication.

Use [release-space](release-space.md) first to bound simultaneous
irrevocable decisions under loss. Use this tool to price waves of
that width, not to infer the width from a preferred throughput.
See [Mix 017](mix-017.md) for the mixed-size experiment.

## A small counterexample

Save this as `plan.json`. The units are integer nanoseconds and bytes.
Both requests are offered at zero. Each needs one unit of serialized
work in addition to the fixed step. The first lane can start now.
The second has a body that will only be ready at five.

```json
{
  "schema":"qoredb-goals/envelope/v1",
  "task":{"task":"toy","failure_family":"mixed"},
  "frame_ns":10, "probe_ns":2, "hold_bytes":10,
  "width":2, "reserve_percent":0,
  "lanes":[
    [{"at_ns":0,"ready_ns":0,"by_ns":3,"serial_ns":1,
      "held_bytes":2,"after_other":0,"hot":false}],
    [{"at_ns":0,"ready_ns":5,"by_ns":10,"serial_ns":1,
      "held_bytes":2,"after_other":0,"hot":false}]
  ]
}
```

```sh
target/release/qoredb-goals envelope --plan plan.json
```

The merge admits a fixed delay of two: `[1,0]` closes at three,
`[0,1]` at eight. Both requests occupy four bytes until the first
completion. Under fixed arrival tickets lane one precedes lane zero
on ties, so the first lane cannot meet three even with a free step.
Change its `after_other` to one: now neither model can meet three.
A real joint observation is not a queue priority.

## Contract

- The two lanes are ordered lists with nondecreasing `at_ns` within
  each. Zero-based lane one wins simultaneous ticket ties. A wave
  takes a total of one through `width` fresh FIFO heads. It preserves
  the declared order within each lane. A merge may reorder across
  lanes **only** as allowed by the supplied dependencies. Fixed
  tickets also require a prefix of global arrival order after each
  wave. Within a wave merge heads in arrival order, lane one first
  on ties. No one is complete until the whole wave finishes.
- `ready_ns >= at_ns` is a fixed external release, not a guessed time
  for unfinished work. `by_ns` is the last acceptable wave finish;
  subtract any post-publication work before calling the solver. Times
  are relative to one closed frame. `after_other` counts positions
  that must have **finished earlier** on the opposite lane. A wave
  can include at most one `hot` job. The study uses this to require a
  separate current read for each update on a dependency chain.
- The duration of a wave is `ceil(100 × (step_ns + Σ serial_ns)
  / (100 − reserve_percent))`. `serial_ns` must be positive. Include
  only nonoverlapping service here. This is a conservative service
  reservation, not a statistical model of interference. Pending
  bytes are charged from offer to release. At equal times return
  completion credits **before** applying arrivals. A burst cannot
  be smoothed by pretending it was offered later.
- Bounds: at most eight positions per wave, 0–99% reserve, positive
  frame and pending capacity, time fields at most 10¹² ns, positive
  held bytes with total fitting `u64`. The product of the two lane
  lengths **each plus one** must be 2–65,536. One lane may be empty.
  Each dependency must fit the opposite lane. A cycle is infeasible,
  not an invitation to ignore an edge. The CLI accepts at most 4 MiB
  per plan. Unknown fields are rejected.

The solver trusts the planner to supply **all** real dependencies,
valid work prices, compatible commands, enough protection and the
right deadline semantics. It does not authorize reordering already
exposed results. A returned path isn't a serializability proof. If
readiness depends on previous choices, worker assignment, corruption,
aborts or a changing physical layout beyond these inputs, the model
must change.

## Reading and checking a result

`merge` and `ticket` each contain a maximum integer `step_ns`, the
peak pending bytes and a witness (`take`, `start_ns`, `end_ns` for
each wave). `null` means no feasible path **even at zero fixed
delay**. `min_hold_bytes` is for merge at `probe_ns`; `null` means
even an unlimited buffer cannot save it. Exit 0 means the merge fits
the probe and capacity, 3 means it does not, 1 means invalid data or
an execution error. The report binds the exact plan bytes and has
`qualification_evidence:false`. It cannot write the design archive.

The [forward solver](../../crates/goals/src/envelope/solver.rs)
uses the number of closed positions in each lane as a state `(i,j)`.
Every move strictly increases at least one count. At a given state
the released bytes `F` are fixed. If `A(t)` is cumulative bytes
offered strictly before `t`, the peak during a candidate move ending
at `t` is `A(t) − F`. Find the first arrival that would exceed
`F + capacity`. Its timestamp is one more deadline for this move.
This handles arbitrary idle periods and simultaneous arrivals without
placing a buffer dimension in the search.

Keep the earliest feasible completion at each state. It dominates a
later one, because it can wait and has exactly the same remaining
obligations. For every eligible wave, start at the later of that
completion and its latest readiness. Check its finish against the
earliest deadline, including the memory deadline. Feasibility is
monotone in fixed delay and capacity; binary search their boundaries
separately. With `S` prefix pairs, `N` jobs and width `w`, the graph
uses `O(Sw² + N)` space; a feasibility pass costs
`O(S(w² + log N))` after construction. This is an offline ceiling,
not code to put on the commit path.

The [reverse checker](../../crates/goals/src/bin/mix-audit/reverse.rs)
instead starts at frame end and asks for the **latest** start that
can still reach a feasible suffix. It uses one dimension for fixed
tickets. It checks a winning value and one nanosecond more, the
least buffer and one byte less, and the relevant impossibility
cases. The [small exhaustive test](../../crates/goals/tests/envelope.rs)
also enumerates idle time and arbitrary subsets on 128 tiny plans.
The Rust `Plan::dispatch` and `dispatch_limited` methods are causal
comparators, not replacements for these optimality checks.
