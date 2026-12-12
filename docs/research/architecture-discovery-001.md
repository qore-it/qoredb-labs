# Which part of a domain needs to coordinate?

**Decision: investigate how a transaction becomes irrevocable, not another
way of packaging reads.** The shared interval matched, but never reduced,
the batched control's post-fence exchanges. Its one-request representation
often carried more evidence. The much harder question is who can still
acknowledge a transaction when ownership changes. If closing a domain
prefix requires collecting a reply from every owner that ever existed,
neither fast projections nor a better predictor fixes that.

This is a design study under the [frozen rules](discovery-protocol.md).
The [primary-source comparison and scale model](discovery-controls.md)
separate known mechanisms from proposed combinations. There is no
multi-host, multi-PB, production latency or novelty claim.

## Compare systems, not independent features

Use one authoritative history per domain. A strong transaction must see
one legal serialization including its actual reads, empty predicates and
real-time predecessors. No externally visible speculative result. Keep
payload, decision, dependencies and exact retry outcome recoverable before
ACK. A feed position names an immutable ordered prefix, not a shard cursor.
Pin interpretation, permissions, branch and coverage with each view.

**A — Partitioned state with history.** Replicated owners coordinate
affected partitions and indexes. Versioned roots preserve old cuts;
offload older payload into independently verifiable units. Use a commit
timestamp plus a verified closed frontier for a resumable domain feed.
Best reason to choose it: few surprises on fresh indexed reads. Hard case:
many indexes and owners participate in a hot conditional write.

**B — Ordered history with independent projections.** Stage immutable
payload and validation evidence in parallel. Close a compact ordered
batch with a fenced, replicated decision, never just a reservation.
Use exact conflict-range validation and retry records. Independently
maintained views can answer at the target by applying a batched set of
missing changes. Best reason: decouple physical movement and view work
from publication. Hard case: one stalled dependency blocks the batch, or
projection debt consumes the available bandwidth. This is the reference
composition, not a selected implementation.

**C — History with transferable answers.** Keep B's publication and renewal
rules, but compile shared intervals that let earlier views prove their
answers valid again. Purposefully change only the serving dependency.
If C cannot beat B with the same local optimisations, do not count a
new data structure as a different coordination architecture.

**D — Participant decisions with sparse domain closure.** Let owners
prepare and validate dependency groups using the actual footprint. Move
the obligation to prove *who may still make an externally visible
decision* into a renewable, fenced set of publication rights. Seek to
close the order from the active decision groups, not from every storage
owner. A signed lease by itself is insufficient: previously acknowledged
transactions cannot disappear when the lease expires. This is an open
protocol question, not a presumed fast path. Compare against B with
distributed batch construction and A with overlapping quorums.

| Joint constraint | A: state | B: ordered history | C: transferable | D: sparse closure |
|---|---|---|---|---|
| G01 automatic administration | Split and rebuild versioned trees online | Seal, relocate and regenerate projections | Also bound interval construction and retirement | Automate ownership changes without split authority |
| G02 useful ingest | Charge participant and synchronous index fan-out | Charge serial batch closure and slowest dependency | Same plus foreground/background evidence work | Charge validation, retries, fencing and unresolved groups |
| G03 strong transactions | Lock or validate real predicates; coordinate outcome | Validate actual footprint against ordered conflicts | Endpoint reuse cannot replace path checks | Prove acyclic, real-time-compatible closure through handoff |
| G04 writable branches | Persistent roots and private changes | Fork at a cut, ordered private overlay | Bind summaries to immutable lineage | Fence every affected branch, preserve old pins |
| G05 point/history | Versioned lookup and precise absence | Indexed base plus verified suffix | Carry absence only with complete coverage | Verify identity independent of changing owner |
| G06 ranges/time | Snapshot-bound dual time indexes | Merge corrections at fixed cut and cursor | Fresh effective-time evidence required separately | Preserve range-wide closure through splits |
| G07 text | Update visible postings and corpus statistics | Versioned postings plus exact missing changes | Recheck changing score dependencies | Supply one stable corpus cut before ranking |
| G08 replay/live | Merge only through a proven frontier | Stream closed decisions; bound catch-up | Never stream a net summary as history | Prove every delivered prefix stays fixed after recovery |
| G09 cost and learning | Optimize placement and reindexing with checked actions | Optimize hot projections, tiers and verification scheduling | Charge certificates, fallback and invalidations | Charge witnesses, revocation, repair and extra replicas |

These are requirements and risks, not checkmarks. For **every** design
keep an automatic deterministic fallback, compare learned actions with
the same privileges, test rollback before retirement, and preserve old
readers through replacement. Profile small hot transactions, interactive
workflows, version-heavy branches and streaming backfill separately.
Repeat with unrelated domains using identical keys, different policies
and one neighbour restoring. Reject leaks or starvation even when the
aggregate improves. Do not pool training data or infer one organisation's
workload from another.

## A dependency test that changed the decision

The earlier [rank and phantom counterexamples](../domain-history.md#observed-result)
established what information a reader needs. Here the question is how
many times it must wait. In `crates/engine/tests/domain_history/trace.rs`
the fence supplies an identical, trusted directory to both designs.
The parent covers decisions 1–3; two new owners split `[3,5)` after 3.
Decision 4 writes both children. The target is 6. The range, text and
predicate each start at a different permutation of 0, 2 and 4, or all
are current. Validate against replay of the original requests.

- **Shared** emits a changed key's first and last rows in each elementary
  cut interval and ownership epoch. Keep evidence even when effects cancel.
- **Batched** asks each owner for the three changes at once. A live range
  needs the final value if touched since its own cut. A conflict predicate
  needs to know whether the last touch is newer than its cut. Neither needs
  an intermediate before-image. For text, retain the first before-image
  **after the text cut** and the final row. Deduplicate per owner and key.
  Both arms can combine requests without waiting on a previous reply.
- Count a change record and an owner coverage header as one logical record
  each. Include an empty response. Count one preparation update per input
  mutation folded, not per byte or CPU instruction. Each lagged plan reads
  six decisions and seven mutation records once, including failed cases.
  Both have the same starting observations and current fallback projection.
  Preparing a starting rank certificate requires evaluating its old matching
  set; this is common work, not a free way of serving arbitrary queries.

Totals for **six independently prepared, successful lagged requests per
shape**. Contacts and depth are per request; the other columns sum all six.

| Shape | Adaptive contacts / depth, both | Preparation updates C / B | Retained and served records C / B | Exact fallback slots, each arm |
|---|---:|---:|---:|---:|
| Repeated writes, phantom appears then disappears | 3 / 1 | 42 / 32 | 48 / 38 | 0 |
| Disjoint writes, range ends occupied | 3 / 1 | 42 / 28 | 60 / 46 | 0 |
| Late correction to a matching version | 5 / 2 | 42 / 28 | 60 / 44 | 60 |

All **21** healthy cases agreed with full replay, including three
already-current cases needing zero post-fence exchanges. All **36** missing
or stale-child cases withheld the entire answer. In the late case the
recorded winner changes, while the corrected key's most recent effective
version is still the original. The trace answers the latest query only.
The first harness incorrectly assumed even the already-current disjoint
range was empty. It now takes that range from the actual cut, without
changing the inputs or the lagged precondition.

**Why depth ties.** In this placement the reader cannot distinguish
a missing required child or a new conflicting fact locally. At least
one post-fence response phase is necessary for a lagged read. The
three owner requests are independent so one suffices to collect the
evidence. Asking for an exact rerank *after* detecting a miss needs a
second phase, not a second freshness fence. Both can instead request
the entire ten-slot fallback projection from the two children in the
first batch. This costs 180 additional requested slots across the 18
healthy lagged cases instead of 60 on demand. One phase is not a free
fallback. These are logical exchanges, not network latency observations.
An independent dependency scheduler generates elementary intervals for
C and independent suffix requests for B. It coalesces ready requests
by owner in each wave, cross-checks both depth counters and the adaptive
contact count, and distinguishes a real pointer dependency from fan-out.

**Verdict: equivalent coordination.** B retained fewer records in 16
lagged comparisons and tied in two (128 versus 168 total). This does
not establish a general cost ordering. For example, caching C once per
shape across the six permutations would reduce its construction work;
B can also cache common elementary intervals and project them locally.
That changes physical reuse, not a serial dependency. Counts omit
serialization size, CPU, directory construction and trust establishment.
No claim about arbitrary predicates, multi-term search or a failed fence.
Reopen only if a new placement or protocol saves a *necessary* exchange
or shows an amortized advantage over equally cached B including misses.

## What is worth learning?

**Address prediction.** Count dependent retrieval waves after a common
freshness fence, before exact validation and durable publication. Known
keys fit in one batch; perfect prediction also takes one. For a pointer
whose value selects a remote key, reading the pointer then the key costs
two waves. Perfect address foresight could fetch both in one. This
requires enough speculative capacity and permission to read both on the
same cut. If the entire candidate set fits, deterministic prefetch also
takes one. An external user decision still requires that user's response.
Always validate the actual range, absence and dependency set.

For a concrete ceiling take two equiprobable alternatives but room to
prefetch just one. Without a signal the best guess costs **1.5** waves
on average, foresight **1**. A predictor missing with probability `p`
costs `1 + p + C` in equivalent waves if an incorrect prefetch adds
no further queueing and `C` includes model overhead. To save `s` versus
that control requires `p + C ≤ 0.5 − s`. A rare wrong guess can still
dominate the tail, particularly in correlated bursts. If the decision
input is truly unpredictable given the permitted prefix, the oracle's
half-wave is unattainable. No observed application trace establishes
this gap, the fraction of such requests, or its value after publication.

**Placement.** The [two-move oracle](discovery-protocol.md) optimizes
over `(resident, moves used)`. Before each request it minimizes
`old cost + move price if changed + 1 if slow` over permissible prior
states. Independent enumeration checked 289 schedules for each 12-access
case and all 5,461 traces of length 0–6 at both prices. Values below are
total extra work, **move price 1 / 4**. A is pinned, B initially resident.

| Shape | Stay | Last access | Two consecutive | Fixed with hindsight | Perfect dynamic | Available saving |
|---|---:|---:|---:|---:|---:|---:|
| Stable | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 | 0 / 0 |
| Phase change | 9 / 9 | 4 / 10 | 6 / 12 | 8 / 9 | 2 / 8 | **2 / 1** |
| Churn | 8 / 8 | 10 / 16 | 8 / 8 | 8 / 8 | 8 / 8 | 0 / 0 |
| Isolated bursts | 5 / 5 | 6 / 12 | 8 / 14 | 5 / 5 | 4 / 5 | 1 / 0 |

Only sustained phases survive both prices. At price four, one additional
slow access erases the entire margin. The fixed control uses the future,
not a deployable predictor. The gap is to the best listed control in
each cell, not a universal bound against every online rule. Try an
announced scan, workflow phase or simple change detector before training.
The toy traces do not warrant a model. New model families remain eligible
where **permitted, causal** features show a gap on separate organisations
after inference, drift, training and failed moves. No holdout was opened.

## Ranked opportunities

Ranks are decision priorities, not additive scores. Each control gets the
same safe actions. No design is ready for component tuning.

| Rank | Opportunity and impact | Feasibility and strongest control | Cheapest falsifier / disposition |
|---:|---|---|---|
| 1 | **Sparse irrevocability**: decouple G02/G03/G08 progress from idle and replaced owners without invalidating G04–G07 cuts. | High leverage, unresolved safety. Compare distributed B plus an active-set directory, not a naive global poll. | Enumerate the missing-owner histories below. **Pivot here.** |
| 2 | **Renewal by outstanding obligations**: place independent units by which old readers, branches, verifiers and consumers still need them (G01/G04/G08/G09). | Physical bandwidth must grow. Give fine-grained persistent trees and key/value separation the same pins and incremental movement. | Enumerate one fork, correction, erasure, lagging subscriber and media switch. Reject if preserving the oldest cut requires walking all descendants or merely recreates the control's reachability map. |
| 3 | **Checked dependency speculation**: pre-stage the next remote observation, not a commit decision (G02/G03). | At most one wave in the pointer example. No gain for known footprints. | Count genuinely unpredictable second reads versus safe deterministic prefetch. Block learning without a positive residual budget. |
| 4 | **Phase-conditioned placement** (G01/G09): predict sustained demand instead of reacting to each access. | Only one shape survived. Compete with explicit job plans, adaptive rules and fixed hindsight. | Require permitted phase signals, spare bandwidth and benefit at both migration prices; otherwise stop. |
| 5 | **Shared interval as a barrier remover** (G03/G05–G08). | The batched control matched it and often used less evidence. | **Equivalent** here. Keep the semantic checks; do not optimize this encoding. |

## One next question

Can an **unrelated** transaction enter an immutable global feed prefix
after a participant becomes unreachable, without a fleet-wide empty vote
or one central per-decision publication? Try two owners, one independent
witness and two ownership epochs. In one history the old owner failed
before deciding; in another it ACKed just before failing. Another client
starts after that possible ACK. If the reachable evidence is identical,
omitting the earlier decision is unsound and waiting is not progress.

Vary where a recoverable outcome and its order become discoverable:
per-decision replicated witness, compact closed batch, or participant
evidence plus expiring publication rights. Include the empty-predicate
cross-owner transaction, a lost ACK and retry, stale-owner return,
and a fork pinned before handoff. Refuse any shortened prefix, duplicate,
resurrection, false absence or real-time reversal. Count ordered durable
exchanges, contacts, bytes, wait on unrelated work and recovery touches.
If every safe alternative needs the same witness on the critical path,
retain batched publication and move to renewal. Do not weaken the feed,
the ACK or the local eight-decision recovery bound to manufacture a win.

[Publication 002](publication-002.md) subsequently found that moving the
decision to a participant preserved progress but did not eliminate the
witness. [Renewal 003](renewal-003.md) tested the second opportunity.
[Dependency 004](dependency-004.md) bounded the third against server
continuations, deterministic batching and a restricted information set.
See the [campaign](../campaign.md) for the current decision.

## Reproduce and retain the decisions

From the repository root with the project environment active, in Nushell:

```nu
let work = (^mktemp -d /tmp/opencode/qoredb-discovery.XXXXXX | str trim)
cargo test --locked --offline -p qoredb --test domain_history --test placement_oracle -- --nocapture --test-threads=1 o> ($work | path join run.log)
nu tools/discovery-evidence.nu ($work | path join run.log) ($work | path join checked)
cargo build --locked --offline -p qoredb-goals --bin qoredb-goals
let archive = ($work | path join designs)
for pair in [[decision rows]; [interval trace] [placement placement]] {
    target/debug/qoredb-goals record-design --archive $archive --plan docs/research/discovery-protocol.md --decision $"docs/research/discovery-001/($pair.decision).json" --evidence ($work | path join checked $"($pair.rows).ndjson")
}
target/debug/qoredb-goals designs --archive $archive --task qoredb.multi-pb
```

The extractor checks both frozen artifact identities and the comparison
arithmetic. Retain the input, log, code and raw evidence separately. The
[design notes](../goal-framework.md#architecture-decision-memory) contain
operator interpretations, not machine awards for a successful experiment.
