# Gate space — which evidence must reach publication?

`qoredb-goals gate-space --plan FILE [--json]` answers two different
questions about a proposed protocol:

1. **Can any permitted release path bypass required evidence?** Test
   even a fallback too slow to meet the deadline, and even a path
   that happens to be down in the current scenario.
2. **With the specified outages, how much one-way delay fits?**
   Return a feasible path and the first integer miss, or distinguish
   a broken dependency from a budget that fails at zero delay.

This is a planning test. `qualification_evidence` is always false.
An action named “durable” does not prove anything about storage.
Define its evidence and the relevant loss model before assigning a
price. See [Ingress 021](ingress-021.md) for the same calculation
joined to finite calendars, a CPU trace and interrupted recovery.

## Example

Save as `guard.json` and run the command above. All times are
nonnegative integer nanoseconds.

```json
{
  "schema": "qoredb-goals/gate-space/v1",
  "task": {"task": "example", "failure_family": "pair"},
  "limit_ns": 14,
  "probe_ns": 3,
  "required": [0, 1],
  "disabled": [],
  "nodes": [
    {"name": "owner-A", "ns": 5, "flights": 1, "paths": []},
    {"name": "owner-B", "ns": 3, "flights": 2, "paths": []},
    {"name": "checked", "ns": 5, "flights": 0, "paths": [[0, 1]]},
    {"name": "fallback", "ns": 12, "flights": 0, "paths": [[0, 1]]},
    {"name": "eligible", "ns": 0, "flights": 0, "paths": [[2], [3]]}
  ]
}
```

The last node is the release gate. Indices are zero-based. An empty
`paths` list means a source, not an impossibility. A nonempty list
offers alternatives: choose **one** inner list and wait for **all**
its prerequisites. An inner list must be nonempty and may refer
only to distinct earlier nodes. A disabled action cannot run.

At propagation `L`, an available action adds `ns + flights × L`
to the earliest time at which a full alternative is available.
Sources start at zero. The example takes
`max(5 + L, 3 + 2L) + 5`: it ends at 14 for `L = 3` and 16 for
`L = 4`. The 3 ns probe passes. Disable node 1 and no route exists.
Instead make the fallback use just `[[0]]` and disable node 3:
the probe still fits, **but the plan fails**. A route that could
release at 17 ns without B is a safety defect.

## Reading the result

- `bypass` identifies the first avoidable required node in list
  order. Its witness uses zero delay and disables only that node.
  A timing result is not admissible if this field is non-null.
- `probe` is a witness at `probe_ns`, even when late. Each witness
  includes the full `support` as `[node, alternative]` pairs (null
  alternative for a source) and one `critical` chain. A chain alone
  is **not** the evidence needed to release.
- `best` is the last passing delay and `miss` the next failure.
  If zero already misses, `best` is null. If the gate cannot be
  reached, all three timing witnesses are null. With `unbounded`
  true, a path with no propagation costs fits: `best` is a witness
  at `limit_ns + 1`, not a maximum. Positive integer flight counts
  would make even one such action unaffordable at that point.
- Exit 0 requires a safe graph and a reachable, timely probe.
  Exit 3 is a bypass, unavailable gate or missed probe. Exit 1 is
  invalid input or a command error. `plan_sha256` binds the input
  bytes, not a canonicalized equivalent.

## Method and limits

Each required action contributes its own bit. A conjunction inherits
the union of its input masks. Alternatives inherit their intersection.
This works because the graph is acyclic and monotone: withholding
one fact cannot enable another path, and available paths may share
work. For a fixed delay, choose the minimum over alternatives of
the maximum dependency time. This too is monotone in delay, so use
integer bisection. The [tests](../../crates/goals/tests/gate_space.rs)
also enumerate alternative choices on small graphs.

The [solver](../../crates/goals/src/gate_space.rs) accepts 2–8,192
uniquely named nodes, up to 128 alternatives per node, 65,536 input
references overall, and 1–128 distinct required actions other than
the sink. Input times are at most 10¹² ns; flight counts at most
1,024. A single propagation parameter applies throughout.

Serialize shared workers explicitly. There is no implicit contention,
bandwidth, backpressure, joint capacity or correlated failure model.
Do not put incompatible histories into two branches and assume both
can be used at once. Model unavailable grants, missing material and
incompatible epochs separately. Test predicate correctness on real
bytes and test the resulting prices in [prefix space](prefix-space.md)
or a [service envelope](envelope.md) before interpreting a fit.
