# Goal-driven research and promotion framework

This document describes `crates/goals` (`qoredb-goals`): an independent
comparison engine for evidence-gated optimisation. The [crate manifest](../crates/goals/Cargo.toml)
lists its dependencies. It does not link the QoreDB engine or its learned
storage policy. The [local regression runner](#local-store-regression-check-store)
exercises the public operator commands as a separate process.

The comparison engine answers: **did a nominated change improve an
independently observed held-out outcome without a safety, integrity or cost
regression?** A model may nominate the change. It cannot declare the result.

The [active campaign](campaign.md) applies the framework to the next QoreDB
decision and defines how to measure whether the workflow saves operator work.
Start with the decision and a model at the intended scale. Use the smallest
check that could refute a consequential assumption, or a distinct holdout when
fitting a model. Don't optimize a convenient proxy while the architecture or
the acceptance condition is unresolved.

For the distinction between an adaptive research method and an engine policy,
see the [model architecture review](research/model-architectures.md). The
[audit comparator](audit-gate.md) is a separate local study gate; it never
counts a lower p99 as a win if it comes with less work or excessive audit debt.
The [typed reasoning trial](studies/reasoning-006.md) separates formatting from
semantic errors and compares extra passes under a verified generation cap.
When calibration is at ceiling, use cases with independently checkable
consequences, not more formatting checks. For operational incidents, score
the proposed action against the verified end state. Do not execute arbitrary
model-supplied commands or treat a refusal as a semantic mistake. Freeze the
holdout separately from the cases that supply failure guidance.
See [R07](studies/operational-007.md) for cursor and receipt incidents, and
[R08](studies/coupled-008.md) for scheduling with shared crew and constraints
across resources. Both runs stopped at calibration rather than invent
failure guidance.

This work does **not** qualify QoreDB. Its target is the [nine goals](contract.md)
**together**, including multiple PB of retained representative payload in
one domain's continuing history. Measurement, source permission, deployment
and owner acceptance are separate [qualification requirements](baseline-multipb.md).

The [framework roadmap](roadmap.md#2-verification-framework) tracks work
on the verifier itself. Adding an experiment does not change the
[joint product checklist](#5-the-joint-product-checklist) or rescore past
decisions. [Promotion](#6-championchallenger-rounds) requires an explicit
comparison on fresh cases; it neither deploys a model nor schedules a run.

## Stage and review a single-node release

Labs offers [committed source](source-registry.md) and verification tools.
The production project can use the [release workflow](production-releases.md) for bounded production
candidates, not `release-space` (a research bound) and not a custom
replacement for `qoredb.multi-pb.v1`. `release-plan` exposes the
`qoredb.single-node.v1` checklist, target and capacity worksheet.
The default 3 TB plan has **no approved operating limits**.

`stage-release` matches a registered source pin and revision, validates
the built-in v24 store inventory and replays
the nine-pair comparison from its **36 original benchmark reports**.
Paths to reports are generated from the pinned plan; embedded paths
are metadata, not commands or filenames to open. Recompute workload,
order, group sizes, metrics, medians, tolerances and verdicts. Compare
derived floating-point fields with absolute tolerance `1e-9` plus
relative `1e-12` for JSON round trips. Integer counters, hashes, verdicts
and preserved file bytes must match exactly. Staging does not repeat
the workload or independently attest the provenance of saved reports.

`verify-release` checks an externally pinned, closed packet. New packets
contain no executable: production supplies its own binary and the registry
for comparison, without executing it. Only the [field contract](releases/evidence.md)
can make the candidate eligible for owner review. It uses the same
`Evidence`, `GateSpec` and `evaluate` machinery as other goals, plus
release-specific bindings, complete main-history comparison, restored
inventory, case IDs and pre-frozen absolute limits. A fresh manifest,
new limits or changed installation invalidates earlier review evidence.
No research round, dashboard check or local timing result can publish
a release, and release verification is not multi-PB qualification.

## Run an architecture review

The [D062 walkthrough](research/convergence-062.md#reproduce) runs
all five research capabilities from the same inputs. `qoredb-goals`
keeps the following boundaries:

| Capability | Command | Independently inspectable result |
|---|---|---|
| [Primary-source intake](research/convergence-intake.md) | `research-intake` | Reviewed finding, locator, matched text, prior failures, transfer limits, falsifier and missing mechanisms. No network requests. |
| [Whole-system simulation](research/convergence-model.md) | `converge` | Occupation and debt across eight shared resources and four phases. Includes continued growth, the burst, helper degradation, replacement, audit and fallback work. |
| Constraint attribution | `explain-convergence` | One candidate's phase ledger and every ideal relief experiment. A hidden constraint may emerge only when another is removed. |
| Automated search | `converge`, `verify-convergence` | All candidates and failed cases, scenario and joint Pareto sets, one-axis distinctions and a budget-matched learning replay. Pinned report bytes must reproduce. |
| [Local experimental deployment](research/convergence-deployment.md) | `trial-convergence`, `verify-convergence-trial` | Measured Native, Renewable and Learned controls, differences and remaining gaps, verified from stored files and a fresh restore. |

The [library](../crates/goals/src/convergence.rs) returns an explicit
no-fit result rather than promoting the least-bad design. Report
`--out` writes exact compact bytes to a fresh file. Retain its
digest externally. An optional archive replaces the bundled public
decisions; preserve it unchanged and keep organisations separate.
Replaying an old study is not a new holdout. Treat missing physical
or commercial measurements as missing, never as zero cost.

The [finite-price replay](research/finite-replay.md) turns D062's ideal
resource changes into an integer search with failed neighbours. `price-inputs`
extracts a portable capture from retained physical evidence. `finite-prices`
checks the D062 control, reconstructs the history and compares serving
choices over a common allocation. `verify-prices` requires exact report
reproduction and can additionally recapture from the original files.
Separate ingress and coalesced reads are explicit sensitivities. The
[D063 decision](research/finite-063.md) reopens D062's failure family,
not its frozen score or the product checklist.

`upstream-study` and `verify-upstream` consume the exact D063 report.
The [D064 replay](research/upstream-replay.md) distinguishes moving
bytes from eliminating them, checks every endpoint and separates a
changed arrival contract from a faster implementation. The numerical
study does not run a deployment. The companion stripe and quorum tests
exercise the reconstruction and confirmation rules independently.

The [dispatch comparison](research/dispatch-replay.md) separates a
numerical prerequisite from execution. `dispatch-space` calculates
integer boundaries against the exact D063 and D064 receipts.
`verify-dispatch` checks the live quorum and the isolated replay,
including the original packet bytes, round order, individual and
pending caller contracts, applied history, reopened cuts and retries.
Replaying prepared responses can refute a cost assumption but cannot
verify a live vote.

The [owner comparison](research/owner-replay.md) adds endpoint progress
and outstanding work. `owner-space` reprices the cold controls with
tagged traffic and bounded descriptors. `verify-owner` first verifies
the original dispatch evidence, then checks four matched execution
paths and separate live histories. It charges registration, packet
creation, dispatch and CPU through idle time. Neither inline blocking
calls nor ready local replies count as independent voter execution.
Check `finite_step_screen` for the joint planning result; `verified`
only certifies the evidence checks.

The [delivery comparison](research/delivery-replay.md) varies missing
data separately from missing replies. `delivery-space` checks the
exact D066 receipt, recomputes the earlier space, and requires one
allocation for early and late loss. `verify-delivery` replays the
quorum histories and reconstructs the compact bytes independently
from the logical exchanges. It checks body lifetime, masks, ticket
order and timed work, not just the digest of the report. The planning
result, observed traffic and live clock are separate verdicts.

The [online comparison](research/online-replay.md) separates the
knowledge available at Offer, acceptance and application. `online-space`
adds construction, serving, local retry verification and memory to
direct push and checks one versus two forces. `verify-online` checks
the live physical and logical transcripts, record and page hashes,
per-voter timing, routed read counts, transcript byte charges, paired
answers and reopened cuts. It uses D067's pinned decision and recalculated
price space; it does not replay the prior experiment implicitly.

The [layout comparison](research/layout-replay.md) separates vote
payload lengths, serialized request charges and observed ledger and
projection growth. `layout-space` prices all four combinations of
shared input slices and joined current Views under both loss schedules.
`verify-layout` checks the actual wire form, fresh authorization scope,
applied outcomes and recovered vote readbacks. The new calls are
accepted only in the matching treatment, never by historical plans.

The [lifecycle comparison](research/lifecycle-replay.md) charges
installation, proof sealing, additional search, turnover and hot
replacement against the same clock and cold calendars. `lifecycle-space`
requires the frozen D069 receipt as well as the D066, D063 and D064
inputs. `verify-lifecycle` checks each window's observed growth, not
just an average. It reconciles both observers with the witness and
post-read audit, reconstructs tile and posting charges and independently
ranks the recovered history. The v2 checker rederives the seed seal
and measures the stored frames directly with read-only redb, without
linking the engine. Preserve the closed stores as well as the report
and trace files. A fitting price, a correct observation,
a measured deadline and representative qualification are distinct.

`native-space` adds [counterexample-guided search](research/native-071.md)
over release observations, crash cuts and proof schedules. Keep both
sides of each ambiguous observation and the first failing crash cut.
The [independent tests](../crates/goals/tests/native_checks/replay.rs)
use declarative position sets and explicit voter assignments.
`verify-native` uses the frozen v2 lifecycle receipt, raw control
and physical candidate files. Reconstruct every transition and
independently enumerate adaptive allocations, candidate groups,
score fractions, retries and prefixes. The same-cap clairvoyant
comparison bounds a policy, not the benefit of changing the cap.
See the [workflow](research/native-replay.md).

`causal-space` extends schedule search to a change in responding
pair, including a competing acceptance, both vote orders, interrupted
copy and loss of the common member. It prices the transfer on the
shared path. `verify-causal` checks each pinned history against the
physical v2 reader, regenerates the selected transitions from
independent inputs and compares the current rank exchanges with
the reopened answers. Never count an unavailable cut as a successful
handoff. See [D072 replay](research/causal-replay.md).

`address-space` prices local custody and full exchanges, not just
the returned text. [Independent substitution](../crates/goals/tests/address_prices.rs)
checks 20,736 local-service thresholds, including no-fit cases and
the spare-byte neighbours of survivors. `verify-address/v3`
reconstructs selected edit extents from scalar history, compares
read bytes across arms and reconciles request, execution, encoding,
consumption and trace clocks. It checks the externally pinned
**whole-file** history inventory as well as parsed frames and the
seed seal. Earlier receipts that only reported that digest could
not reject changed unused bytes. Keep both pins separately from
the evidence. [D073 replay](research/address-replay.md).

## Architecture before refinement

Begin a new problem with a decision about the **whole system**, not a
list of components to optimise. Apply this rule even when the last local
benchmark passed. Use the [current design comparison](domain-history.md)
as an example, not a required architecture.

1. **Fix the invariants, vary the architecture.** Map every goal to a
   guarantee, work that grows, and a way it could fail. Compare different
   placements of authority, ordering, computation and recovery. Include
   the strongest familiar design, not just the current prototype. A shared
   timeline does not dictate a single machine or physical serial execution.
2. **State the difference from prior art.** Identify the closest published
   mechanism and give the control the same compatible optimisations. Write
   down what cannot be avoided, which dependency the candidate changes,
   what will be observed differently and who pays instead. If the designs
   are equivalent, keep the simpler control; do not rename it a discovery.
3. **Keep invention open but targeted.** A new algorithm, learned index,
   optimiser or entirely new model family is eligible. First derive the
   improvement required from the joint budget. Compare against a simple
   rule, a strong existing method and an optimistic oracle ceiling. If
   even the oracle cannot change the decision, do not train. Otherwise
   test the missing assumption with the cheapest discriminating evidence.
   Include training, inference, drift, fallback, operator and failure costs.
4. **Try to break the design across workloads.** Vary contention, skew,
   history depth, branches, freshness, failure and concurrent maintenance.
   For multi-organisation claims, separate domains, permissions, costs,
   exposure and holdouts. Report each required profile; a weighted mean
   cannot buy a failed guarantee. Do not assume permission to pool traces,
   labels or model state.
5. **Admit refinement only after separation.** Record `pivot`,
   `equivalent`, `blocked` or `refine` with the distinguishing evidence.
   A viable mechanism must retain a route to every goal with headroom.
   Until then, a small counterexample is worth more than a faster local
   implementation. Preserve failed designs and the condition that would
   reopen them. Do not launch an experiment merely to fill the matrix.

The operator owns this decision before a run. Novelty, architectural
admission, comparison eligibility, policy promotion and product qualification
are different claims. A model cannot assign itself any of them.

### Generate alternatives before choosing a challenger

Refresh primary work when choosing an architecture and record **which
control or assumption changed**. Include designs that move the cost
to another subsystem or time, not just different configurations of
one implementation. See the [current comparison and research cut](research/architecture-frontier.md).

For a question about which facts a decision needs, use
[`qoredb-goals synthesize`](research/distinctions.md) with a separately
frozen target and a candidate inventory. It enumerates minimal
combinations that distinguish all required answers after specified
losses, and gives counterexamples for failing controls. Test a proposed
decoder without access to other facts. [Architecture 006](research/basis-006.md)
found two combinations outside the nominated controls, then found no
reason to prefer them on cost. Neither a surviving combination nor a
count of studies is product progress by itself.

The [exchange compiler](../crates/goals/src/synthesis/exchange.rs)
adds a different operation. Given a complete finite transition
relation, `synthesis::exchange::machine` generates two local encoders
and a receiver program. The senders cannot see each other's state
or the late choice of action. It refines state classes until both
answers and successors agree. `compile` instead bounds the messages
needed for a single result with a late public input. Both require
the complete product; omitted cases are not negative observations.

The [first application](research/preorder.md) compiled validation
rules without giving the senders the final transaction order. Existing
`synthesize` found short equivalent predicates and counterexamples
when evidence disappears. The real engine served as a separate
oracle. This is bounded program generation, not consensus, a neural
optimizer or a means of promoting a candidate into production.

Use [`tournament`](research/tournament-replay.md) to generate
programs over two validation producers, fallbacks, scheduling and
three protected objects. The frozen campaign uses a common event
interpreter and reprices each cost vector across both callers,
losses and seven calendars. `verify-tournament` requires the
external digest and repeats proposal generation, learning, freeze,
challenge and pricing. This is reproducibility, not an independent
proof of every rule. Separate arithmetic, counterexamples and
real-engine differential tests are [recorded here](verification.md#protocol-discovery-tournament--2026-12-20).

For exploratory graphs, [`tournament::compare`](../crates/goals/src/tournament.rs)
accepts a price book and two sets of one to eight bounded tasks.
It rejects duplicates even after renaming keys or permuting the
requests. `Protocol::compile` and `decide` execute one proposal;
`intervene` independently removes the primary and then backup state
sources. These library results cannot replace a frozen receipt.
Do not let the scoring function predetermine a winner: first check
whether its operators allow the incumbent's work to be displaced.

The same commands accept the exact [D075 plan](research/obligations-plan.json).
This version derives operations from demands, verifies required
dependencies, and checks a resource intervention **before** enumeration.
Different caller and loss cases cannot choose different price tuples.
Use [`obligations::admission` and `explain`](research/obligations-replay.md)
for the separating controls and a per-node trace. A positive margin
does not imply deployment: calibrated service, independent backup
coverage and shared loss are separate questions. The
[results](research/obligations-075.md) include the maximum protected
service time and its adjacent failing price.

The [D076 plan](research/choice-plan.json) uses the same commands to
generate **minimum recovery evidence**. `choice::distinguish` takes
alternative observation rows, not observations a reader gets to pool.
`synthesize` conditions on confirmed placement and must work for every
allowed subsequent loss. Use `project` and `restore` to check the actual
byte lengths. These functions do not authenticate a caller or a fragment.
[Replay](research/choice-replay.md) checks the generated frontier,
interrupted recovery, exact retries and separate device and space
requirements. Compare [what changed](research/choice-076.md) against
the strongest staged log, not just the last message size.

The [D077 plan](research/protection-plan.json) inverts the same paths
to find the maximum common protected-service startup, the minimum
capacity to recover from a drain outage and the additional service
needed at a single cold placement. `protection::minimal_covers`
checks alternative survivor views; `pressure` includes the arrivals
before each drain. `screen_panel` checks matched duty sizes and
setup identifiers, **not** authenticity, power safety or qualification.
The [replay instructions](research/protection-replay.md) distinguish
the corrected per-operation clock from the pooled rounding pilot.

For the indexed outcome control, [D078](research/intervals-078.md)
replays the **joint trace**, not five isolated timing summaries.
`verify-intervals` checks an independently pinned schedule and capture,
keeps refusals and unfinished work in the denominator and reconstructs
per-device busy time. A timing fit is not a witnessed hardware result.

For a question about **how far a history can advance** under partial
evidence, [`qoredb-goals release-space`](research/release-space.md)
constructs a pointwise upper bound and a deletion witness. Declare
correlated losses explicitly. Use the two-zone causal calculation for
pipelines instead of treating in-flight waits as exclusive work.
[Origin 015](research/origin-015.md) shows both a separation from
scalar voting and an equivalence to general quorum predicates.
The bound assumes directly usable cuts; also check the work of
installing, recovering and retaining them.

Use [`qoredb-goals envelope`](research/envelope.md) to invert a
fixed two-stream workload. It checks the largest serialized delay
and smallest pending buffer that can meet every deadline under the
declared readiness and ordering constraints. Compare that ceiling to
a causal rule and charge the background obligations separately.
[Mix 017](research/mix-017.md) shows how identical average useful
bytes can hide a missed hot transaction or a blocked prerequisite.

For a question about **which storage reads can restore an exact
placement**, use [`qoredb-goals repair-space`](research/repair-space.md).
It enumerates per-zone packet costs for small linear layouts and
separately checks data availability after correlated loss. Compare
those costs with a bound that gives a hypothetical designer more
freedom. A tight aggregate bound does not guarantee that the required
traffic can fit on the surviving links.

When enumerating all packet subsets becomes prohibitive, try
[`qoredb-goals read-space`](research/read-space.md) on a systematic
linear code. It checks that every required set of nodes is a basis,
then bounds the cost of reading **one** missing data packet. It
returns concrete read equations or a word indistinguishable from
zero on the survivors. A gap between the upper and lower bounds
is not a demonstrated minimum.

Use [`qoredb-goals prefix-space`](research/prefix-space.md) when
the input to a job may depend on a prior **external** result. It
preserves multiple clocks for the same already-closed positions.
[Prefix 020](research/prefix-020.md) separates a known private
update from an interactive turn and shows how a later burst can
invalidate a seemingly affordable dependency.

Use [`qoredb-goals gate-space`](research/gate-space.md) to test
every release route, not just the fastest. Remove a required fact
and look for an unsafe fallback. Then price the surviving dependencies
and find the largest affordable propagation delay. [Ingress 021](research/ingress-021.md)
distinguishes a known identity, available bytes, a protected index and
present authority to activate it. Price earlier work and retained
copies before giving any design the benefit of earlier knowledge.

Use [`splice-space` and `field-space`](research/splice-space.md) to
separate the cost of **one known edit** from the space of edits
serviceable by **one prior layout**. Keep the inaccessible remainder
in the layout. Do not let an oracle construct a new tree after seeing
the edit without charging for it. [Splice 022](research/splice-022.md)
also checks the transferred cost of a shifted historical page and of
retiring a shared parent while children remain live.

Use [`qoredb-goals edge-space`](research/edge-space.md) to test
whether one fixed placement can cover every historical window.
Separate bytes that must be present from per-view recipes and
proofs. Require a witness for the **same** partition across pages.
[Edge 023](research/edge-023.md) then charges the locator, miss
rate, allocation unit, unfilled stripes, reconstruction and the
trusted input that selects the cut. A single record is not a
single device operation or a complete temporal lookup.

Use [`qoredb-goals select-space`](research/select-space.md) to ask
whether a **band** rather than an exact version can be identified
before a state-at read. Keep both event and recorded order. Minimize
the switching segments, then try to disprove the advantage by giving
the control the same time deltas and physical slots. [Select 024](research/select-024.md)
prices the bytes actually stored, the bytes examined and the dependent
fetches separately. For adaptive choices compare on the same calendar
IDs, not only on counts or an average hit rate.

Use [`qoredb-goals weave-space`](research/weave-space.md) when
several immutable runs can answer for one key. Test every recorded
prefix, including superseded ties. A newly necessary routing entry
can describe an **old** event. Check that a proposed summary can
maintain itself, or account for a complete update source separately.
[Weave 025](research/weave-025.md) distinguishes minimum retained
coordinates from bounded probe work and physical maintenance. A
small logical change need not mean a small durable update.
For a fixed single-copy layout test [pairs of visit sets](research/weave-lines.md):
their union must fit the lines used by either query, while their
intersection must fit lines used by both. Checking each query's
byte count in isolation can miss an impossible common placement.

For a whole-service comparison use [the local reference](reference.md)
and [Domain 026](research/domain-026.md) as a control. Keep one
history per arm, bind compared arms to the same genesis within each
trial and replay their independent backups. Check offered-to-ACK
latency as well as service time: work after one reply can delay the
next request. Report each goal's observed behavior and gaps on the
same subject. The synthetic screen is never a substitute for the
full evidence protocol.

For the next architecture decision use
[`qoredb-goals frontier-space`](research/frontier-space.md).
It inverts search demand and the common capacity multiplier for
each complete resource vector, including helper throttling. Join
the resulting masks to **the same calendar IDs** and input clocks;
the largest individual passing counts need not intersect. Compare
the best fixed design, a free per-case choice, and a switch that
actually builds and retains its replacement. [Frontier 029](research/frontier-029.md)
also separates a publication price that would suffice from an
observed power-fail-safe mechanism.

When the key unknown is shared by the alternatives, stop comparing
variants on paper. Build the smallest implementation that can falsify
that shared assumption. Promote no local gain until the complete
design has a credible route through the joint gate.

## Experiment admission: refine or pivot

This is a planning gate, before running a challenger. The engine's evidence
and promotion gates still decide what a completed run can claim.

For new performance evidence, include the [shared-host comparison](shared-host.md)
in the frozen plan. Apply every absolute bound and correctness check
separately with low contention and with concurrent work. A pooled
result, an unmeasured host or an idle-only run cannot pass this review.

1. **Name the absolute gate and the gap.** Pin the target, offered workload,
   denominator and guarantees. A relative gain while the absolute gate still
   fails is useful evidence, not a reason to schedule another similar trial.
2. **Bound the proposed gain before running it.** Reuse checked traces to
   calculate how much work or waiting the proposal can remove or overlap and
   what stays on the critical path. For sustained work, check both capacity
   with explicit headroom and the end-to-end budget. Separate an assumed
   zero-cost ceiling from a credible best case.
3. **Refine only on a credible route to the gate.** If a local change can't
   plausibly close the gap, stop that line. Compare architectures that change
   the dominant cost, scheduling or coordination. If the verdict depends on
   a missing input, name the assumption and test it once. Reopen a stopped
   line only when new evidence changes its feasibility.
4. **Test the hard assumption, not the biggest fixture.** Choose the smallest
   proof that could rule out the new architecture. A component experiment is
   warranted when its result could change that decision, not merely improve
   its own metric. Record the stop condition before the run. A feasible
   model still cannot pass a measured gate or override safety.

Record `refine`, `pivot`, `equivalent` or the named blocker in the campaign. The
[QoreDB write-path pivot](write-path-pivot.md) shows the rule applied to
an improvement that left latency an order of magnitude over budget.

## 1. Roles are separated

| Role | Writes | Cannot write |
| --- | --- | --- |
| Campaign operator | the absolute goal, plan admission, next design decision and stop rule | a passing result from a model or a relative gain alone |
| Model | a structural contrast **or** a method change (prompt, skills, retrieval, ranking, weights), hypothesis, intended training/holdout split | observations, labels, metrics, costs, gate outcome, promotion decision |
| Audited runner | one evidence record per run, including labels and cost accounting | the gate checklist or the promotion decision |
| Verifier | per-check `Missing` / `Refuted` / `Eligible`, a comparison report and a decision | model changes or domain facts |

The nomination schema uses `deny_unknown_fields`, so an outcome-shaped field
such as `"accepted_outcomes"` or `"holdout_score"` is a parse error rather than a
silently ignored claim. This is a schema boundary, not a security boundary: see
the honest limits in section 9.

The portable core is deliberately separate from the QoreDB checklist. A new
domain supplies:

- a `GateSpec` of declarative checks (see `src/qoredb.rs` for the shipped one);
- a `PromotionPolicy` naming the held-out metric and direction, minimum improvement,
  cost tolerance, required safety checks and evidence floor.

No engine, storage or ML type appears in the portable comparison path.

## 2. Portable core and domain gate

| Module | Responsibility |
| --- | --- |
| `canonical` | deterministic JSON bytes and SHA-256 digests; no authenticity claim |
| `model` | `TaskKey`, `ModelIdentity`, `PolicyChange`, `Nomination` |
| `evidence` | observation, dataset, metrics, bounds, outcomes, holdout labels, safety, integrity, boundary |
| `gate` | declarative `GateSpec`, `CheckRule`, `Assessment` |
| `qoredb` | the joint product checklist as data, including multi-PB floor and required suites |
| `archive` | persisted seeds, rounds and non-promotion observations; champion selection and memory/exposure context |
| `compare` | portable champion/challenger checks and promotion policy |
| `round` | one seed or round, archive append, champion update |
| `memory` | outcome-valued advisory retrieval with inspectable source rounds |

`GateSpec` checks are data, so the checklist can be printed, reviewed and pinned
without reading Rust. `src/main.rs` provides the operator CLI.

`record-rehearsal` connects the import runbook to the same append-only history
using a digest-bound observation. It does not invent a full `Evidence` record
for a pilot. Observations appear in `history` but cannot seed a champion, count
as a promotion round, or enter the holdout or retrieval accounting.

### Architecture decision memory

Start with the [shared public findings](research-memory.md) across
all seven tracks, including non-archive studies and active plans.
This supplements, not replaces, the scoped archive and evidence
checks below. A public search must never import a private archive.

**Before scheduling a structural contrast**, look up `designs` for its
stable task and failure family. Review adjacent families as well: spelling
a mechanism differently does not change the underlying constraint.
Use the latest decision and read the earlier failures before admitting
another test. [Discovery 001](research/architecture-discovery-001.md#reproduce-and-retain-the-decisions)
includes the first two replayable examples. The [missing-owner decision](research/publication-002.md#reproduce)
records a pivot supported by incompatible outcomes under the same
surviving evidence. The [renewal decision](research/renewal-003.md#reproduce)
records a case where lower mutation counts hid a growing cleanup obligation.
The [dependent-read decision](research/dependency-004.md#reproduce)
separates perfect information from the best policy using permitted
observations. For prediction proposals, compare both ceilings, give
deterministic rules the same inputs, and replay errors in order. Even
identical hit rates and total work can produce opposite queue verdicts.
The [locality decision](research/locality-005.md#reproduce) illustrates
another guard: include the proposed representation in the strongest
control's layout space when it can express it. Compare update, private
copy and repair costs before crediting a saved read.

The [closure comparison](research/closure-014.md#what-the-missing-wait-cost)
separates a shorter reply path from a reduction in exclusive service.
For each matched workload, compare against the faster control for
latency and the less occupied control for capacity. Reconcile work
moved to later votes, drain and takeover. For a pipeline, bound both
occupation and outstanding undecided work: overlapping a wait need
not reduce the evidence a successor has to recover.

[Capacity 027](research/capacity-027.md) adds a second guard: measure
the difference between demand, durable ACKs, checked answers and
fully drained work at a common horizon. Keep isolated successes
separate from a continuous operating range. Removing queue delay is
not removing service time; moving a sync beyond the reply is not
removing it from capacity. A free choice across recorded runs also
selects favorable noise. Compare it with one fixed arm and a rule
using only permitted inputs on a separate repeat.

[Ready cuts](research/roots-016.md#the-smallest-useful-counterexample)
add a negative control for derived state. Alter the projection **before**
the writer computes its digest. A hash of an incomplete index can be
perfectly valid. Verify against the ordered inputs before granting it
authority, then check the chosen bytes and independently reconstruct
the actual answers. Price a zero-replay open separately from a
zero-read open.

`record-design` takes an operator decision (`qoredb-goals/design/v1`),
the exact frozen plan and the observed evidence file. The decision names
the hypothesis, prior art, `ArchitectureChange`, `finding`, `disposition`
(`equivalent`, `pivot`, `blocked`, `refine`) and `reopen_if`. It checks
the supplied bytes against `change.plan_sha256` and `evidence_sha256`;
the files must be distinct, nonblank and at most 4 MiB each. Store raw
material separately. Keep private data out of the note.

The first decision has no `revisit`. To revise it, supply
`"revisit": {"previous_run": "<latest observation ID>", "changed_assumption": "..."}`.
The archive checks the chain within the exact task/family and rejects
reused evidence hashes, stale predecessors or an empty rationale.
Resubmitting an identical note and inputs returns its original entry
without making it current again. `designs --json` returns the chain in
archive order. Exit 0 means recorded or listed, **not** validated science
or permission to refine. Invalid records exit 1.

These are non-promoting observations. Neither a note nor a model can set
the verifier verdict, authorize a deployment or supply training labels.
The CLI checks identity and linkage, not the correctness of an experiment,
the novelty of prose, or whether newly encoded bytes represent new facts.
The operator is responsible for those checks, including across archives.

## 3. Evidence contract

One evidence record is a campaign summary, not a suggestion. Its important
fields:

- `task`: `task` plus `failure_family`, the fixed unit of optimisation.
- `runner`: name, version and `audited` declaration.
- `environment`: profile, host, `cold_state` (`cold_open`, `mixed`, `warm`) and
  `fs_sync`.
- `dataset`: source kind (`approved_trace`, `representative_copy`,
  `synthetic_screen`), **logical retained payload bytes**, read-only flag,
  representativeness review, dataset digest, and declared semantics (source
  format, event sizes, transaction shape, key skew, history depth, late events,
  deletions, retention, retry IDs).
- `modes`: cold open, mixed sustained, background, recovery, lost-ACK retry,
  corrupt input, backup/restore.
- `metrics` and `bounds`: measured values with units, plus bounds declared for
  the comparison. The framework does not invent owner latency or recovery
  limits; it requires each claimed SLO and resource bound to be explicit and
  measured against.
- `outcomes`: attempted, accepted, refused, repeated, unacknowledged,
  independently accepted, and cost in micro-USD.
- `holdout`: snapshot digest, case digests, and runner labels that bind
  `(run_id, case_digest, label)` to a recomputable digest.
- `safety`: named checks and pass/fail.
- `accounting`: charged storage, movement, computation and operation categories.
- `integrity`: durability profile, read verification, backup/restore verified
  flags, artifact digests.
- `boundary`: deployment and failure profile, with separate failure classes.
- `coverage`: freshness and coverage declarations.
- `verification`: a common plan, one observed subject and verifier reports.
  Required by the product gate, absent from ordinary research replay.

The QoreDB gate requires all modes, all declared semantics, all resource/SLO
bounds, all accounting categories and all safety checks. A missing metric is
`Missing`; a present value that violates its declared bound is `Refuted`.

## 4. Assessment vocabulary

Each mandatory check returns exactly one status:

| Status | Meaning |
| --- | --- |
| `Missing` | the record does not contain the required declaration or measurement |
| `Refuted` | the record contains evidence that contradicts the requirement |
| `Eligible` | the requirement is met on this record |

The whole assessment is:

| Outcome | Condition |
| --- | --- |
| `EligibleForReview` | every mandatory check is `Eligible`, with no structural contradiction |
| `Incomplete` | no mandatory check is `Refuted`, but at least one is `Missing` |
| `Refuted` | at least one mandatory check is `Refuted` |

`Eligible` is never the same as goal accepted. A complete record passes the
checklist; it still does not prove the owner's data, hardware or operating
limits. It only means the framework found no missing or contradictory evidence
in the declarations it was given.

## 5. The joint product checklist

The default gate is `qoredb.multi-pb.v1`, with **49 mandatory checks**.
Its exact lower bound is `2_000_000_000_000_000` logical retained bytes.
Both the gate and the promotion policy use that floor. A larger approved
domain needs its full inventory checked. `source_not_synthetic_screen`
refutes the synthetic path regardless of size. The one-hour duration is
a checklist minimum, not an owner-approved SLO or evidence of indefinite life.

Check groups:

| Checks | Requirement |
| --- | --- |
| `evidence_structure` | schema, identifiers, arithmetic and record shape are valid |
| `logical_floor_multi_pb` | at least 2 decimal PB of retained logical payload in one domain |
| `whole_domain_history` | reconciliation across growth, old cuts, live traffic, migration, failure and restore on one subject |
| `G01`–`G09` | one complete verifier suite per [goal](contract.md#nine-goals); no trade of one goal for another |
| `source_read_only`, `source_not_synthetic_screen`, `representativeness_reviewed` | real read-only source or approved trace, not a small synthetic screen, with a review note |
| `dataset_semantics` | all nine data-shape declarations present |
| `audited_runner`, `label_provenance` | declared audited runner; labels produced by it, bound and complete for the holdout |
| `run_modes`, `cold_or_mixed_state`, `filesystem_sync` | cold open, mixed sustained, background, recovery, lost-ACK retry, corrupt input, backup/restore; not warm-only; sync honored |
| `run_duration` | at least 3600 seconds |
| `metric_unit_*` | latency in ms; recovery/restore/readiness/audit/backlog/oldest unverified age/duration in s; useful and accepted rates in ops/s, accepted payload in bytes/s; memory/temp/I/O in bytes |
| `io_metrics` | read and write I/O observed |
| `slo_bounds_upper`, `slo_bounds_lower` | every required metric has a declared bound and satisfies it, including I/O caps |
| `charged_costs` | data, indexes, retries, copies, branches, compaction, rebuilds, temporary space, maintenance, requests, transfer, migration, compute/energy and model/telemetry |
| `integrity_profile`, `backup_restore_verified` | durability and read verification declared; backup **and** restore verified |
| `qualification_boundary` | deployment profile and separate failure classes declared |
| `coverage_declared` | freshness and coverage declared |
| `outcome_accounting` | attempted / accepted / refused / repeated / unacknowledged / independently accepted are consistent, with a positive independent denominator |
| `safety_checks` | durability, integrity, read-only source, unclean recovery, lost-ACK retry, corrupt input, restore, maintenance, continuity, atomic visibility, no false absence and retention fences |

### Binding the reports

The runner sets `verification.plan_sha256` to the digest of the frozen
comparison plan and `verification.subject_sha256` to the digest of the
observed build, topology, domain and history manifest. Follow the
[joint exercise](baseline-multipb.md#scope-and-continuity). Each entry in
`verification.reports` has `name`, `planned`, `checked`, `failed` and
`results_sha256` (the raw verifier output). Count timeouts or unknowns
as unchecked, never as passes. Keep the manifests and results for audit.

List both manifest hashes, each results hash and each scoped receipt hash
in `integrity.artifact_digests` as lowercase SHA-256 hex. Compute the last
with `Verification::receipt_sha256(&evidence, report)`. It binds the run,
nomination, task, runner, environment, dataset, boundary, coverage, plan,
subject and report. It is not a signature. Missing suites and partially
checked plans are incomplete; duplicates, invalid or zero planned counts,
failed cases and unbound reports refute the required suite. An arm can't
change the plan or planned denominators to win a comparison.

The optional wire field is omitted when absent, preserving old evidence
digests. `history` labels seeds and rounds with their recorded gate.
`qoredb.10tb.v1` is historical only: archived decisions are not migrated,
rescored or reclassified. Use a fresh task and a new eligible seed for
the new gate; holdout exposure does not reset.

### What the gate does not claim

- It cannot measure multiple PB. It checks the declared logical byte count and the
  data-shape declarations. The real byte count, permission and semantics are an
  external audit.
- It cannot prove that the runner channel is genuinely audited. `audited` is a
  declaration.
- It cannot prove that declared SLO limits are the owner's limits. The owner
  must supply acceptable limits; this framework only prevents silent or
  post-hoc success claims.
- `synthetic_screen` can be assessed as refuted, but cannot be promoted.
- It checks **declared reports** for all nine goals. It does not execute
  the domain oracles, prove coverage of every case, inspect the raw files
  or show that a claimed topology ran. Independent verification and
  owner review are still required.

## 6. Champion/challenger rounds

A round needs a seeded champion and two **fresh** observations on the same
holdout: an incumbent re-run and a challenger run. The incumbent observation
must carry the champion's `nomination_id`, so an arbitrary baseline cannot be
substituted.

Promotion requires all of the following:

1. The nomination is valid and bound to the challenger observation.
2. Both observations belong to the pinned task/failure family.
3. Both are eligible for review under the same gate and pinned promotion policy.
4. Under the default product profile, runner channels must declare audit status,
   neither source can be a synthetic screen, and both must meet the multi-PB floor.
5. Runner identity, host, environment, cold state, dataset identity and logical
   byte count, declared bounds, coverage, durability, plan and suite sizes match.
6. Holdout snapshot and holdout case set match.
7. Every holdout case has exactly one runner-produced label with a matching
   digest; labels outside the holdout are rejected.
8. The holdout snapshot and every holdout case are fresh: they were not used by
   any archived seed or round.
9. No current holdout case appears in the nomination's training plan or in any
   archived training exposure.
10. Every nominated `memory_run_id` exists in the archive and belongs to the
    same task/failure family.
11. The held-out metric improves by at least `min_holdout_gain` and is strictly
    positive.
12. Cost per independently accepted outcome does not worsen beyond
    `max_cost_increase_permille` (QoreDB policy: zero tolerance).
13. Every required safety check passes for the challenger; an incumbent pass
    followed by a challenger failure is a regression.
14. No comparison, overlap, label or accounting violation exists.

The default QoreDB policy uses `holdout_score` with direction `up` and a
minimum absolute improvement of `0.01`. A lower cost alone never promotes:
held-out improvement is mandatory. A domain with a lower-is-better metric sets
`holdout_direction` to `down`; the required improvement stays a positive value.

Rejected rounds are archived too. That is what makes later rounds auditable and
prevents a rejected challenger from silently becoming the baseline.

### Why a fresh holdout each round

The archive records every holdout snapshot and case used. Reusing a snapshot or
case in a later challenger is rejected as `holdout_not_fresh` /
`holdout_cases_not_fresh`. This is stronger than merely splitting training from
holdout once: repeated adaptive use of the same cases can leak information.
A new round needs new cases.

### Cost per independently accepted outcome

`cost_micro_usd / independently_accepted` is compared with integer
cross-multiplication, not a rounded float. The promotion policy allows a
declared tolerance; QoreDB currently allows none. The cost must be charged
across data, indexes, retry state, copies, compaction, rebuild, temporary space
and maintenance by the gate, so a cheap migration cannot hide a rebuild.

## 7. Recursive improvement and memory

Rounds are recursive because each one reads the archive:

- `memory_run_ids` must point at real archived runs of the same task/failure
  family. The model can use audited previous runs as retrieval or test-time
  memory.
- Training exposure accumulates across all archived nominations. A case used in
  any earlier training plan cannot appear in a later holdout.
- Holdout exposure accumulates across all archived evidence. A case or snapshot
  used earlier cannot be presented as fresh.
- A promoted challenger becomes the champion. If the campaign admits another
  round, it re-runs that champion policy on a new holdout.
- A rejected challenger leaves the incumbent in place, but its evidence remains
  in the archive for audit and as negative memory.

The `memory` command is a small **MemRL-inspired** experiment: count promoted
and retained-incumbent outcomes for each named retrieval strategy, scoped to a
task and failure family. Only matched, checklist-eligible retrieval-only rounds
are scored. Failed provenance, safety, comparison and mixed-policy rounds cannot
produce a strategy value. Utility is `(promoted + 1) / (compared + 2)`; a result
points back to its source rounds. It is advice, not a learned LLM, an estimate
of causal effect or a promotion verdict. Before adopting it, compare against
recency and relevance-only retrieval on fresh cases with the same budget. The
[research note](research/self-improvement.md) distinguishes this staged path
from changing skills, memory architecture, model weights or test-time state.

### Run a bounded research pilot without a product installation

Use `profile --profile research` to export the built-in research gate and
policy. Use `--profile research` on `assess`, `seed` and `round` with a **distinct
archive**. This allows a disposable fixture or a non-database task. A dated
`oracle_integrity` declaration, an audited runner, fresh per-case labels,
`controlled_replay` and declared costs are still needed. The built-in pilot derives its
`verified_case_fraction` directly from runner labels (`accepted` or `rejected`);
it does not use a supplied scalar of the same name. Use the [exact replay
verifier](replay-verifier.md) to compute labels from candidate answers and an
operator-held reference. Case identity is based on the input, not the expected
answer; keep the reference and its digest in operator artifacts.

For another domain, use `--profile FILE` with a reviewed `Profile` (gate and
policy), `research.*` domain, and the mandatory structural, oracle and
accounting guards. Product domains including `qoredb.multi-pb` are reserved; the default
qualification gate cannot be replaced via custom configuration. Use identical
profile bytes for a run's comparisons and never use a research archive to claim
product qualification.

There is no scheduler, daemon or speculative queue. The operator or parent
pipeline admits the experiment before collecting a new audited run and invokes
`round` to evaluate it. A recorded gain never queues the next experiment.

## 8. CLI

```
qoredb-goals assess  --evidence FILE [--profile research|FILE] [--json]
qoredb-goals assess  --screen SCREEN_REPORT [--json]
qoredb-goals record-rehearsal --evidence-dir DIR --archive DIR [--json]
qoredb-goals record-design --decision FILE --plan FILE --evidence FILE --archive DIR [--json]
qoredb-goals designs --archive DIR [--task ID] [--failure-family ID] [--json]
qoredb-goals release-space --plan FILE [--json]
qoredb-goals envelope --plan FILE [--json]
qoredb-goals repair-space --plan FILE [--json]
qoredb-goals read-space --plan FILE [--json]
qoredb-goals prefix-space --plan FILE [--json]
qoredb-goals gate-space --plan FILE [--json]
qoredb-goals splice-space --plan FILE [--json]
qoredb-goals field-space --plan FILE [--json]
qoredb-goals edge-space --plan FILE [--json]
qoredb-goals select-space --plan FILE [--json]
qoredb-goals weave-space --plan FILE [--json]
qoredb-goals price-inputs --file DIR --file-sha256 PIN --file-bin FILE --wave DIR --wave-bin FILE --out FRESH_INPUTS [--json]
qoredb-goals finite-prices --plan FILE --inputs FILE [--out FRESH_REPORT] [--json]
qoredb-goals verify-prices --plan FILE --inputs FILE --report FILE --sha256 PIN [--file DIR --file-bin FILE --wave DIR --wave-bin FILE] [--json]
qoredb-goals upstream-study --plan FILE --prices FILE [--out FRESH_REPORT] [--json]
qoredb-goals verify-upstream --plan FILE --prices FILE --report FILE --sha256 PIN [--json]
qoredb-goals dispatch-space --plan FILE --prices FILE --upstream FILE [--out FRESH_REPORT] [--json]
qoredb-goals verify-dispatch --plan FILE --prices FILE --upstream FILE --bin QOREDB_REFERENCE --work DISPATCH_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals owner-space --plan FILE --prices FILE --upstream FILE [--out FRESH_REPORT] [--json]
qoredb-goals delivery-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals verify-delivery --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work DELIVERY_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals online-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals verify-online --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work ONLINE_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals layout-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals verify-layout --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --bin QOREDB_REFERENCE --work LAYOUT_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals lifecycle-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals verify-lifecycle --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --bin QOREDB_REFERENCE --work LIFECYCLE_DIR --sha256 REPORT_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
qoredb-goals native-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 [--out FRESH_REPORT] [--json]
qoredb-goals verify-native --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --source D070_DIR --bin QOREDB_REFERENCE --work NATIVE_DIR --sha256 REPORT_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals causal-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals tournament --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --address D073_V3 [--out FRESH_REPORT] [--json]
qoredb-goals verify-tournament --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --address D073_V3 --report FILE --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-intervals --inventory FILE --inventory-sha256 PIN --trace FILE --trace-sha256 PIN [--json]
qoredb-goals bench-backfill --bin FILE --bin-sha256 PIN --work FRESH_DIR --rate 600|1200 [--seconds N] [--order forward|reverse] [--json]
qoredb-goals verify-backfill --work DIR --sha256 REPORT_PIN [--json]
qoredb-goals bench-handoff --bin FILE --bin-sha256 PIN --test-server FILE --server-sha256 PIN --work FRESH_DIR --pattern wave|pairs [--seconds 4|32] [--order forward|reverse] [--json]
qoredb-goals verify-handoff --work DIR --sha256 REPORT_PIN [--json]
qoredb-goals verify-handoff-cost --report FILE --sha256 REPORT_PIN [--json]
qoredb-goals verify-handoff-reuse --report FILE --sha256 REPORT_PIN [--json]
qoredb-goals verify-causal --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --bin QOREDB_REFERENCE --work CAUSAL_DIR --sha256 REPORT_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
qoredb-goals address-space --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT [--out FRESH_REPORT] [--json]
qoredb-goals verify-address --plan FILE --prices FILE --upstream FILE --owner D066_RECEIPT --layout D069_RECEIPT --lifecycle D070_V2 --native D071_RECEIPT --causal D072_RECEIPT --bin QOREDB_REFERENCE --work ADDRESS_DIR --sha256 REPORT_SHA256 --inventory-sha256 INVENTORY_SHA256 [--stores PHYSICAL_DIR] [--out FRESH_REPORT] [--json]
qoredb-goals verify-owner --plan FILE --prices FILE --upstream FILE --bin QOREDB_REFERENCE --work OWNER_DIR --sha256 REPORT_SHA256 --dispatch DISPATCH_DIR --dispatch-bin DISPATCH_REFERENCE --dispatch-sha256 DISPATCH_SHA256 [--out FRESH_REPORT] [--json]
qoredb-goals check-store --bin FILE --work FRESH_DIR [--plan FILE] [--against REPORT] [--history DIR] [--json]
qoredb-goals bench-server --bin FILE --work FRESH_DIR [--clients N] [--operations N] [--payload-bytes N] [--group-size N] [--against REPORT] [--json]
qoredb-goals bench-maintenance --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--maintenance-rows N] [--maintenance-ms N] [--json]
qoredb-goals bench-partition --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--hot-rows N] [--partition-ms N] [--repetitions N] [--tier-work FRESH_DIR [--tier-ms N]] [--json]
qoredb-goals bench-frames --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-cache --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--tier-cache-bytes N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-repair --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--mirror-ms N] [--repetitions N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-pool --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-layout --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-code --bin FILE --work FRESH_DIR [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--json]
qoredb-goals bench-pack --bin FILE --work FRESH_DIR [--shape revisions|churn|shift|template|printable] [--keys N] [--operations N] [--payload-bytes N] [--partition-rows N] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-demand --bin FILE --work FRESH_DIR [--trace FILE | --profile NAME --rounds N --payload-bytes N] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-proof --bin FILE --work FRESH_DIR [--trace FILE | --profile NAME --rounds N --payload-bytes N] [--sweeps N] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-placement --bin FILE --work FRESH_DIR [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-window --bin FILE --work FRESH_DIR [--backlog N] [--protection-ms N] [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-scrub --bin FILE --work FRESH_DIR [--policy balanced|online|window] [--scrub-ms N] [--failure-at-s N] [--return-after-s N] [--checked-ranges N] [--backlog N] [--protection-ms N] [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-extent --bin FILE --work FRESH_DIR [--extent-ranges N] [--batch N] [--lanes N] [--damage-repair whole|reflink] [--policy balanced|online|window] [--scrub-ms N] [--backlog N] [--protection-ms N] [--sizes FILE | --profile NAME --rounds N --payload-bytes N --small-bytes N] [--seed-package DIR] [--order forward|reverse] [--ranges N] [--tier-work FRESH_DIR] [--budget FILE] [--json]
qoredb-goals bench-domains --bin QOREDB_DOMAINS --trial EXTENT_DIR --work FRESH_DIR [--tier-input OBJECTS] [--order forward|reverse] [--json]
qoredb-goals verify-domains --bin QOREDB_DOMAINS --trial EXTENT_DIR --work DOMAIN_DIR [--tier-input OBJECTS] [--json]
qoredb-goals bench-renew --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --work FRESH_DIR [--base-bin PRIOR_DOMAINS] [--tier-input OBJECTS] [--json]
qoredb-goals verify-renew --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --work RENEW_DIR [--base-bin PRIOR_DOMAINS] [--tier-input OBJECTS] [--json]
qoredb-goals bench-flow --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FRESH_DIR [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals verify-flow --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FLOW_DIR [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals bench-cells --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work FRESH_DIR [--scenario recovery|priority] [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals verify-cells --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --work CELL_DIR [--scenario recovery|priority] [--base-bin FILE] [--renew-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals bench-containers --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --cells CELL_DIR --work FRESH_DIR [--base-bin FILE] [--renew-bin FILE] [--cells-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals verify-containers --bin QOREDB_DOMAINS --control QOREDB --trial EXTENT_DIR --base DOMAIN_DIR --renew RENEW_DIR --cells CELL_DIR --work PACK_DIR [--base-bin FILE] [--renew-bin FILE] [--cells-bin FILE] [--tier-input OBJECTS] [--json]
qoredb-goals check-performance --control FILE --bin FILE --work FRESH_DIR [--plan FILE] [--json]
qoredb-goals verify-order --bin QOREDB_REFERENCE --work ORDER_DIR --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-vote --bin QOREDB_REFERENCE --work VOTE_DIR --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-incremental --bin QOREDB_REFERENCE --work INCREMENTAL_DIR --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-cut --bin QOREDB_REFERENCE --work CUT_DIR --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-wave --bin QOREDB_REFERENCE --work WAVE_DIR --sha256 REPORT_SHA256 [--json]
qoredb-goals verify-file --bin QOREDB_REFERENCE --work FILE_DIR --sha256 REPORT_SHA256 --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-mount --bin MOUNT_REFERENCE --work MOUNT_DIR --sha256 REPORT_SHA256 --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-value --bin VALUE_REFERENCE --work VALUE_DIR --sha256 REPORT_SHA256 --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-sector --bin SECTOR_REFERENCE --work SECTOR_DIR --sha256 REPORT_SHA256 --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-routes --bin ROUTE_REFERENCE --work ROUTE_DIR --sha256 REPORT_SHA256 --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-directory --bin DIRECTORY_REFERENCE --work DIRECTORY_DIR --sha256 REPORT_SHA256 --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-columns --bin COLUMN_REFERENCE --work COLUMN_DIR --sha256 REPORT_SHA256 --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-fence --bin FENCE_REFERENCE --work FENCE_DIR --sha256 REPORT_SHA256 --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-custody --bin CUSTODY_REFERENCE --work CUSTODY_DIR --sha256 REPORT_SHA256 --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-overlap --bin OVERLAP_REFERENCE --work OVERLAP_DIR --sha256 REPORT_SHA256 --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-pair --bin PAIR_REFERENCE --work PAIR_DIR --sha256 REPORT_SHA256 --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-retire --bin RETIRE_REFERENCE --work RETIRE_DIR --sha256 REPORT_SHA256 --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-admit --bin ADMIT_REFERENCE --work ADMIT_DIR --sha256 REPORT_SHA256 --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals verify-readback --bin READBACK_REFERENCE --work READBACK_DIR --sha256 REPORT_SHA256 --admit ADMIT_DIR --admit-bin ADMIT_REFERENCE --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE [--json]
qoredb-goals progress --history DIR [--record REPORT] [--json]
qoredb-goals seed    --archive DIR --evidence FILE [--profile research|FILE] [--json]
qoredb-goals round   --archive DIR --nomination FILE --incumbent FILE --challenger FILE [--profile research|FILE] [--json]
qoredb-goals history --archive DIR [--task ID] [--failure-family ID] [--json]
qoredb-goals memory  --archive DIR --task ID --failure-family ID [--limit N] [--json]
qoredb-goals gate    [--profile research|FILE] [--json]
qoredb-goals profile [--profile research|FILE]
```

`assess` exits `0` only for `EligibleForReview`; it exits `3` for `Incomplete` or
`Refuted`. `round` archives whether or not promotion happens; the JSON contains
the decision. `assess --screen` binds a real `qoredb screen` JSON report to an
explicit refusal under the product gate. The digest identifies the report
bytes, not the correctness of the reported checks; the source kind is
disqualifying regardless of the byte counter. The archive layout is:

```
archive/
  archive.marker
  .lock
  runs/000001-seed-run.json
  runs/000002-round-000002.json
```

`seed` opens or initializes an empty archive. It requires an eligible assessment,
so a synthetic screen cannot seed the default product profile. The archive has
one cooperating writer. A synced, no-overwrite append is the authority; the
champion is derived from the seed and promoted records, not a second pointer.
Gate bytes are pinned by the seed, and the first comparable round pins the
promotion policy even if it keeps the incumbent. Used holdout and training
identities are tracked across tasks in that archive. Content labels do not
enforce isolation outside it.

The local archive refuses to exceed 4,096 entries, 16 MiB per entry or 64 MiB
total encoded entries. Keep raw data outside it. A separate archive is a
separate experiment scope, not permission to relabel already exposed cases as
fresh.

### Local store regression: `check-store`

Use `check-store` to test one build or compare what two builds can do on
the same generated history. For example, with two trusted local executables:

```sh
work=$(mktemp -d)
goals=target/release/qoredb-goals
"$goals" check-store --bin ./previous/qoredb --work "$work/before"
"$goals" check-store --bin target/release/qoredb --work "$work/after" \
    --against "$work/before/report.json"
```

A previous build can fail a check and still produce a useful report.
`--against` requires the same plan bytes and a complete inventory for
the report's schema. The **231 local checks** in v24 are independent of the
49 mandatory multi-PB qualification checks. The original 29 local checks
are preserved; v2 added nine transaction checks, v3 added one live
range check and ten subscription checks, v4 added nine branch checks,
v5 added ten temporal range checks, v6 added ten service checks and
v7 added five grouped publication checks. Version 8 added seven online
index checks, v9 added ten partition checks, v10 added nine external
placement checks, v11 added eight verified frame-read checks, v12
added eight automatic tier-cache checks, v13 added eleven protection
and repair checks and v14 added six rotated pool checks. Version 15 added
two donor-selection checks and seven compact sealing checks. Version 16
added nine four-group coding checks. Version 17 added nine version
packing checks. Version 18 added eight checks for choosing references.
Version 19 added eleven checks for sharing proofs within a lookup.
Version 20 added ten checks for coded slot placement. Version 21 added
eleven checks for immediate and rolling sixteen-pattern assignments.
Version 22 added eight checks for live coded verification and recovery.
Version 23 added nine checks for grouped extents and parallel repair.
Version 24 adds five checks for copy-on-write repair and fallback.
Checks unknown to a previous
report are **added**, not retroactively passed or failed. Run the current
checker against both binaries to compare on the same inventory.
It distinguishes a **fixed** failure from a check
that previously never ran, and a **regression** from a loss of coverage.
The comparison binds the earlier report digest. It cannot authenticate the
report, promote the build or turn an earlier failure into a passing run.

`--bin` must be an explicit path to a trusted local `qoredb` executable.
`--work` must not exist and its parent must exist. Choose a short path:
the absolute `FRESH_DIR/sockets/check.sock` must fit 107 bytes. Apart from the optional
compact `--history` ledger, all artifacts stay under `FRESH_DIR`.
The runner uses no shell, no PATH lookup and no command string from
the plan: each step is a direct bounded `exec` with bounded stdout/stderr, a
120 s per-command timeout (including the service exercise) and a 20 min
run deadline. It fails closed on a bad
binary, a stale work path, an out-of-bounds plan or a command that does not
return one JSON value. Deliberate invalid polls, ACKs and range cursors must fail with
the expected reason and **no** data on stdout.

The [editable built-in fixture](../examples/check-store.json) covers exact rational ties, pinned
cuts, effective-time bounds and ties, an empty live payload, a no-hit query, a
sparse term, tombstones without fallback, delete/restore, history, Unicode
lowercasing and writes after the index completes. `--plan FILE` replaces it.
The plan is generated input only:

```json
{
  "schema": "qoredb-goals/check-store-plan/v1",
  "documents": [
    {"label": "a", "text": "red fox"},
    {"label": "b", "text": "blue"},
    {"label": "c", "text": "green"}
  ],
  "commits": [
    {"request": "r1", "mutations": [
      {"entity": "a", "op": "put", "event_time": 10},
      {"entity": "b", "op": "put", "event_time": 10},
      {"entity": "c", "op": "put", "event_time": 10}
    ]},
    {"request": "r2", "mutations": [
      {"entity": "a", "op": "put", "event_time": 20, "text": "red red"}
    ]},
    {"request": "r3", "mutations": [
      {"entity": "b", "op": "delete", "event_time": 20, "reason": "gone"}
    ]}
  ],
  "index_after": 2,
  "queries": [
    {"label": "q1", "text": "red",
     "selector": {"kind": "latest"}, "phase": "initial"},
    {"label": "q2", "text": "red",
     "selector": {"kind": "all"}, "phase": "initial"},
    {"label": "q3", "text": "red",
     "selector": {"kind": "latest"}, "phase": "late"}
  ]
}
```

`index_after` splits the ordered commits into the prefix that is ingested
before indexing and the tail committed after it. Selectors are `latest`,
`oldest`, `all`, `exact` by request and ordinal, or `event_time` by epoch.
Queries are `initial` at the prefix head or `late` at the post-index head, and
may pin a cut with `at` using a request label. Use up to 24 documents,
3–24 commits, 1–24 mutations per commit (256 in total) and up to 24
queries. Text is limited to 2 KiB per field and 64 KiB across documents and
payload overrides. Plan paths and raw store locations are not accepted.
Include a latest, oldest or all query without `at` in each phase.
For those same selectors the initial phase needs a multi-hit query for
pagination and a sparse query (1–2 hits among at least three live documents).
Without these, the relevant checks are `unchecked` and the run fails.

The runner independently replays the same commit requests to derive versions,
per-selector corpora, exact rational scores and feed records before invoking
the binary. It checks:

- `init`, ordered `ingest`, `point` latest/oldest/exact/event-time, `history`
  and streamed `feed` pages;
- exact reuse of replay request IDs with no new transaction, event or feed row;
- `search` path `scan` before indexing, partial coverage before resuming `index --limit`, and
  path `index` for latest/oldest/all after completion; event-time and exact
  stay on the scan path;
- indexed-versus-`--scan` equality of terms, documents, tokens, hits, order,
  versions and unreduced score fields, plus pagination through `next` across writes;
- the same answer through a generated `--cut` document and through `--at`;
- automatic maintenance via `index --status` without updating the index;
- `backup`, `verify`, `restore` report agreement, independent file digests,
  source and restored `audit`, and identical answers at the same pinned cuts;
- a fixed [guarded transaction](operator.md#guarded-transactions-and-outcomes)
  sequence on that same indexed store. This adds an order and shipment in
  one transaction, a disjoint update from an earlier cut, a stale point
  read, competing empty-range claims, a read-only check and a stale second
  write in a two-key batch. Verify conflict exit codes **and** exact JSON,
  retries and lookup by ID. A second restore must preserve the outcomes,
  ordered feed, audit and both search paths;
- bounded live ranges and two named [subscriptions](operator.md#durable-subscriptions)
  on the same store. Check stable redelivery, refused budgets, duplicate,
  stale and foreign ACKs, independent progress and catch-up after a
  further two-event commit. A third restore must preserve both the
  caught-up consumer and the outstanding delivery;
- two [writable forks](operator.md#named-branches) and a nested fork
  starting at earlier positions. The oracle copies and replays only
  each selected prefix, then applies each branch's own successful edits.
  Check duplicate request IDs on siblings, local conflicts, exact
  retries, origin-labelled feeds, effective-time ties, backdated edits,
  ranked answers, private deletion and restoration. A fourth restore
  must preserve all three histories, the main index and subscriptions;
- [temporal ranges](operator.md#enhanced-range-reads) on those same
  histories. Apply each distinct plan selector and recorded cut to the
  range oracle. Check recorded and effective changes, untimed events,
  replacement, ties, tombstones, restore, prefix and interval filters,
  creator identity and empty pages. Require rejection of changed cursors
  and insufficient bytes. Continue source cursors on the restored copy.
  Check the main timed count against replay. For fixed inputs verify
  that adjacent co-written keys share one frame decode and an effective
  winner decodes less than reading the entire version chain;
- the [local server](server.md) on the fourth restored copy. Two
  connections must agree on pinned points, paged temporal changes and
  ranked search across the same four lineages. Verify a private edit,
  the actual conditions of a prepared transaction, a disjoint commit,
  an overlapping insert in a filtered range, exact retries and an
  abandoned session. Check live transaction delivery, then close the
  server and verify the suffix, decisions and outstanding token through
  the direct operator. These extra writes affect the disposable restored
  copy, not the measured original store;
- a [grouped writer](server.md#sharing-a-durable-commit) on that same
  copy. Eight clients each write two keys, including a common key at
  one effective time. Independently check every receipt, intermediate
  feed position, predecessor, time tie and indexed winner. Replay IDs
  in reverse and try changed intent. Kill the writer, recover and verify
  the outstanding consumer page, outcomes and audit. `group_publication`
  describes only the first eight submissions. No minimum sharing ratio
  is required for correctness;
- [automatic indexing](operator.md#automatic-online-maintenance) on a fresh
  copy of the plan plus 20 generated documents. Create a byte-verified
  unindexed control. Check negative admission cases and trigger on the
  third qualifying scan. Write a replacement and deletion during a
  partial build, kill the server and recover. Verify the same cursor,
  rankings, original pins and exact unfinished suffix after resumption.
  Compare with eager indexing of the same history. Add a restoration,
  replay the write and audit both stores after shutdown. `maintenance`
  records both paths, batch bounds, timings, file sizes and decoded
  frame bytes. This exercise does not change the main store totals;
- [range partitioning](operator.md#online-range-partitioning) on a
  separate pair of byte-identical empty stores. Run the same 18 writes
  on both. Check admission at nine positions, protect six recent rows,
  kill with one eligible batch outstanding and recover. Compare the
  durable marker before resuming, audit the exact resumed suffix, and
  compare pinned answers and retries with replay and the control. Test
  full drain, a large singleton and the decoded limit on independent
  histories. Verify backup and restore, switching movement off and on,
  then use a search cursor and outstanding delivery whose own frames
  move before continuation and ACK;
- [external placement](operator.md#external-history-tier) with four
  sealed ranges and byte-identical control copies. Move the first
  range, read through it, write three more transactions and kill with
  three ranges outstanding. Check exact recovery and resume, then
  compare all pinned probes and retries with the local control and
  independent replay. Check paused operation, portable backup, reads
  without fallback and the binding and audit failure paths for missing
  and corrupted objects. Refusals must have the expected reason and
  expose no result;
- [verified frame reads](operator.md#verified-frame-reads) from four
  externally routed ranges. Check the whole and unbound controls, kill
  after building one proof and resume only the three missing ones. Verify
  atomic proof publication with new transfers, paused and uncovered
  reads, branch inheritance, outcomes, retries, feed and portable restore.
  Predict affected transactions from the immutable file inventory.
  Probe missing files, changed ranges and one changed frame on disposable
  copies. Require the selected fault to fence the server, unaffected
  interior siblings to remain independently readable on a healthy bind,
  and the full audit to refuse every damaged copy;
- [automatic tier reads](operator.md#automatic-tier-reads) using the
  same inventory. Check admission, default and explicit bounds, exact
  cold and repeat charges, singleton and capacity bypass, replacement
  under changing demand, bulk-read isolation, paused operation, restart
  and durable-proof priority. Warm a range, change just the selected
  transaction and require a checksum refusal and a recovery fence;
- [second-copy protection](operator.md#protect-and-repair-external-ranges)
  of a four-object prefix. Observe one immediate step, complete the
  copy on a new bind, then verify capped and healthy repetitions,
  restart and paused movement. Remove interior primaries and truncate
  the corresponding endpoints on the **other** side. Verify renewal
  in both directions. Separately recover an empty primary and a
  corrupted one in bounded offline pages. Require specific failures
  for missing donors, hard links, overlaps and invalid cursors.
  Check inventory digests and unchanged-file identities, then compare
  answers, audit, frame proofs and cache accounting with controls;
- [rotated pool placement](pool.md) on a copy of the sealed fixture.
  Recompute every assigned member from the independent digests.
  Verify all twelve files, count rejected attempts and check all six
  paired outages. Reject unassigned copies as donors. Exercise full,
  paged, single-member and legacy-source repair and confirm healthy
  rechecks write nothing;
- [balanced member recovery](pool.md#balancing-donor-reads) on the
  same inventory. Verify placement-order ties, a prior load forcing the
  other donor, a damaged preferred donor and fail-closed exhaustion.
  Require the exact eight-slot page, returned loads and restored digest;
- [compact sealing](operator.md#compact-transaction-frames) on a
  matched 12-write history. Check admission on a protected hot tail
  and require the real CLI to refuse missing partition rows. Compare
  four three-row batches with unchanged sealing. Check 27 independent
  probes, exact retries, a kill, recovery, rebind with each setting,
  a verified backup, replay on restore and identical offline audits;
- [coded storage](coded-tier.md) on the same four objects as the
  triple pool. Seed a complete binding from the legacy tier and compare
  all 16 pieces with independent encoding and live placement. Check
  all six paired outages, fallback after corrupt, truncated or missing
  pieces, refusal on exhaustion, one group rebuilt with another
  withheld, a clean recheck, source-assisted repair and portable restore;
- [version packing](operator.md#version-packing) on 12 timed puts
  cycling through three keys. Compare identical compact, independent
  and temporal histories across two ranges. Check admission, physical
  winners, dependency charges, 25 answers, 12 retries, crash recovery,
  disabled rebind, restore and complete audit;
- [reference selection](operator.md#choosing-references) across three
  near copies of one key. Compare compact-only, independent, greedy,
  planned, adaptive with 16 middle hits and adaptive without demand.
  Require the predicted winners and authenticated point spans,
  including after further reads, process interruption, explicit
  recovery, six exact retries, disabled rebind and complete audit;
- [shared proofs](operator.md#share-a-proof-within-a-lookup) on those
  same controls. Compare separate and shared dependent reads, independent
  points, repeated lookups, cold rebind, the transient miss and hit,
  whole and local paths, and a corrupted anchor after successful use;
- [coded placement](coded-tier.md#choosing-a-placement) on sixteen
  unequal one-position ranges. Check admission, digest, cycle and
  byte-balanced layouts, physical role bytes, policy inheritance,
  two lost groups, partial coverage, resumed growth and final audit;
- [sealed-window placement](coded-tier.md#inspect-a-schedule) using those
  same objects. Compare the two mask modes, a legacy cycle, paged replay,
  cold counters, flagless continuation, lost groups and portable restore;
- [automatic scrubbing](coded-tier.md#automatic-scrubbing) on the same
  digest control. Check opt-in admission, repeated healthy sweeps,
  repair, degraded operation, no premature credit, explicit return,
  cold reset and independent evidence reconstruction;
- [grouped extents](coded-tier.md#grouped-extents) and batched
  scrub workers on that same subject. Independently derive physical
  file names, offsets, bytes, work boundaries, file replacements and
  restored coverage;
- [copy-on-write repair](coded-tier.md#copy-on-write-repair) on the
  same grouped store, including targeted offline repair, automatic
  scrubbing and damage in a returning group.

`partition` is recorded when `partition.audit` passes, not when the
window is first observed. It distinguishes durable totals from the
last process's work. Stored bytes moved on restart must equal the
change in the packed prefix. Directory sizes, batch limits, restored
coverage and the control's stored bytes must agree. A run failing
before the audit can still be compared without inventing measurements.
Similarly, `tier.audit` publishes `tier`: prefix and byte totals,
observed reads, movement after restart, external inventory, restored
coverage, catalog and package sizes and fault counts. The checker
rejects an inconsistent status rather than waiting for a better one.
`tier.frame_damage` publishes `tier_read`. For the same twelve external
positions it records whole and frame bytes, the initial and resumed
backfill charges, proof sizes, route checks and damage isolation.
The file totals reconstructed from the two read paths must agree
with the complete backfill, including directory bytes.
`tier.cache_damage` publishes `tier_cache` after all eight cache checks.
The first cold range length must match the first backfill charge, and
two selected frames plus reported savings must equal two whole reads.
The recorded counters describe distinct probes, not one accumulated
session. In particular, the 300-byte eviction case begins with its own
cold cache. A separate two-record probe requires exact frame and whole
byte totals through a sweep and a switch to alternating ranges. A
failure before the final probe carries no cache observation.
`tier.mirror_audit` publishes `tier_mirror`. The recorded charges are
from separate probes. Require every mirror check, the previous cache
checks and the same first-range and total external lengths as the
frame inventory. A separate verifier rereads each needed donor on
private copies and checks written bytes against the shared operation.
Its byte comparison is not a durable repair timing test. Created
copies and repairs count separately; a healthy repeat must not rewrite
files. Failed or unexecuted final checks cannot supply a successful
observation.
`tier.pool_audit` publishes `tier_pool` only after all six pool checks.
Require the original first and total range lengths from the frame
inventory. Across the six paired outages every first choice is
unavailable three times, and its second choice is also unavailable
once. For N successful fetches per run, require 3N failovers and 4N
missing attempts. Repair evidence separates slot reads from target
read-back and legacy source bytes. Its recorded aggregate covers the
initial full repair and seeding probes, with a separate target-only
write charge.

`tier.pool_donor_second` publishes `tier_donors`. The first two bytes
of each object digest determine assignments. Recompute the selected
length from `tier_pool.range_bytes` and check the lost member and
first body against the previous repair. The carried loads include
the rejected same-length read. `compact.audit` publishes `compact`
only after all seven checks. The fixture's 12 timed puts, including
nine predecessor links, must occupy 1,572 bytes. Stored bytes before
conversion depend on the store ID. Check the unchanged decoded work,
all envelope, restart and restoration totals and the refusal count.
These validations apply to `--against` and to the dashboard.

`tier.code_audit` publishes `tier_code` after all nine coded checks.
Require the earlier four pool lengths, first backfill length and
total, and the exact two healthy slots implied by the earlier donor
digest prefix. Check the half length of **each** object before adding
them. For four ranges and six paired outages, 24 successes require
48 actual piece reads, 24 accepted pairs and 32 absent attempts.
Target replacement charges two helper pieces for each piece written
and verified. The observation separates fresh seeding, live placement,
serving, held-out recovery and scrub; it is not one cumulative bill.

`packing.audit` publishes `packing` only with all nine checks. The
compact fixture is exactly 25,905 bytes. Compare each independent
length and all six reference savings with its control, require
byte-identical anchors and check the actual proven read of positions
4 and 1. The ledger retains both length arrays, so coordinated edits
to a reported total and its counter are not enough to pass validation.

`packing.plan_audit` publishes `packing_plan` only after all eight
checks. The three seed puts are held behind a three-row hot tail
until three triggering commits arrive. A miss, a branch point and a
feed must not train the planner. The selected middle and last links
must never coexist. Require one middle span with advance demand, two
without it and two for the last version when the middle is protected.
The window advances on late hits but the chosen links and all their
charges stay fixed. The checker reconstructs the three timed compact
bodies from the reported identity and deterministic seed. It recomputes
the independent and both dictionary lengths with the pinned compressor
and checks the saving, demand score, bound and persisted evidence on
input to both `--against` and `progress`. This validates consistency,
not the provenance of an untrusted report.

`proof.audit` publishes `proofs` only after all eleven checks. Reconcile
each snapshot with the v18 store ID and exact per-frame lengths.
For a three-row range require two verified spans for the dependent,
two 224-byte directory visits without sharing and one with sharing.
The unindexed copy must pay one whole object on a cold miss; the
transient hit must subtract both stored spans from that object's
length, not credit a second object. Damage a live private copy only
after a successful shared point. An intact sibling must still answer;
the dependent must now fail **specifically** on frame verification and
the service must exit with its recovery fence. Startup failures or
lost connections do not pass this probe.

`placement.audit` publishes `placement` only after all ten checks.
Independently reconstruct each fixture transaction, frame, range
directory, cumulative offset and digest. Derive the row loads, all
eight slot totals, odd object count and busiest repair link. Digest
placement reports zero marker counters, so the comparison records
its independently derived peak separately. With groups 1 and 3
withheld the two surviving groups must serve every point. Rebinding
without a flag preserves the cycle and rejects a conflicting mode.
Resuming the eight-range balanced prefix must reproduce the exact
uninterrupted placement without rewriting the original pieces.

`window.audit` publishes `window` only after all eleven checks.
The v20 and v21 observations must name the **same** store and ordered
object inventory. Reconstruct each winning mask, padded load, direction
and peak independently. The complete 16-range backlog gives 16 / 108
visible ranges and 0 / 15 new previews. The four pages of catalog
replay must check 4, 8, 12, 16 cumulative assignments online and
0, 0, 4, 16 with look-ahead, reading exactly 1,216 locator bytes per
mode and no shard bytes. Compare timing bounds, not particular times.
Require a null `last_mask` on reset, not a missing field. Both
`--against` and reloading dashboard entries repeat the validation.

`scrub.audit` records `scrub` for the same sixteen objects. Independently
replay all four role encodings, a damaged role, an empty group with
another withheld and a healthy return. Require the charging of every
checked piece and actual repair read-back. Count each first-pass
repair just once even when the service starts a fresh sweep before
sampling. A `waiting` report must have no completed pass. The held
group remains out of foreground service after return until rebind.
Read-only observations cannot supply arbitrary counts, hidden missing
fields or another store's progress. Replay of reported sweep counts
uses bounded arithmetic, never a loop over a supplied pass count.

`extent.audit` records `extent` only with all nine new checks and
the same v20–v22 inventory. With width five, require 5, 5, 5 and 1
logical ranges in four publications instead of sixteen. Compare all
slot files to independent reconstruction. The sixteen 228-byte
records must account for 3,648 record bytes per sweep. Derive the
maximum bytes in a two-unit turn and require two workers. Join
progress and worker samples only across an unchanged sweep boundary.
Check one damaged piece in a multi-piece file, a lost group with
another withheld, verified return and a portable restore. Recheck
the observations on `--against` and dashboard reload.

`reflink.admission` probes the work filesystem with two disposable
files and the native clone operation, not a shell command or operator
claim. Check explicit opt-in, inherited width, omission on a plain
bind and four refusals. A capable host must show actual clone charges;
an unsupported one must show the full fallback charge.
`reflink.offline` damages the first one, first two and all pieces
of the file with the most pieces (ties by extent, then slot). It
also tests a short file, an absent file and damage in the withheld
group. Recompute the page, donor roles, pair rejections, per-slot
bytes and the inode replacement decision. `reflink.live` checks a
complete sweep after one damaged piece. `reflink.return` requires
an empty group rebuilt whole and a separate damaged group parked
until explicit return. The return owes its own helper and write
charges. `reflink.audit` binds all six pages and the three sweep
states to the v23 subject. A passed audit without those records,
or a changed report with a recomputed entry digest, fails replay.

The report is `FRESH_DIR/report.json` and, with `--json`, stdout. It carries
the binary and plan SHA-256, per-check status/count, failures, per-query
`path`, `examined`, `decoded_bytes`, measured command milliseconds, observed
store bytes and plan coverage. `coverage` describes the input plan.
`transactions` lists the additional checked decisions, including replay
and restored lookup flags. `deliveries` records page positions, counts,
decoded bytes and token digests. `branch_inventory` records the final
store-wide totals. Successful runs since v4 include branch payload and frames
once each, not again for every descendant. Since v5 `ranges` reports each
completed probe's selector, filters, cut and branch, limits, pages,
empty pages, item and work counts, command milliseconds and whether it
resumed on the restore. File lengths include allocation slack; stored
frame bytes omit indexes. `decoded_bytes` counts the engine's decoded frame
work, not device reads. Command times include CLI startup, not just query
execution. Exit status is `0` only when every check passed; a
failed or unchecked check exits `1`.

`check-store` is local regression evidence. It does not qualify multi-PB
capacity, durability, recovery, a production SLO or the product gate, and a
passing run covers only the behaviours its plan exercises. Keep plan text and
stores synthetic; never point it at owner data or credentials.

Use [bench-server](server-benchmark.md) for mixed client measurements.
It runs separate fresh stores, exercises the live service under two
locking policies and checks process recovery against the generated ACK
ledger. Its reports compare only with matching benchmark reports, not
with `check-store` reports or multi-PB evidence.
Use [check-performance](performance.md) to compare two builds or two
publication widths under a bounded repeated workload plan.
Use [bench-maintenance](maintenance-benchmark.md) to measure live writes
and queries during a build against unindexed and prebuilt controls.
Use [bench-partition](partition-benchmark.md) to alternate movement
and no-movement runs on the same history. Verify the sealed byte total,
work during writes, hot tail, reopened seed reads and complete replay.
With `--tier-work`, [compare two storage locations](partition-benchmark.md#external-placement)
against keeping those same ranges inside the catalog.
Use [bench-frames](frame-benchmark.md) to compare individual verified
transactions with whole objects on the same external history, including
proof construction, allocation, startup and point latency.
Use [bench-cache](frame-benchmark.md#automatic-cache-comparison) to
measure a bounded automatic policy on those same bytes and compare its
decisions with independent replacement models.
Use [bench-repair](repair-benchmark.md) to compare separate and shared
donor verification, then measure foreground publication and historical
points with protection off, checking intact copies and repairing losses.
Use [bench-pool](pool-benchmark.md) to lose two pairs of slots at a
time, rebuild each member individually and compare measured skew and
rebuild charges with full-copy and unpaired controls.
Use [bench-layout](layout-benchmark.md) for a same-history comparison
of original and compact sealing. It actually rebuilds each member under
both policies, compares rehashed and fixed placements and prices an
illustrative foreground load separately from the recovery floor.
Use [bench-code](code-benchmark.md) to keep the same sealed bytes,
verify the four coded pieces, remove two groups, then rebuild one
while the other remains unavailable. Compare the same losses on
triples with shared, split and equal-total bandwidth budgets.
Use [bench-pack](packing-benchmark.md) to test a change in the
underlying encoded history under those same outages. A supplied
[planning budget](../examples/pack-budget.json) changes only the
hypothetical assessment, not the oracle, standard screens or gates.
Use [bench-demand](demand-benchmark.md) to test all five packing
policies on a common seed with pending, tail and held-out point reads
during growth. The command checks placement and repairs and reports
where the shared bandwidth preference changes with the point rate.
Use [bench-proof](proof-benchmark.md) to measure sharing under growth,
compare both paths on the same repaired files and separate directory
visits from authenticated frame and shard bytes.
Use [bench-placement](placement-benchmark.md) for the three coded
assignments, replay of a particular generated seed, actual group
replacement charges and bounds on any possible link balance.
Use [bench-window](window-benchmark.md) for `balanced`, `online` and
`window` with the same arrival schedule. Separate a link-rate gain
from local backlog, preview bytes, restart work and time to protection.
Use [bench-scrub](scrub-benchmark.md) to measure verification during
two-group recovery, run mixed main and branch operations, check
durable stream redelivery and price independent, shared and
interrupted schedules against both deadlines.
Use [bench-extent](extent-benchmark.md) for a matched placement
under one-file, batched and grouped policies with serial and parallel
verification, including single-piece damage and timer-only bounds.
`--damage-repair reflink` adds paired copy-on-write repairs.
The [block-map check](extent-benchmark.md#check-the-actual-file-mappings)
tests the footprint separately. [extent-domains](extent-benchmark.md#compare-failure-domains)
prices different failure topologies without claiming implementations.
Use [`bench-domains` and `verify-domains`](domain-benchmark.md)
to build and independently check physical 4/2, 5/3 and 6/4 media
against an existing generated extent trial. Use
[`bench-renew` and `verify-renew`](domain-benchmark.md#bounded-recovery)
to reuse a verified physical result, test interrupted group repairs
and compare against the ordinary operator. Use
[`bench-flow` and `verify-flow`](domain-benchmark.md#target-local-verification)
to measure target-reader traffic, replay the connection transcripts
and price verification on separate or shared paths. Use
[`bench-cells` and `verify-cells`](cell-benchmark.md) for measured
device loss, automatic discovery, repair pacing and the projected cost
of an unknown fault. Use [`bench-containers` and
`verify-containers`](cell-benchmark.md#packed-containers) to separate
file packing from within-range read order, check paid repair and test
cold-page and independent point-service bounds. The same replay also
prices [binding frequency and selective parity](cell-benchmark.md#whole-range-reserves).
Use [`verify-order`](research/late-order.md) for an independent
reconstruction of completed interactive inputs, the order chosen after
staging, each feed prefix, ledger charges and voter exchanges.
Use [`verify-vote`](research/vote-order.md) to check the four matched
paths with and without a planner or private draft. It checks resumed
feed pages, charges validation **inside** votes, preserves concurrent
work when removing ledger time and compares ACK and drain separately
in both execution orders. [`verify-incremental`](research/incremental-order.md)
also checks early observation coverage, which selectors and bindings
changed, and how many physical validator probes remained at each
phase. [`verify-cut`](research/cut-order.md) reconstructs linked orders,
accounts for early storage and frame verification separately, and
compares full command resolution with witnessed activation under both
layouts. [`verify-wave`](research/wave-order.md) follows several
windows on one history. It distinguishes prepared, installed and
decided prefixes, checks the inputs that require earlier replies,
and charges abandoned work and final proof closure.
[`verify-file`](research/file-order.md) reuses that pinned history,
reconstructs each physical directory and transcript, checks direct
answers and altered copies, and measures the synchronized device
work separately from agreement. [`verify-mount`](research/mount-order.md)
tests loss of storage holders and the cost of reacquiring verification
on the same files. It checks every subset of available roles and
distinguishes independent sites from colocated slots.
[`verify-value`](research/value-order.md) checks continuing histories,
reversible cold representations, page-level audit sharing and the
request density needed to justify checking and returning a whole
generation. [`verify-sector`](research/sector-order.md) independently
reconstructs the value and temporal-route sectors and the read
schedule. It distinguishes task and volume observations from
media service, and generation-local audit reuse from a bound for
dispersed arrivals. [`verify-routes`](research/route-order.md)
bounds distinct checks before attributing savings to any coverage
record. It compares projected and original temporal routes with
zero credit, checks the first fitting mix and its neighbor, and
intersects the alternative workload screens at the same placement.
[`verify-directory`](research/directory-order.md) checks absolute
slots, key moves, late corrections and fallback across consecutive
generations. It prices the additional routing work still affordable
after a volume lookup, not a global index supplied for free.
[`verify-columns`](research/column-order.md) checks the split
volume files, exact time masks, column dictionaries, partial-cut
answers and fallback costs. Its histogram-preserving rotation is
a representation control, not a new timed history.
[`verify-fence`](research/fence-order.md) runs that full check first,
then checks both query paths against its answers and charges. It
rebuilds the private files' expected bytes, the damaged pack digest
and hit/miss witnesses independently. It rejects missing observations,
stale grants reported as successes and inconsistent renewal bills.
Separate the cost of a change from a request: price push, pull, limited
observer resources, one lost group, full restart and repeat verification.
Recorded times, notifications and host limits are not attestations.
[`verify-custody`](research/custody-order.md) checks the donor basis,
replacement digest, reported file identities, overlapping coverage,
temporal answers and role charges after each repair. It reconciles
readback, installation and intervening counters against a complete
extra key-table or pack read. A missed event or cache hit cannot be
ruled out by counters alone. Price the spare holder and copy-switch
fallback separately; compare each measured pause with the time
available at the assumed repair rate. A byte saving is not a latency pass.
[`verify-overlap`](research/overlap-order.md) checks the order of
verification, drain, selector publication, first usable response and
retirement. Reconcile exact writer read/write bytes by phase as well
as storage counters. Keep reader witnesses separate from query sweeps.
Check both rate-based concurrency and whole groups that can finish by
each deadline; price the extra lanes instead of rounding away unfinished
work. A parallel capacity estimate cannot substitute for observed service.
[`verify-pair`](research/pair-order.md) checks overlapping preparation
intervals, each worker's logical and storage reads, the combined
block-counter span, intermediate and final markers, failed proof reuse
and cleanup debt. Do not add overlapping block observations. Keep
time to first service, cumulative interruption, peak interruption,
selector occupancy and complete pair time separate. Compare a
conflict against the full cost of preparing another member without
unearned selector savings.
[`verify-retire`](research/retire-order.md) tracks displacement
through actual cleanup, including in-flight workers, directory sync,
duplicate tickets, interrupted publication and stale attempts after
slot reuse. Keep naturally observed overlap separate from forced
stalls. Charge selector time, worker time and the lifetime of a
claim separately. Compare booking capacity at selection with booking
before preparation; D059 implements only the latter.
[`verify-admit`](research/admit-order.md) compares both rules
under equal scratch and restart bounds. Check slot identities
before and after the switch, not just successful cleanup. Charge
abandoned work and count only whole groups that have settled
by each deadline. A stalled claim need not consume a worker;
test loss of a worker separately. The [D060 decision](research/admission-060.json)
records equivalent modeled coverage despite different resource use.
[`verify-readback`](research/readback-order.md) compares the first
usable response from a common
peer-read trigger, cumulative and peak interruption, the sum of
selector calls, the span through release and full settlement. A
gap between calls is still occupied if the pair owns the writer.
Do not credit a proof on a different volume without continuous
identity checks, or count a deliberately paused peer as a timing
sample. A completed provisional read is not a selected repair.
These are experimental checks, not additions to the ordinary-store
or joint denominator.

### Structural nominations

For a paired **architecture** trial use `change.architecture` instead
of repurposing a prompt or changing the research method at the same time.
The comparison plan must name the workload, prior art, mechanism, joint
goal risks, budgets, discriminating case, oracle and stop rule. Keep the
operator-approved plan outside the nomination. Both observations must
include its digest in their artifact inventories; if `verification` is
present its plan digest must also agree. Example `change` object:

```json
{
  "architecture": {
    "plan_sha256": "<64 lowercase hex digits of the frozen plan>",
    "strongest_control": "Batched projection deltas with exact predicate and ranking checks",
    "binding_constraint": "A joint current read waits for independent progress barriers",
    "mechanism": "Use one closed history interval to validate multiple earlier answers",
    "displaced_work": "Build and retain interval evidence and pay for exact fallback",
    "distinguishing_case": "Different starting cuts during transfer of ownership",
    "stop_if": "An answer diverges or the control needs no more coordination or work"
  }
}
```

This is a nomination, not permission to run. The parser checks shape and
nonempty fields; it cannot assess originality, recognize paraphrases or
approve the control. An early analytical falsifier need not manufacture a
champion, score or holdout. Record it in the campaign. Do not give a
structural result credit as a retrieval-policy gain.

### Method nomination example

```json
{
  "schema": "qoredb-goals/nomination/v1",
  "id": "n-memory-replay-1",
  "task": {
    "task": "qoredb.multi-pb",
    "failure_family": "steady-ingest-recovery"
  },
  "model": { "name": "research-model", "version": "1" },
  "change": {
    "prompt": "use replay checkpoints after lost ACK",
    "skills": ["test-time-memory"],
    "retrieval": "audited archive nearest failure family",
    "weights": { "memory_weight": 0.7 }
  },
  "hypothesis": "retrieval from prior audited recovery runs reduces rework",
  "predicted_effect": {
    "metric": "holdout_score",
    "direction": "up",
    "minimum_relative": 0.01
  },
  "training_case_digests": ["train-a", "train-b"],
  "holdout_case_digests": ["holdout-a", "holdout-b"],
  "memory_run_ids": ["seed-2026-12-11"]
}
```

Adding `"holdout_score": 0.99` to this object is rejected by `serde` as an
unknown field. A model cannot pass results through the nomination schema.

### Evidence example (abridged)

```json
{
  "schema": "qoredb-goals/evidence/v1",
  "run_id": "chg-2026-12-11",
  "nomination_id": "n-memory-replay-1",
  "task": { "task": "qoredb.multi-pb", "failure_family": "steady-ingest-recovery" },
  "runner": { "name": "audited-runner", "version": "1", "audited": true },
  "environment": {
    "profile": "linux-domain-sync",
    "host": "test-topology",
    "cold_state": "mixed",
    "fs_sync": true
  },
  "dataset": {
    "source_kind": "representative_copy",
    "logical_retained_bytes": 2000000000000000,
    "read_only": true,
    "representative_reviewed": true,
    "review_note": "approved trace shape; owner review recorded",
    "digest": "dataset-multi-pb-representative-a",
    "semantics": {
      "source_format": true, "event_sizes": true, "transaction_shape": true,
      "key_skew": true, "history_depth": true, "late_events": true,
      "deletions": true, "retention": true, "retry_ids": true
    }
  },
  "modes": ["cold_open", "mixed_sustained", "background", "recovery",
            "lost_ack_retry", "corrupt_input", "backup_restore"],
  "metrics": { "holdout_score": { "value": 0.84, "unit": "ratio" } },
  "bounds": { "latency_p99_ms": { "direction": "at_most", "limit": 500.0 } },
  "outcomes": {
    "attempted": 120, "accepted": 110, "refused": 5, "repeated": 3,
    "unacknowledged": 2, "independently_accepted": 100,
    "cost_micro_usd": 900000
  },
  "holdout": {
    "snapshot_digest": "holdout-2026-12-11",
    "case_digests": ["holdout-2026-12-11-a", "holdout-2026-12-11-b"]
  },
  "labels": [
    {
      "case_digest": "holdout-2026-12-11-a",
      "label": "accepted",
      "source": "runner",
      "observation_digest": "<sha256 of run_id/case/label>"
    }
  ],
  "accounting": { "charged": ["data", "indexes", "retry_state", "copies",
                              "compaction", "rebuild", "temporary_space",
                              "maintenance"] },
  "integrity": {
    "durability_profile": "fsync before acknowledgement",
    "read_verification": "full byte reread after copy; restore checksum pass",
    "backup_verified": true,
    "restore_verified": true,
    "artifact_digests": ["sha256:runner-artifact"]
  },
  "boundary": {
    "qualified_profile": "Linux test topology, sync-honoring filesystem",
    "separate_failure_classes": ["power-loss", "replica-loss"]
  },
  "coverage": {
    "freshness": "cold open plus sustained mixed load; declared before comparison",
    "coverage": "all retained namespaces and historical replay ranges"
  },
  "safety": [
    { "name": "durability", "passed": true }
  ]
}
```

The real record also includes the complete `verification` series, digest
inventory, metric units, bounds, costs and safety checks required by the
gate; this abridged example is only for orientation. The runner label
digest is produced by `qoredb_goals::runner_label`.

See [verification](verification.md) for the executed checks. The examples above
are not owner-reviewed evidence or qualification.

### Persistent local dashboard: `progress`

`check-store` can retain compact evidence across builds. When `--history DIR`
is present it records every completed run, passing or failed, after the report
is written. Read it back without running another build:

```sh
qoredb-goals progress --history DIR [--record REPORT] [--json]
```

`--record` appends one existing report and exits non-zero if it is unreadable;
repeating the same report bytes is a no-op. Without it, `progress` only reads.
One cooperating writer holds `DIR/.lock`; corrupt or unrelated data fails closed.

```
DIR/
  history.marker
  .lock
  entries/000001-<entry-sha256>.json
```

Each entry is compact JSON with `sequence`, the preceding entry digest,
the source report schema and
SHA-256, plan and binary SHA-256 and byte lengths, status and counts, one
`id`/`status` row per check, the plan's `coverage`, and observed cost inputs.
It carries no report text, check details, failure messages, plan text, absolute
paths or store contents. Source reports are bounded to 4 MiB; a history is
bounded to 4,096 entries, 1 MiB per entry and 16 MiB total.

One directory is bound to one plan digest and one check inventory that may only
grow (for example v23's 226 checks to v24's 231). Use a fresh directory under an
existing parent or a dedicated empty directory. A different plan is rejected, so
use another directory per organisation or workload. Entries are published with
`create_new` plus a no-replace hard link after `fsync`; an existing sequence or
report digest is never overwritten. Reading validates the marker, filenames,
contiguous sequence, digests, count arithmetic and inventory growth, and rejects
symlinks, unrelated directories, gaps, renames and repeated report digests.
Hashes detect accidental damage, not malicious replacement of the entire
chain or loss of its tail. Keep the original reports independently.

`progress` names the latest checks by goal and prints current versus previous
local coverage and failures per goal:

- `G01` maintenance, index, audit and partition checks; `observed.maintenance`
  retains the measured work of online catch-up and its eager control.
  `observed.partition` records sealing and resumption costs,
  `observed.tier` verified external placement and `observed.tier_read`
  frame coverage and actual bytes read. `observed.tier_cache` records
  the transient budget, savings, eviction, restart and damage probes.
  `observed.tier_mirror` records checked protection, repair cost,
  failure controls and the independent donor comparison.
  `observed.tier_pool` records placement, paired losses, rejected
  reads and recovery. `observed.tier_donors` records helper choices,
  carried loads and failover charges; `observed.compact` records
  matched sealing, recovery and saved frame bytes. `observed.tier_code`
  records the four-group placement, pair verification and repair charges.
  `observed.packing` records the matched lengths, dictionary charges,
  exact point spans and recovery checks. `observed.packing_plan` records
  reference selection and its storage bound. `observed.proofs` records
  separate and shared verification charges, rebind and damage checks.
  `observed.placement` records the object inventory, policy charges,
  inherited and resumed coverage, and degraded probes. `observed.window`,
  `observed.scrub` and `observed.extent` retain the verified placement,
  sweep and worker observations. `observed.reflink` adds clone capability,
  page charges, live verification and the damaged handback;
- `G02` ingest behaviour and local service admission, not sustained capacity;
- `G03` `txn.*` transaction decisions and retries;
- `G04` branch isolation and snapshot continuity as of v4, not reclamation;
- `G05` point reads;
- `G06` pinned cuts, history and `range.*` (14 checks in v6); the
  `observed.ranges` and timeline counters aggregate completed temporal
  probes, not their filters or payloads;
- `G07` search, including paired index-versus-scan checks;
- `G08` feed and `stream.*` checks;
- `G09` has no local cost gate; observed logical/file bytes and paired
  index-versus-scan decoded bytes are reported separately.

Untested (`unchecked`) checks are listed apart from failed checks, and checks
added by a newer report are listed apart from both. Missing checks indicate a
corrupt or reverted inventory. No percentage is printed and no sequence promotes
a build: a dashboard entry, its digests and the timeline are local regression
evidence only, not multi-PB, product, cost or performance qualification.

## 9. Honest limits and threat model

**Hashes are byte integrity, not trust.** `evidence_digest` and label digests bind
one serialized record to later verification of the same bytes. They are not
signatures. There is no key material, no signature verification, and no
cryptographic review. A party that can write both fields can produce a
self-consistent fabricated record. The framework's protection is structural:
role separation, complete declared evidence, refutation rules, archived
exposure, and the requirement that a model cannot write observation fields.

**Runner audit is declared.** `runner.audited` must be true, but the verifier
cannot prove the process that wrote the file. Production use should place the
runner behind an authenticated channel and have a human or independent process
review the generated evidence before seeding or promotion.

**Representativeness is declared.** `representative_reviewed` and `review_note`
record that a review happened. The framework cannot know whether the dataset
matches the owner's retained payload.

**Outcome and cost counts are runner declarations.** The gate checks internal
arithmetic (for example `independently_accepted <= accepted <= attempted`) and
label provenance for the holdout, but it cannot recount workload outcomes or
verify the cost invoice. A production runner must expose its counters and cost
ledger for independent audit.

**SLO bounds are declared evidence, not owner policy.** The baseline explicitly
says acceptable latency, recovery and cost limits are not yet established. The
gate therefore requires each bound to be explicit, pre-comparison in intent, and
met; it does not invent limits. The owner must supply and approve them.

**No multi-PB qualification.** Tests use declared counts and fixture
receipts without reading multiple PB. Do not claim the
product baseline from these tests. Do not point a synthetic runner at owner data.

**No scheduler.** Rounds run only when invoked. Nothing watches, retries or
promotes in the background. This is deliberate for auditability.

## 10. Extending to another domain

Supply two data objects and no engine changes:

1. A `GateSpec` with check IDs and `CheckRule`s for that domain.
2. A `PromotionPolicy` with the held-out metric, minimum gain, cost tolerance,
   evidence floor, runner/screen requirements and required safety checks.

Keep domain-specific facts in a separate module like `src/qoredb.rs`. Keep the
comparison path free of domain types. A month of domain SQL, storage formats or
model frameworks should never leak into the portable champion/challenger rules.
