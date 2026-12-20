# Reset: generate a design before selecting the next experiment

**Decision before running the search:** withdraw the automatic nomination
of another applied-root comparison. D073's best later sequential local
execution alone needed 673,005 ns against 120,832 ns. Even removing
the reader, preparation, slower ledger interval and everything after
the read left 553,558 ns. A replacement root is a possible component,
not yet a plan to change both costs.

## What has to compete

Keep the [domain contract](../contract.md). One order of externally
visible results does not dictate where execution happens. These are
competing placements of work, not permissions to relax a guarantee.

| Family | What the agreement protects | Work that could leave the critical path | What can kill it |
|---|---|---|---|
| Ordered outcomes, including the proposed applied root | Contents, predecessor and actual decisions | Prepare private inputs and serving state before selection | Current authorization, protected acceptance and applied recovery still dominate |
| Ordered inputs, deterministic execution | Complete interactive transcripts, order, base and interpretation | No separate distributed adjudication before ordering | Post-order probes, contention, replay and determinism across upgrades |
| Participant-owned state with a common close | Durable local effects plus one fenced domain decision | Distribute state and use owner locality | Incompatible owner decisions, a missing participant or an unclosed feed gap |
| Generated owner messages before final order | Exact inputs plus an agreed parent, order and checked reconstruction rule | No return to owners for **validation** after order selection if the parent remains valid | Changed parent or policy, lost message, exponential rule table, fresh barriers and actual installation |

All arms owe a durable majority followed by majority application,
real external dependencies, fresh authority, exact retry, a common
feed and the eight-position recovery union. All owe historical,
branch, temporal, ranked and erasure coverage during turnover and
repair. Give the incumbent any generated rule it can use too.
The same algorithm available to two systems is not an architecture win.

## First falsifier: can owners speak before order is known?

Freeze four closed, overlapping requests made at an empty view. A
separate transaction may write any subset of keys 126–129 before
adjudication. Each key is absent, present at time 5, or present at
time 9. Use all 81 states and all 24 serial orders. Put every balanced
split of the four keys across two owners in the search. An owner can
see only its two local states and the known request shape. It cannot
see the other owner or the order. The decoder learns the order, not
the underlying state. Require the exact verdict of **each** request
including the reason for refusal. All proposed writes have time 5.

* Independent: insert four different keys. Hot: all insert 126.
* Cross: A observes `[127,129)` empty at effective time 5 and inserts
  126. B observes 126 absent and inserts 129. C observes 129 absent
  and puts 127. D observes 127 absent and puts 128. Single-key
  observations are Latest. Inserts require absence. A failed request
  contributes no writes. Check reads before uniqueness.
* Give a simple owner-local execution heuristic even the **final**
  order. Test whether any merger of its two verdict vectors works.
  Compare sending local key state, determining order first, and
  synthesizing new simultaneous encoding and decoding functions.
  Score exactness before any message size. Count table construction
  and the decoder, not just the messages.

Generate one symbol per distinguishable local state class. Merge
two states only if all peer states and every allowed order produce
identical required verdicts. If an omitted distinction matters, show
an actual opposing state and order. Independently check against
QoreDB's ordinary ordered certification, including times and payloads
not used for synthesis. Do not deploy the generated decoder.

Stop on a discrepancy. Even an exact table is only a conditional
validation result. A changed base, incomplete evidence, missing
permission or unknown input requires revalidation or refusal. A
useful hypothesis must change a dependency, not just shrink a
message. No new implementation trial until a common service and
recovery price can distinguish the competing architectures.

## Primary mechanisms reviewed, 2026-12-20

* [Calvin §§3.1–3.2](https://www.cs.umd.edu/~abadi/papers/calvin-sigmod12.pdf):
  consider ordering inputs before execution. Charge discovery and
  recheck when the footprint is not known; do not predict a user's reply.
* [Spanner §§3–4](https://www.usenix.org/system/files/conference/osdi12/osdi12-final-16.pdf):
  consider independently replicated state owners. Charge coordination
  and any clock uncertainty; do not assume synchronized clocks.
* [Block-STM §§2–3](https://arxiv.org/abs/2203.06871): give the
  deterministic control parallel execution and revalidation. A preset
  order does not establish its own durability.
* [Naiad §§2–3](https://sigops.org/s/conferences/sosp/2013/papers/p439-murray.pdf):
  challenge progress in the presence of outstanding work. A dataflow
  frontier is not a transaction decision or a current read barrier.
* [FunSearch, Specification and Evaluation](https://www.nature.com/articles/s41586-023-06924-6):
  allow learned generators to **write a candidate program** for an
  independent evaluator, rather than merely rank an existing list.
  The evaluator and its test distribution still limit the claim.
