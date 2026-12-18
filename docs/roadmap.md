# QoreDB master roadmap

**Reviewed 2026-12-18 · through D053 · architecture discovery · not qualified**

Build the indefinite authoritative history of **one whole domain**. Retain at
least **2 decimal PB (2,000,000,000,000,000 bytes)** of representative logical
application payload and keep growing while all [nine goals](contract.md#nine-goals)
hold together. Count each retained version once, not replicas, indexes,
backups, repeated branch ancestry or unrelated organisations.

This is the plan across tracks. The [campaign](campaign.md) owns the current
experiment and stopping rule. The [contract](contract.md) and
[query semantics](query-semantics.md) define what must stay true. The
[architecture record](architecture.md) explains decisions; the
[verification record](verification.md) holds results, including failures.
If they disagree, check the evidence and correct this page, not the gate.

[Current decisions](#current-decisions) · [Phases A–G](#delivery-phases) ·
[Four tracks](#development-tracks) · [Goals and gaps](#goal-by-goal-evidence) ·
[Qualification](#qualification) · [Updating the plan](#keeping-the-roadmap-current)

## Current decisions

**D054 is a candidate, not an approved run.** First bound the space and
traffic required to find an arbitrary version in the scattered history.
In parallel, establish what could change the durable decision dependency.
Neither a better reader nor a faster write alone qualifies a design.

| Decision | Evidence we have | What would change the decision |
|---|---|---|
| Keep grouped ownership and exact exceptions | [D053](verification.md#cross-generation-directories--2026-12-18) checked 589,872 selections across eight generations. Sparse effective-time calls fell from 27,592 to 6,274. All scattered segments fell back. | Prove the winning slot or absence across volumes, including the partial last generation, without a supplied volume or unpriced index. |
| Reject the current scattered route cost | For effective-time reads at 2 PB with Guarded 3+2 coding, 128 assumed independent sites and 512 B service, the model requires **7.867 GB/s** for sparse and **8.651 GB/s** for scattered against **8 GB/s** usable. | Scattered key-table reads alone cost 768,825,307 B/s. Fit them **and** global routing within **118,130,617 B/s**, or change the other costs of the architecture. |
| Account for ownership over time | At 10 PB the sparse map estimate fell from 4.902 to **1.807 TB** against 2.048 TB. Only 420 B per volume remain for uncounted overhead. One isolated renewal costs 112,177,152 B in the model. | Include the outer directory, live resource overhead, restart, replacement and erasure. Verify that the larger unit does not merely postpone work. |
| Keep the single-step indexed log as write control | The [fastest local paired persistence step](verification.md#indexed-outcome-files--2026-12-17) was **646,641 ns**. The tighter [Guarded window](research/route-order.md#durable-ordering) allows **75,520 ns** for the complete path. | Measure a different irreversible dependency or independently protected device path with the real record, loss of a voter, majority application and recovery. |

These are **planning screens**, not owner-approved service levels. The
[workload model](research/frontier-plan.json) uses 100 MB/s of useful ingest,
200 MB/s of point answers, 64 MB/s of ranges, 100 scoped searches/s and 20%
reserve. Keep the [recovery and audit reservations](research/mount-order.md#price-a-complete-placement):
450 GB in 900 seconds, seven-day replacement and a 30-day audit. A 512 B
Linux transfer does not establish the price of a media read. No 4 KiB case
in D053 fit at 2 PB, and no case fit the measured decision clock.

### First decision for D054

1. **Reuse** [D053's sparse and scattered histories](research/directory-order.md)
   and independent answers. Compare with an ideal selector that knows the
   winning generation and pays nothing for misses. Even one 576 B route
   charge per hit then needs 8.126 GB/s. Across *all* routing the allowance
   is about **0.484 extra sectors per hit**.
2. **Model before building.** Compare an exact resident key/time directory
   that identifies the last eligible slot with bounded, paid fallback.
   Price the authenticated global prefix, updates, skew, holes, memory,
   reopening, repair and the worst fallback. Give the indexed log the same
   optimisations. Do not use the generator as an index. A prediction may
   narrow a search, but cannot certify the winner or absence.
3. **Admit only a distinguishing test.** If the bounds permit it, vary
   corrections, moves, ties, missing segments and failures across volume
   boundaries. Check every answer and refusal against independent replay.
   Reject false absence or stale authority. If even ideal routing cannot
   fit, change placement or competing work rather than tuning the lookup.

## Delivery phases

The phases describe dependencies, not a calendar. A and B can proceed
together. C can test a decisive hardware assumption early. E and F run
alongside development; integrated results require D. G requires independent
evidence and owner approval. The campaign's **compare → test → refine or
pivot → qualify** rule applies throughout.

| Phase | Status | Work and exit condition |
|---|---|---|
| **A. Historical reads and lifecycle** | Active | Resolve global point and range queries through growth, movement and renewal. Demonstrate exact results, bounded lookup, memory, verification and reclamation under skew, not just repeated keys. |
| **B. Durable ingestion** | Active blocker | Compare fused publication, protected persistence and alternative ordering or validation schedules. Meet the complete useful-byte and latency budgets under load, including dependent callers, failure and drain. |
| **C. Physical deployment** | Modelled only | Declare hardware, network, fencing and correlated failure domains. Measure media amplification, sustained capacity, power cuts, partitions, loss, restoration and cost while growing. Do not count colocated replicas as independent sites. |
| **D. Integrated database** | Local reference | Carry viable A–C designs into [one service](reference.md). Preserve transactions, branches, points, ranges, search and replay through online movement, schema/index changes, authorisation, erasure and restore. |
| **E. Autonomous administration** | Experimental | Compare automatic rules with safe learned actions under drift. Require useful execution, bounded debt, refusal and rollback, with all costs charged. Advice alone does not satisfy G09. |
| **F. Whole-system verification** | Local gates operating | Exercise D and E concurrently with real maintenance, skew, failure and upgrades. Reconcile history, useful work, tails, resource peaks and outstanding debt against a frozen plan and independent oracles. |
| **G. Representative qualification** | Not admitted | Meet the [qualification requirements](#qualification) for one continuing domain and deployment. A collection of successful component studies cannot substitute. |

## Development tracks

The tracks have separate controls and decisions. Review all four when
selecting work, even if only one needs a new experiment. These are the
first deliverables to evaluate, not jobs already running.

| Track | First deliverable | Decision it supports |
|---|---|---|
| [Database](#1-database) | DB1 routing bound and DB2 protected-write comparison | Which design could meet both budgets? |
| [Verification framework](#2-verification-framework) | VF1 independent boundary and mutation cases; VF2 restorable evidence inventory | Can a second reviewer reproduce a decision and detect a false pass? |
| [Research intelligence](#3-research-intelligence) | RI1 prior-art comparison and RI2 matched experiment-selection trial | Which assumption is worth testing, and does the method improve that choice? |
| [Autonomous optimisation](#4-autonomous-database-optimisation) | ML1 cost ceiling for a permitted physical action | Is there enough benefit to justify training instead of keeping the rule? |

### 1. Database

**Baseline:** the [ordinary store](../README.md), [integrated local
reference](reference.md) and [D053 experimental reader](research/directory-order.md).
Retain working implementations and compare at equal guarantees.

* **DB1 · Read path (A).** Resolve the D054 decision above. Record bytes
  per useful answer, total reads including misses, index size, update and
  restart cost, and the first passing and adjacent failing cases.
* **DB2 · Commit path (B–C).** Price actual later Guarded windows: 9,440
  useful B and 20,480 B per voter. A small final mark only counts after its
  referenced body is durable. Preserve durable majority acceptance followed
  by majority application, current-term barriers, exact retries and the
  [eight-position takeover bound](research/origin-015.md). Measure the
  whole path, not an isolated device completion.
* **DB3 · Integration (D–F).** Use the [goal matrix](#goal-by-goal-evidence)
  on one build and history. Record workload-specific failures rather than
  averaging them away. Reopen a rejected design only when an assumption changes.

### 2. Verification framework

**Baseline:** `crates/goals` has [independent study verifiers](goal-framework.md),
paired comparisons and a [local dashboard](goal-framework.md#persistent-local-dashboard-progress).
At D053 both 231-check store plans and both nine-pair concurrent gates passed;
2,508 tests passed in each of debug and release. These are regression
controls, not the 49 joint checks. The local dashboard has no G09 cost gate.

* **VF1 · Verify the verifier.** Start with D053's 480 prices, 26 rejected
  mutations and ten byte-identical historical replays. For each new rule,
  add an independent calculation or oracle, a valid boundary, a failing
  neighbour and an altered input that must fail for the intended reason.
  Track false accepts, false refusals, missing cases and replay differences.
  Reject a verifier change that accepts corrupt evidence or silently loses
  coverage. Version intentional changes rather than rescoring old evidence.
* **VF2 · Evidence and progress.** Index durable, private copies of plans,
  binaries, inputs, raw results, digests and decisions beyond temporary work
  directories. Test restoring the inventory and reproducing a receipt on a
  clean host. Extend reporting to show each goal's baseline, gap, evidence
  type, assumptions and next decision across tracks. Flag missing or stale
  evidence; never turn an unknown into a pass or an overall percentage.
* **VF3 · Workloads, faults and economics.** Add independently generated
  workload families, skew, correlated failures and organisation-specific
  isolation tests. Reconcile observed device, network, compute, energy,
  temporary space, maintenance and ML costs per independently accepted
  outcome. Check limits throughout a run, not only after queues drain.
  Expose the underlying counters for independent audit.

### 3. Research intelligence

**Baseline:** primary-source review, [architecture decision memory](goal-framework.md#architecture-decision-memory),
relevance-only retrieval and independently scored tasks. [R04](studies/retrieval-004.md#gate-verdict)
did not justify outcome-weighted retrieval. [R07](studies/operational-007.md)
and [R08](studies/coupled-008.md) stopped at calibration; their holdouts
are not training material.

* **RI1 · Generate alternatives.** Before admitting a challenger, identify
  the closest published approach and strongest control, the changed
  dependency, who pays instead, a distinguishing prediction and a stop
  rule. Record equivalent mechanisms, failed predictions and conditions
  for reopening them. Novelty is not evidence of improvement.
* **RI2 · Choose experiments.** Compare selection by expected decision
  value against current campaign review on matched fresh tasks. Score
  correct decisions, false approvals, repeated dead ends, operator minutes,
  retries and compute spent per resolved question. Keep the simpler method
  unless it improves decisions or reduces effort without sacrificing safety.
  Set the comparison and stopping rule before testing, as in the
  [operator workflow trial](campaign.md#measure-whether-the-workflow-helps).
* **RI3 · Evaluate methods and models.** Compare retrieval, reasoning,
  search or [new model families](research/model-architectures.md) at fixed
  budgets on fresh cases with executable consequences. Require independent
  labels, noise controls and cost per correct decision. Keep research
  archives separate from product qualification. No model sets its own
  verdict, and no result automatically schedules another experiment.

### 4. Autonomous database optimisation

**Baseline:** deterministic storage rules and the opt-in, offline-trained
[compression predictor](storage-policy.md). On synthetic calibration it saved
the same bytes in 68 rather than 105 attempts. On [D026's derived frames](research/domain-026.md#transfer-of-the-learned-policy)
it withheld 307 useful attempts and avoided no wasted ones. Keep the rule;
do not train on the failed comparison to manufacture a win.

* **ML1 · Find headroom.** Screen compression, clustering, indexing,
  placement, tiering, compaction and repair scheduling against automatic
  rules and [perfect information](domain-history.md#when-a-new-algorithm-or-model-earns-an-experiment).
  Derive the tolerable miss rate after inference, training, telemetry,
  migration and fallback. Do not train if even the upper bound cannot help.
* **ML2 · Test transfer.** Version the action, features, model and exposure
  history. Use permitted, disjoint training and fresh evaluation workloads;
  test drift, out-of-distribution inputs and correlated mistakes. Measure
  net cost, throughput, tails, backlog and missed useful actions per profile.
* **ML3 · Execute safely.** Compare actual actions to a rule with identical
  permissions. Exercise invalid artifacts, unsafe proposals, bad moves,
  rollback and recovery. Require deterministic checks and a working fallback.
  Keep the rule unless held-out workloads show a net advantage at equal
  guarantees, including drift detection and recovery costs.
  Models may initiate physical work, never decide truth, visibility,
  durability, authorisation, retention or deletion.

## Goal-by-goal evidence

These are the [integration obligations](research/architecture-frontier.md#conditions-for-calling-a-design-workable),
not nine independent graduation decisions. The [local joint exercise](research/domain-026.md#joint-gate-not-nine-separate-success-claims)
provides a baseline, not a distributed qualification.

| Goal | Existing starting point | Evidence still required |
|---|---|---|
| G01 · Administration | Automatic split, indexing, packing and relocation | Move a busy range and rebuild its index with old pins and stale owners; bound verification and retirement debt under growth. |
| G02 · Ingest | Durable publication and paired performance controls | Sustain useful durable bytes/s and tail latency under reads, search, backfill, audit and repair. Account for refused and unfinished work. |
| G03 · Transactions | Guarded interactive decisions and retry recovery | Verify strict serializability across owners, including read-only, absence, uniqueness, phantom races, real-time precedence and atomic recovery. |
| G04 · Branches | Writable forks and pinned snapshots | Exercise deep, divergent graphs through movement; preserve sibling isolation, private deletes and safe physical reclamation. |
| G05 · Points | Indexed versions and bounded cross-generation lookup | Resolve across volumes under loss and repair; distinguish absence, deletion, denial and missing coverage. |
| G06 · Ranges | Pinned temporal pages | Bound total work under skew and reconcile every page through splits, ties and late corrections. |
| G07 · Search | Ranked text, filters and visibility checks | Independently rerank the selected large corpus under changing statistics, policy and missing postings; meet freshness and cost bounds. |
| G08 · Streaming | Durable replay, live handoff and backpressure | Recover lagging independent consumers across replacements; preserve whole transactions, stable identities and positions. |
| G09 · Cost | Resource models, rule controls and experimental ML | Demonstrate safe autonomous advantage under real workloads, including failed changes, energy, transfer, renewal and model costs. |

## Qualification

**External inputs needed:** an authorised read-only representative source or
approved trace, independent inventory and mapping, intended hardware and
failure profile, capacity for backup and verified restore, and owner-approved
load, latency, recovery, resource and cost limits. Freeze the [deployment
choices](contract.md#parameters-p00-must-make-explicit), including API/schema,
transaction and branch scope, retry horizon, security and erasure semantics.
Declare each organisation's trust boundary. Do not share data, labels or
model state without permission. Qualify each deployment profile separately.

1. Start with a [bounded import rehearsal](import-rehearsal.md). Reconcile
   counts and retained payload at a declared cut, including authorised
   exceptions. Verify resume and restore before expanding to the full
   approved domain, even if it exceeds 2 PB.
2. Pin the plan, subject, audited runner, independent oracles, failure
   matrix, negative controls and limits before observing results. Keep an
   old reader and lagging subscriber through a fork, multi-unit transaction, correction,
   deletion, split, move, index replacement and format upgrade. Continue
   writing and checking; interrupt publication, retry a lost ACK, lose a
   unit, repair and restore. Reconcile old and current views through
   multiple lifecycle transitions.
3. Require nine complete reports and the [joint history exercise](baseline-multipb.md#scope-and-continuity)
   on the same subject. All **49 mandatory checks** of
   [`qoredb.multi-pb.v1`](goal-framework.md#5-the-joint-product-checklist)
   must be eligible. One hour is a checklist minimum, not proof of indefinite
   operation. Eligibility is for review only; acceptance still requires
   independent audit and owner review.
   Generated data, estimates and local passes cannot qualify.
4. Keep [product promotion](goal-framework.md#6-championchallenger-rounds)
   separate: compare a fresh incumbent and challenger on the same unused
   holdout, with matched guarantees, all safety checks, at least **0.01**
   absolute holdout score gain and **no increase** in cost per independently
   accepted outcome. A research win is not deployment permission.

## Keeping the roadmap current

The campaign operator reviews this page when a decision, admission, blocker,
baseline or gate changes. Update it with the campaign and supporting evidence
in the same change. Keep detailed measurements and past decisions in their
source records, not a second chronological log here.

| Track | When to refresh the baseline or reopen a decision |
|---|---|
| DB | A changed workload, placement, dependency or measurement alters feasibility. Link the new comparison and identify which constraint moved. |
| VF | A check, oracle, price or evidence format changes. Record version, coverage delta, historical replay and any verdict differences before switching baselines. |
| RI | A new primary result changes a control, or a matched trial ends. Record effort, errors and null results; change the default only on verified benefit. |
| ML | The action, features, workload or safety envelope changes. Record transfer and fallback results; require fresh evaluation before replacing a rule or model. |

* **Before work:** name the track/objective, affected goals, control,
  assumption, required gain, smallest discriminating test and stopping
  rule. Look up previous failures and state what changed.
* **After work:** link the plan and evidence; label observations, estimates
  and unknowns separately. Record `refine`, `pivot`, `equivalent` or
  `blocked`, the reason, and the next decision or input that would reopen it.
  Update the review date, affected phase and goal rows and each track's
  first deliverable. Preserve failures and old denominators.
* **Before handoff:** check links, reconcile figures with receipts and
  verify that no model, dashboard or new experiment has changed the product
  contract or silently relaxed a gate. Follow the [refine-or-pivot rule](goal-framework.md#experiment-admission-refine-or-pivot)
  whenever an absolute requirement still fails.
