# Interactive 012 — what must serialize after a client has seen a value?

Freeze before implementation. Generated decisions, trusted peers, one
local filesystem. Keep the Complete three-voter protocol, current
authorization, atomic writes and eight-position takeover budget of
[Protection 011](protection-011.md). No weaker ACK or silent client
re-execution. This is a bounded correctness and cost experiment.

## Admission

At the illustrative 100 MB/s of 1,000 B decisions, one shared resource
can occupy at most 8 µs/decision with 20% reserve. Grouping four gives
32 µs per group **only for work actually shared**. In 011 the foreground
consumer including reads and checking occupied 1.32–1.41 seconds per
64 successful operations. Removing a few probes cannot close that gap.
Change the dependency: allow clients to execute independently between
pin and close, then share one ordered acceptance and one learned
frontier update for several individually identified results.

First [model](../../tools/interactive-model.nu) every four-client word
over two branches and two keys per branch. Each reads one key at the
common cut, then unconditionally writes one key. Earlier accepted writes
matter, not abandoned intents. A whole-branch guard admits 7,680 of
16,384 attempts vs 11,600 at exact key scope. Reuse reduces 16,384
probes to 11,200. Of 4,096 words, 656 have one dependency level and
64 need four. This is structural headroom, not a latency prediction.

## Fixed semantics

- An authenticated client begins at a fresh majority view. Reads
  precede the final write set. The server tracks the actual observations,
  not a predeclared footprint. A second key may depend on a returned
  value. One branch per transaction; siblings have distinct visibility.
- Point and short half-open interval predicates cover latest or an
  effective-time bound. Track absence as well as matching identities.
  Preserve tombstone evidence even when a range omits the deleted row.
  Equal effective times prefer the later recorded version. Never
  translate missing coverage, a denial or erasure into absence.
- Support blind puts, atomic cross-route writes, insert-if-never-used
  in the selected branch's visible history, and read-only attempts.
  A version that the client saw must still be the selected version at
  its serialization point. No silently changing an interactive choice.
  A changed policy invalidates the old transaction. Recheck authority
  before serving; no stale answer after revocation.
- Assign an ordered position to every newly decided attempt, including
  aborts and read-only results. Only committed writes create domain
  versions and update deliveries. Bind the original actor, domain,
  branch, request ID, pin, reads, constraints, writes and outcome.
  Return the original receipt and verdict on exact retry, reject an
  altered use of the same identity. A transport failure is not an abort.
- Up to four fresh decisions per ordinary cohort. No unrelated public
  result before majority acceptance and application. Recover an
  accepted group intact, never just one of its votes. Bound recovery
  in **individual positions**, including the entire unresolved group.
  A nonvoter must replay aborts and receipts as well as live values.

## Controls and schedule

Compare **Serial** per-intent probes, **Ordered** shared predicate
probes with ordered conflict checks, and **Parallel** dependency
levels for independent validation. Use identical pin semantics,
input order, retry rules, group durability, replicas and projection
work. Compare against whole-branch refusal on an actual stale base.
Parallel certification is not permission for parallel visibility.
Measure what was shared and what remained serial, including proposals,
aborts, read-only results, learner bytes, checks and time.

One measured release run. Cross all three paths with 0/8 earlier
decisions and interruption after acceptance or after application before
the client receives its answer. Rotate path order after each of the
four blocks. Each cell must exercise overlapping dynamic clients,
disjoint writes, a phantom in an empty range, branch-scoped uniqueness,
write skew, time selection with a later correction, a read-only client,
private sibling divergence, policy change and a mixed interrupted group.
Recover on the surviving majority, reject changed retries, install the
history into a nonvoter, promote it, then remove a donor and verify
history, receipts, visibility, authorization, feeds and further writing.

Reject the path on any inconsistent answer, wrong abort, no real-time
serial explanation, hole, missing outcome, double delivery, partial
group, stale authority or irrecoverable acknowledged history. Record
every timing miss: 250 ms per healthy group close, 2 s takeover and
2 s exclusive replacement switch. No reroll. Do not train a predictor
or optimize thread scheduling unless the exact dependency structure
and total cost justify it. No general SQL, deployment or PB claim.
