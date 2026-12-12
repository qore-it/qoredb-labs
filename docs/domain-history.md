# Designing for a whole domain's transactional history

**Decision:** what is the least coordination needed to keep all nine
promises as the domain grows? Distinguish the work needed to decide a
transaction, to serve a current answer and to preserve the record for
decades. No design here has qualified.

The [scale model](scale-model.md#what-the-floor-rules-out) makes a full
history pass a days-long operation even at the 2 PB floor. There is
no fixed upper size. Derive costs from the live conflict set, selected
history and actual changes, and explicitly account for the cases where
those sets become the whole domain.

## Start with the design space

Organisations are not interchangeable samples. Before choosing a storage
or model family, force every design through the same contrasting cases.
These are adversarial shapes, not assumptions about any particular owner.

| Shape | Pressure | What cannot be traded away |
|---|---|---|
| Many small independent writes, then one contested balance or unique key | Order, conflict detection and tail latency | Real-time precedence, exact outcomes and bounded retries |
| Interactive cross-partition workflow with a conditional write based on an empty range | Coordination, phantoms, stale ownership | Serializable strong mode, all-or-nothing publication |
| Long-lived cases with corrections, private forks, deletion and text search | Historical selection, invalidation, changing ranking corpus | One labelled view across every query family |
| Continuous ingest while a years-behind consumer catches up and a storage tier is replaced | Live/backfill interference, rebuild cost, retention | No missing transaction, premature reclamation or unbounded maintenance debt |
| Two unrelated organisations, one overloaded or restoring | Shared-resource contention and isolation | No cross-domain visibility, identity collision or hidden per-organisation failure |

Keep three axes open. A solution on one axis does not select the others.

| Axis | Mechanisms to contrast | Decisive question |
|---|---|---|
| Decide | Partition owners coordinating each transaction; one compact ordered batch decision; parallel dependency validation with deterministic closure before exposure | Does coordination follow actual conflicts or the entire fleet? What happens on a hot predicate or a failed participant? |
| Serve | Eager indexed state; replay from independent materializations; transfer conditions on older answers across a verified change interval | Does a current joint read need to synchronize every serving path? |
| Preserve and adapt | Partition-local history; immutable time slices; shared ancestry with independently placed and verifiable history units | Can we change placement, schema and hardware without breaking the oldest cut or keeping unbounded live metadata? |

The first discriminator is on **serving** because one counterexample
can invalidate a proposed representation of history for multiple other
goals. The ordering and renewal questions remain independent constraints,
not assumed solved by that check.

## When a new algorithm or model earns an experiment

| Opportunity | Cheap test before building | Reject if |
|---|---|---|
| Learn a transaction's likely conflict footprint to pre-stage validation | Compare perfect advance knowledge to batched deterministic validation; count the irreducible real-time and durability fences | Even perfect predictions do not remove a wait, or a miss can bypass exact predicate checking |
| Invent a shared representation of what changed and what stayed true | Compare an exact joint observation with the best incremental control and try nonlocal counterexamples | It needs full replay or loses a version, absence distinction or ranking dependency |
| Learn which projections, evidence and cold units to co-locate or regenerate | Give an offline oracle future accesses, the same migration bandwidth, pins, cost and failure limits as an automatic rule | No headroom after movement, maintenance, model operation and worst-case fallback |

First estimate the value of perfect information. If the best possible
choice saves `Δ` work per decision, and a miss adds `P` over baseline,
then even an optimistic predictor with miss fraction `p` and overhead
`C` saves at most `(1−p)Δ − pP − C`. Include amortized training in `C`.
When `Δ ≤ C`, do not train. Otherwise derive the allowable miss rate
from the required **net** saving and test correlated misses and tails
separately. A model may propose a proof, initiate a checked placement
change or predict work. It cannot certify its own answer or erase the
deterministic recovery path. Use separate permitted training and held-out
workloads; no raw cross-organisation training is implied.

## Three competing designs for current reads

| Design | What makes an observation current | Constraint to attack | Where it wins |
|---|---|---|---|
| **Eager state**: partitioned transactional indexes with immutable historical roots | Publish a closed transaction after its affected state, constraints and required serving indexes agree. Share unchanged roots across cuts and branches. | Coordination and write amplification follow the affected partitions and indexes. Hot constraints and broad text updates can dominate. | Predictable reads against fully maintained indexes; no catch-up at query time. |
| **History and projections**: durable order plus independent incremental indexes | Resolve the target cut, then wait for the relevant projection, replay its exact missing changes or use a declared historical view. Include per-predicate validation and time-versioned corpus statistics in the strong control. | Freshness of a joint read can depend on its slowest input. Replaying long gaps competes with ingest and repair. | High update rate if independent consumers keep up. An indexed delta can be cheaper than proving non-interference. |
| **Transferable observations**: history plus reusable conditions for answers | Close the same logical interval once. Let a read bring its earlier answer and explicit validity conditions to that interval, rather than moving every index to the reader's cut. | Must prove completeness, including negative facts and nonlocal ranking changes. A certificate can cost as much as the index; dense changes can invalidate everything. | Potentially useful when independent projections lag but many observations remain valid or become valid again. |

All three must supply the **same** post-invocation freshness fence for
strict-current reads, an atomic ordered feed, and durable retry outcomes.
No free sequencer, perfect partition key, trusted client timestamp or
unbounded deferred work. A per-shard "latest" vector is not a closed cut.
Without a fence or coverage, wait within budget, compute exactly from
authority, or refuse explicitly. Refusal counts against useful service.

## Candidate: one interval, different questions

1. **Authority.** Address versions and facts by logical identity. Store
   payload in independently verifiable, movable units. A recoverable
   decision closes the ordered transaction, dependencies, intent and
   outcome over all participating units. A cut names the lineage, ordered
   prefix and interpretation (schema, selector, policy, scoring version).
   Resolve uncertain decisions before exposing a dependent prefix.
   One possible topology stages payload and per-partition decisions
   in parallel. A fenced ordering group closes a batch by predecessor,
   ordered membership, validation results and durable participant
   commitments. The group never needs the historical payload; it must
   still resolve a stalled participant, validate cross-partition reads
   and fence old owners. A prepared fragment is invisible. A published
   decision without a delivered ACK is retryable, never undone. No
   visible hole may be filled retroactively. The ordering group's
   critical path and head-of-line stalls are explicit failure risks.
   The local fused lane is not a replicated protocol.
2. **Interval.** For each closed interval, keep the path of committed
   versions as authority. Derive a summary of first and last selected
   versions by changed identity, plus evidence of *any* intervening
   touches. Compose only adjacent intervals with the same interpretation;
   verify intermediate identities. Cancellation is permitted in a
   projection, never in the authoritative sequence. A directory of
   immutable subintervals could serve different lags; count its construction,
   retention and validation even if built after ACK. Until independently
   checked and anchored, a summary is unusable.
3. **Question.** A prior result carries conditions for reuse, including
   negative space and dependencies outside the returned rows. Combine
   these with one verified interval ending at the requested cut. A
   current range might be empty again, a conflict validator might still
   need to reject, and a feed must still emit both transactions. A
   ranking can change without changing any matching posting. Return the
   whole observation at one cut or none of it. An unchanged result does
   not authorize a write or advance a consumer's cursor.
4. **Lifecycle.** Fork from an immutable ancestor and keep a private
   ordered overlay; never combine unrelated branches or reinterpret an
   old schema implicitly. Retention, erasure and authorization fences
   dominate reuse, including after restore. Move physical copies and
   rebuild projections behind checked mappings; retire only redundant
   representations after checking all pins, descendants, fallback and
   repair obligations. Verify old cuts while new ones advance.

This is a research **hypothesis**, not a proposed change to the public API.
For `u` distinct touched identities and `m` actual mutations in a gap,
the direct summary costs `O(u)` entries versus `O(m)` replay. A full
summary can still be too large for a point query. A useful design must
bound work for the selected predicates, count the cost of finding *all*
relevant entries, and include base-answer construction and misses.
`u = m` is a real workload, not an outlier to discard.

## Stress every design against the same nine goals

| Goal | Obligation or reason to reject |
|---|---|
| G01 | Demonstrate online split, reindex, recluster and tier changes without a global history walk, operator-managed partitions or invalid old cuts. |
| G02 | Count useful durable bytes/s, tail latency, conflict retries and catch-up debt under concurrent ingest, queries, verification and movement. |
| G03 | In strong mode, validate the actual dynamic read and predicate set including empty ranges, uniqueness and read-only transactions against real-time order. A snapshot equality check is insufficient. |
| G04 | Shared ancestors may move; a private deletion cannot leak into a sibling. An old pin, fork or needed fallback blocks unsafe reclamation. |
| G05 | A point answer must distinguish deletion, missing coverage and policy restrictions. Tombstones are not equivalent to no prior version. |
| G06 | A late correction can change an effective-time range without changing the latest answer. Require exact cut-bound pagination or re-evaluation. |
| G07 | Select visible versions first. Rank inside that corpus with exact ties, filters and coverage. Keep corpus-wide dependencies even for an unchanged posting list. |
| G08 | Recover old positions and transition to live output under backpressure. No net-change summary may replace a transaction or change its order. |
| G09 | Compare total placement, network, proof, compute, history and repair costs. Let a learned policy initiate useful layout work only inside deterministic safety fences; compare an automatic rule with the same rights. |

## Prior art and the claim at risk

Neither immutability, delta maintenance, predicate validation nor ranking
sensitivity is new. Relevant controls include:

- [Serializable MVCC](https://doi.org/10.1145/2723372.2749436): testing
  recent writes against predicates. Compare against that, not a full
  read-set scan.
- [DBSP](https://www.vldb.org/pvldb/vol16/p1601-budiu.pdf): incremental
  maintenance with signed changes. Count its maintained state, and allow
  the control to cancel offsetting changes too.
- [IntegriDB](https://doi.org/10.1145/2810103.2813711) and
  [SEEMless](https://eprint.iacr.org/2018/607): range completeness and
  versioned lookup with negative evidence. A hash by itself does not
  prove either completeness or freshness.
- [Immutable regions for top-k](https://doi.org/10.14778/2535568.2448941)
  and [time-travel retrieval](https://doi.org/10.1145/3673791.3698421):
  result stability under changing weights and reproducible ranking under
  changing corpus statistics.

The proposed distinction is **substituting one verified interval for
multiple independent progress barriers across different semantics**,
including when a previously invalid result becomes valid again. Give the
control the same local optimisations. If it can share the same information
at equal or lower cost, record integration, not an architectural discovery.
This literature check is not a novelty or priority claim.

## First falsifier: a joint read across a lagging interval

Before storage or timing, check the information required. Use one
latest-view **empty live range and exact top-1 text result together**.
The ranker is a deliberately small single-term model, not a product
ranking choice. With `N` live documents, total length `L`, length `l`
and term frequency `f`, rank by decreasing
`4fL / (4fL + L + 3lN)`, then increasing key. This is the BM25
term-frequency factor up to a common positive multiplier. Return the
new score, not just the same key. The query has no other filters.

For an unchanged matching set, compare `(x + 3l) / f` at mean length
`x = L/N`, smaller first. Each competitor gives the old winner a linear
constraint. Their intersection needs at most two endpoints with exact
tie inclusivity. Building that interval examines all old matching rows
in this model. Reuse only if the range stays empty, no surviving matching
version changes, the new mean is inside, and the exact interval is
available. Otherwise require a new evaluation; missing evidence is not
proof of no change.

Freeze the checks:

- Find an indistinguishable pair for a term-only shortcut: same old
  winner and corpus totals, same nonmatching insertion, different new
  winners. One counterexample kills that shortcut.
- Enumerate three matching rows, lengths 1–6 and frequencies
  `1..min(length,3)`, plus one nonmatch changing from length 1 or 16 to
  each length 1–16. Compare every reuse and every refusal to independent
  full ranking. Require **zero wrong answers**, no missed safe winner
  in this unchanged-posting slice, and both reuse and invalidation.
- Compose whole transactions across a transient phantom and a rank
  reversal. Check both intermediate and final cuts. Test a matching
  replacement with the same content, missing or reordered intervals,
  changed branch, tampered summary, and an attempt to mix answers from
  different cuts. Require explicit refusal or re-evaluation. The history
  must still expose the transient events in order.
- Stop on a violation. Passing admits only a comparison of **shared
  versus independent evidence**; it does not establish production
  freshness, strict serializability, durability, cost or multi-PB scale.
  No assumption that a compact answer implies a compact interval.

## Observed result

The term-only shortcut fails. Two old corpora have the same two matches,
same lengths (1 and 4), same old winner and score, and the same document
frequencies. The first row contains the term once; the second contains
it once in one world and twice in the other. Adding a **nonmatching**
14-token document moves the mean from 2.5 to 6⅓. With two occurrences
in the second row, the crossover is at 6. Only that world changes
winner. An unchanged posting list *within* each world is not enough.

The two-bound test agreed with full integer scoring on **108,000**
enumerated transitions: **103,038** safe rescoring cases and **4,962**
requiring a new winner. These are counts of deliberately enumerated
cases, **not** expected cache hit rates. In the joint example a
two-key transaction inserts a phantom and changes the winner; a later
transaction removes the phantom and restores the winner at a different
score. The final current range can be empty while the predicate was
touched and both feed entries still exist. Missing, reordered, spliced,
wrong-branch or edited evidence did not authorize the joint answer.

```sh
cargo test -p qoredb --locked --offline --test domain_history -- --nocapture
```

This is a finite model in `crates/engine/tests/domain_history.rs`.
It uses a trusted closure computed from **all** intervening transactions,
positive-length documents and a fixed latest query. Zero length denotes
a tombstone in this model only. The verifier reads the whole changed-key
summary, not the new corpus. Hashes detect divergence from that closure;
they do not establish its truth, freshness or durability. No support for
arbitrary scoring, historical predicates or actual branch storage follows.

## Decision: test the shared cost, not the local ranker

The semantic shortcut is refuted; conditional reuse survives this slice.
**No architectural advantage over a strong incremental control has been
shown.** Give both sides the same ranking bounds, cancellation, committed
order and batched requests. Do not compare against naive full rescoring.

For one interval, let `S` be extra preparation, validation and retention
cost of shared evidence, `B` the corresponding cost for the strongest
control, `q` comparable joint reads, `s` and `b` their mean evidence costs
including misses, exact fallback and refreshed base answers. In one
consistent cost unit the candidate needs `S + q·s < B + q·b`. If `S ≥ B`
and `s ≥ b`, there is no crossover. A cost crossover is not a latency
pass: also bound the serialized coordination, sustained queues and oldest
unverified interval. Parallel RPCs are not sequential barriers.

The discriminating test is a **dependency and work trace**, not a
bigger corpus. Give a range, a text view and a validator different
starting cuts, then require one common target during a split and ownership
change. Compare against a single batched request over independently
maintained deltas with shared transaction metadata. Include no lag,
repeated hot keys, disjoint cold writes, a late correction and a missing
participant. Charge exact fallback and preparation to both. Count the
minimum ordered exchanges after the freshness fence, distinct authority
records touched and retained metadata. Stop if the control can derive the
same result with no more coordination or work, if completeness requires
consulting every cold owner, or if preserving the other goals erases the
gain. Then change the unit of coordination, not the encoding of the summary.

[Discovery 001](research/architecture-discovery-001.md) subsequently found
equivalent coordination in the bounded trace. The active question has
moved to the [publication decision](campaign.md).
