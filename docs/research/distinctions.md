# Generating alternatives from counterexamples

`qoredb-goals synthesize` is a **design tool**, not a qualification gate.
It answers a narrower question than "which database should we build?":
which combinations of observable facts could distinguish all the
answers a particular contract requires, even after the stated losses?
It generates combinations beyond the named controls. It can reject
**all** of them, including the controls.

## Before running it

1. Refresh the design space at a new architecture decision, after a
   material change in evidence, or before claiming novelty. Search recent
   primary work and older equivalent mechanisms. Record the date, versions,
   closest control, mechanism to adopt, incompatible assumptions and what
   would change the decision. [Example review](architecture-frontier.md).
   This is operator work, not an automatic literature monitor.
2. Make separate proposals that change different constraints. Try to
   remove work, move it to a different participant or time, or derive
   it from facts another goal already needs. Include the strongest
   conventional combination with the same privileges and optimizations.
   Consult `designs` before reopening a recorded failure.
3. Freeze **what must be observable** independently of all proposals.
   Specify legal inputs, negative controls, on which side of a fault
   information is reachable, timing of exposure, and exactly which facts
   are common for free. The implementation under test is not the oracle.
   Attack the control with the same counterexamples.
4. Generate actual candidate readings for the same cases. A channel is
   something a real participant could obtain under those assumptions,
   not an answer label supplied by the proposer. Give a new primitive
   a concrete production and failure path. The search can recombine
   supplied primitives, not invent unspecified operations.

## Input and result

Example: after the previous publisher disappears, three different
histories require three different retry outcomes. A full record might
be sufficient, but are there distributed alternatives? Save as
`target.json`:

```json
{
  "schema": "qoredb-goals/target/v1",
  "task": {"task": "example", "failure_family": "retry"},
  "loss_budget": 0,
  "worlds": [
    {"id":"a","context":"same-cut","required":10},
    {"id":"b","context":"same-cut","required":20},
    {"id":"c","context":"same-cut","required":30}
  ]
}
```

Create `channels.json` using the SHA-256 of the **exact target bytes**,
including any final newline, in place of `HASH`:

```json
{
  "schema": "qoredb-goals/channels/v1",
  "target_sha256": "HASH",
  "channels": ["journal","first","second"],
  "controls": [
    {"name":"direct","channels":["journal"]},
    {"name":"partial","channels":["first"]}
  ],
  "readings": [
    {"id":"a","values":[1,0,0]},
    {"id":"b","values":[3,0,1]},
    {"id":"c","values":[2,1,0]}
  ]
}
```

```sh
target/debug/qoredb-goals synthesize --target target.json --channels channels.json --json
```

The output contains two inclusion-minimal sets, `[journal]` and
`[first,second]`. The second was not nominated. `partial` fails on
`a` versus `b`. Under one arbitrary channel loss all three channels
are needed; under two even the entire inventory fails. A change of
budget requires a new target and binding.

- `context` is trusted information already known to the observer.
  Compare only worlds in the same context. Do not leak an outcome via
  this partition. `id` joins rows and identifies examples; it is never
  a channel. Each readings row must match the corresponding world ID,
  with one value per channel in header order.
- `required` and `values` use opaque unsigned 32-bit equality classes.
  Assign them by **exact** equality within the relevant column, not a
  truncated hash. A confirmed absence can have its own label. `null`
  means unavailable: it cannot distinguish anything, including a known
  value. It is not a fourth outcome for a client.
- `loss_budget` is the maximum number of arbitrary channel erasures
  **in addition** to unavailable readings. Independence is a physical
  assumption to check. To model a correlated outage, repeat all affected
  worlds in another public context and set every affected column to
  `null` there. Do not count two records in one failure domain as two
  independently protected copies. Undetected corruption and mixed cuts
  require separate tests.
- Limits: 2–2,048 worlds, 1–12 channels, 1–32 named controls, 4 MiB per
  CLI input. Names follow the goal framework's identifier rules. The
  solver rejects mismatches, duplicate identifiers and a vacuous target.
  The digest detects drift, not a biased or malicious case generator.
- Exit 0: at least one set separates the cases. Exit 3: no set separates
  them; inspect `impossible` for a blocking pair. Exit 1: invalid input
  or I/O error. The command writes no archive entries and cannot change
  any product verdict, evaluation rule or model.

## Why the search works

For each pair requiring different answers, form the set `D` of channels
readable and different in both worlds. A proposed set `S` survives any
`k` losses exactly when `|S ∩ D| > k` for every such pair. Otherwise
losing just that intersection makes the observations insufficient.
Equal difference sets give the same constraint; keep one witness for
each. Enumerate all subsets. Separation is monotone, so a separating
set is minimal if removing any one member breaks it.

This is a small extension of [test cover](https://arxiv.org/html/1212.0117v1),
not a new combinatorial result. It follows the [design continuum](https://arxiv.org/html/1907.05443v1)
idea of exposing recombinable choices, here applied to recoverable facts
instead of data layout. The solver is exact **for the supplied table**.
Its results are necessary distinctions, not a constructive decoder,
proof of a legal timing path, or an optimizer for physical cost.

## When to narrow

For each promising combination, build a decoder or protocol that has
access **only** to those facts. Check it against the frozen oracle and
a separately implemented search. Reject combinations relying on two
incompatible states, unbounded replay, hidden synchronization, forbidden
data or a cost transferred to another goal. Don't prefer fewer columns:
one column can contain the whole database.

A model can propose mechanisms and adversarial cases. A counterexample
should change the responsible choice, not the target. When an inventory
is exhausted, vary a constraint or primitive, not just its name. Test
newly generated candidates on fresh cases. If several credible mechanisms
share an unmeasured assumption, move to one comparative implementation
that tests it. Stop generating more finite examples of the same fact.
Only a later, independent joint qualification can establish product success.
