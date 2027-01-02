# Seven parallel research tracks

These are independent questions, not seven databases or seven
allocations of the same capacity. Assess [G01–G09](contract.md#nine-goals)
together on one growing domain. Give the strongest control equal
placement, caches, readback and optimisations. Apply the [refine-or-pivot
rule](goal-framework.md#experiment-admission-refine-or-pivot).

The [four development disciplines](roadmap.md#development-tracks)
support all seven tracks. Track **R4**, for example, is distinct
from the earlier [R04 retrieval study](studies/retrieval-004.md).

Use [research memory](research-memory.md) before scheduling work.
For example, `cargo findings --track R2` shows the relevant decisions.
Search across tracks as well. Record an active plan before dispatch,
give each experiment its own files and let one integrator update the
campaign. Do not run competing measurements on the same hardware.
Readiness below describes what could start, not jobs already running.

Every track must answer [what happens after the next expansion](scale-model.md#keep-the-event-source).
R1 preserves order and identity across counter rollover; R2 bounds
addressing state; R3 adds and retires physical capacity; R4 keeps old
pins usable; R5 renews indexes while serving; R6 preserves consumer
positions; R7 initiates safe changes before reserve runs out. Account
for replacement costs once, including the cost of failed changes.

## R1 Transaction architecture

Goals: G02 G03 G08

[Catamaran](research/catamaran.md) moved durability from the
ordinary writer to two synchronously checked copies of the same
decision. The retained copy determines the outcome on interruption.
R1 must keep the speculative view private. R3 must account for
both growing indexes and delays installing acknowledged changes; R6
must distinguish an independently fresh selection from a consistent
but old prefix. A single stale bank recreated a valid older pair.

[Convoy](research/convoy.md) keeps one order without serializing
the indexed guard reads. The reducer needs conflicts conditional
on earlier **accepted** writes, not independently computed local
verdicts. Keep the scalar oracle, four workload shapes and real
source-loss checks. Even free resolution could not clear the
queue in any four-worker trial. R3 must price the durable source
and independently selected recovery state together. R6 must
recover non-writes and consumer tokens as well as the ordered
business feed. Local parallel reads are not distributed storage.

[Keel](keel-engine.md) is the first executable integration point across R1,
R2, R3, R4 and R6. Keep its [ordinary-store comparison and process
loss controls](research/keel-replay.md) when changing any one of
those layers. Its local lock is not consensus. R5 and R7 remain
unimplemented in Keel; neither may rely on changing the transaction
cut, bypassing a guard or treating an uncovered path as absent.

[Weft](research/weft.md) shares syncs for changed pages without
introducing a catalog checkpoint replay. Keep the compact loose
layout as its paired control. One sync per touched extent is not
one sync per transaction, and the inactive bank cannot replace a
missing selected page.

[Darn](research/darn.md) skipped unchanged bytes in the inactive
bank while verifying the complete page. The change map is advisory.
R1 and R3 should keep [the 4 KiB counterexample](research/darn-cost.md):
fewer submitted bytes can require more transfers. If paths share
a transfer, R2 must still locate individual pages and R6 must not
pin old physical groups for a lagging logical cursor. Charge both
corrective work after an abandoned switch and reclamation.

[Tuck](research/tuck.md) provides a safe reuse rule for ancestors
in the model, not for unrelated pages. Keep its dispersed-update
case: even perfect host selection misses the 4 KiB planning budget
on leaves alone. R1 and R2 need a smaller unit of checked change;
R3 and R6 must price the old input, survivor and retirement together.
R7 should not train another host selector for this action set.

[Pleat](research/pleat.md) made one dependency sufficient for page
reconstruction. Its two one-sided input bounds rule out optimizing
only index reads or only payload and control reads under that rule.
R1 should identify the exact predecessor facts needed by guards;
R2 and R4 must show how to reach those facts at the right branch
cut. R3 and R6 still owe the cost of keeping them current and
retiring obsolete bases.

[Clasp](research/clasp.md) separated the information needed by
the guard from evidence that the old pack is still readable.
Keep the two-copy loss and off-by-one charge cases. R1 must
preserve refusals and causal grouping; R2, R3 and R6 must cost
the actual decision granularity, placement, full checks and
replacement. A cached receipt alone cannot discharge those duties.

[Skein](research/skein.md) found that smaller packs can change
refusal under neighbour loss, and a verified read can go stale
inside a call. Keep that distinction when R2 prices direct
position access and R6 checks movement and retirement. Do not
credit R7 with batching requests that needed the earlier ACK.

[Eyelet](research/eyelet.md) kept the complete pack read but
skipped a damaged order leaf. Keep its compact **paid** control,
not the shortcut. R2 and R3 should count the mandatory proof bytes
for each changed reference. R6 must preserve access after moves and
exception rollover.

[Twill](research/twill.md) counted the edits and cold reconstruction.
Even the best one-base schedule missed with all recipe tags free.
R7 should retain the solver as a control and reject training on
that menu. R1, R2 and R3 must price fresh predecessor checks and
index changes together, without counting a prior successful check
as proof of present availability. R6 should carry one reachable
state across boundaries: independently minimizing the two intervals
underpriced the best actual recipe by 82,059 B.

**Question.** Can one durable transaction/order architecture deliver strict serializability, interactive read/write and read-only transactions, atomic recovery and transaction-aware replay without serialising all ingestion?

**Prior findings and closed paths.** Keep [Guarded decisions and the missing dependency regression](campaign.md#evidence-from-earlier-approaches); reject the verdict tree, post-choice protection tuning, queue/codec/encoder tuning and predictors over the exhausted menus in [D075](research/obligations-075.md)–[D077](research/protection-077.md). D078's [interval replay](research/intervals-078.md) is synthetic measurement evidence, not a live service. Stop tuning a configuration on an unfunded dependency.

**Changed assumption.** Logical order need not equal one physical execution path. [Striped votes](research/stripes.md) gave the joined control the same lane benefit; per-stripe majorities alone failed. Require a different serial dependency, including refusal, retry, authority change and minority loss. Charge protected service, application, replay and recovery.

**First discriminating test and prediction.** On a small exact history, challenge a cross-application phantom, absence/uniqueness predicate, changed parent, lost ACK, revoked right and pinned old reader. Prediction: a viable design removes a measurable serialized step while every surviving set recovers the exact decision, contents and applied cut; a cheaper-looking design fails at the first missing dependency or unpaid turn. Keep the [eight-position takeover bound](research/origin-015.md).

**Stop / reopen.** Stop on a stale positive/negative, changed answer, unpaid work, ninth recovery position or no credible path through the matched joint service. Reopen only for a changed dependency, service or failure assumption.

**Handoff and boundary.** R1 owns semantic order, visibility, atomic outcome and ACK correctness. **Boundary with R3:** R1 states the required durable decision; R3 proves physical completion, media amplification and failure survival. Neither may weaken the other or count a media acknowledgement as a durable decision. Handoff also to R2 for exact retries, R4 for snapshots/branches and R6 for transaction-aware positions.

**Readiness.** Local models and small exhaustive checks are ready. Physical service and multi-host admission are externally blocked on matched hardware, failure-domain inventory and test authorisation.

## R2 Historical addressing

Goals: G01 G03 G05

**Question.** Can the retained history maintain an exact *set of possible locations* for each opaque request and outcome, with checked coverage and real negatives, instead of searching every immutable run or rebuilding directories?

**Prior findings and closed paths.** Keep [Folio's separate failure exposure](research/folio.md), [the independent custody control](research/triad.md), [first-change routing](research/freeze.md) and [resident history](research/resident-history.md). Stop whole-run receipt compaction (111.97 vs 105.18 MB/s margin at 2 PB), universal small grants, mutable head cells, fixed crossed placement and four complete directories at the tested prices.

**Changed assumption.** [Run labels](research/run-labels.md) could not afford a daily map. [Key splits](research/keyspace.md) scattered writes. [Detached membership](research/slot.md) avoided outcome reads on negatives. [Batching](research/shoal.md) trades short labels against filling pages. [Temporary placement](research/ferry.md) allows the [required rewrites](research/youngest.md). [Bobbin](research/bobbin.md) removed the [global proof](research/prefix-route.md). [Mixed sectors](research/inlay.md) saved sparse outputs but [fuller owners](research/crowding.md) lost that advantage. [Causal hints](research/rivet.md) preserved [both lookup directions](research/tandem.md) through moves, but [saturated alternatives](research/ballast.md) forced isolated writes.

[Moving cuts](research/shuttle.md) keep changes local. [Pitch](research/pitch.md) bounds the movement; [Cleft](research/cleft.md) bounds the resident route. [Clamp](research/clamp.md) requires both to fit the same input. [Spool](research/spool.md) supplied four name bytes from the route but [Fret](research/fret.md) exposed fragmentation and cut information. [Tenon](research/tenon.md) promoted the boundary but [Lintel](research/lintel.md) exposed the cost of its position. Keep paid position retrieval as a control when testing shared publications.

[Needle](research/needle.md) got one warm page check by diverting a proven miss into a shared packet. [Twine](research/twine.md) caught a 128-edge path using only two coordinates. Keep older edges first. Test bounded replacement of routing evidence without assuming free old inputs or a completely stationary membership index.

**First discriminating test and prediction.** Challenge mixed branch IDs, non-writes at identical feed heads, stale/missing routing bits, revocation, retroactive updates, a deleted winner, a late arbitrary key and one older unresolved position while losing a serving home and a storage role. Prediction: the route includes every member. Report absence only with complete checked coverage and a real negative at every candidate; otherwise refuse. A false negative, hidden rebuild or extra lookup that consumes the remaining joint margin refutes the route.

**Stop / reopen.** Stop on a false negative, hidden full directory, unbounded rebuilding/maintenance, missing authorisation/proof or no paid joint margin. Reopen only for a changed storage/failure or selection assumption with new evidence, not another codec or route-bit search.

**Handoff and boundary.** R2 owns request/receipt/outcome location and evaluated coverage. **Boundary with R4:** R2 returns candidate locations and coverage evidence, never a winning version or absence of a key version; R4 owns deep-key chains, branch pins, temporal visibility and exact point/range absence. No route bit may certify visibility, deletion or absence, and R4 cannot assume a resident directory. Handoff to R1 retries, R5 postings and R6 durable positions.

**Readiness.** Model and local exact checks are ready. Scale, independent inventory and physical loss evidence are externally blocked on the matched hardware panel and authorised history; no deployment is assumed.

## R3 Storage and hardware

Goals: G01 G02 G09

**Question.** What independently inventoried protected-service configuration survives real power loss, movement, repair and sustained load at a defensible whole-system cost?

**Storage targets.** Evaluate the [AWS and local profiles](scale-model.md#storage-profiles) separately. Keep one logical event source and the same durability contract across tiers.

[Apron](research/apron-tiers.md) separates required operations, byte rates, cache refill and capacity overlap. A [finite waiting budget](research/rake.md) limits coalescing. A complete configuration must cover those duties together; tier labels and illustrative rates are not physical evidence.

[Selvedge](research/selvedge-tiers.md) charges a shared sequential journal and a full route refill. Distinguish the price of retaining seals from obtaining the right one during a lookup. Neither the journal nor the cache can stand in for the original durable decision.

**Prior findings and closed paths.** Keep [D077's matched panel requirement](research/protection-077.md): the common 16 µs startup failed 96/96 profiles and even free byte transfer left 8,669 ns; keep the [indexed append](research/resident-history.md) and [D075](research/obligations-075.md)–[D076](research/choice-076.md) controls. Closed: synthetic service curves, queue-size or codec tuning, inferred independence, colocated replicas as sites, pooled transfer rounding and splicing setups or percentiles.

**Changed assumption.** [Spoke](research/spoke.md) trades rare degraded hits against repair and audit traffic. [Linked reads](research/dogleg.md) can share failure exposure while [aligned slot costs](research/line-share.md) depend on the real independent update unit. [Ballast](research/ballast.md) excluded even two public choices with whole-sector writes. [Thimble](research/thimble.md) shows what changes if 8 B updates and independent lane reads are available. A complete frozen configuration with independent inventory, placement, fencing and failure groups must cover all duties. Do not infer that service from a logical line size.

[Heddle](research/heddle.md) shows how sharing lines trades off against scan bytes. [Notch](research/notch.md) prices actual slot visits. [Welt](research/welt.md) still excludes separate cut renewal under the uniform isolated rule. Require measured evidence before crediting different protection or transfer dependencies.

**First discriminating test and prediction.** Freeze hardware, firmware, durable command semantics, routing, placement, fencing, retention and budget. First run the direct indexed path on that exact configuration with 30,720 B predecessor installs, 24,576/28,672 B votes and 2,048 B terminal proofs at actual offered load; include scalar/pending callers, refusals and unfinished work. Prediction: the reconstructed complete intervals fit the declared envelope only if every duty is paid; otherwise the measurement names the missing physical input. Before trusting timing, prove protected coverage after real loss, interrupted transfer, restart, authority change and leader loss.

**Stop / reopen.** Without the matched configuration and permission, remain blocked. Stop on lost coverage, hidden copy, wrong failure independence, ninth recovery position, uncharged reserve or no joint economic margin. Reopen only for a changed device/service/failure dependency, not a longer queue.

**Handoff and boundary.** R3 owns physical media, protection, survival, replacement and energy/cost evidence. **Boundary with R1:** R3 tests physical completion of R1's declared durable boundary; it cannot redefine order, visibility, ACK semantics or atomic outcome, and R1 cannot assume a free force or protected step. Handoff to R2 location/coverage, R4 retention, R6 lifecycle and R7 safe physical actions.

**Readiness.** Compare new physical dependencies and inventory requirements now. Measurement needs an authorised configuration, firmware and hardware inventory, approved fault and load tests, and placement/failure mapping. No hardware trial is approved by this plan.

## R4 Temporal querying and branches

Goals: G04 G05 G06

**Question.** Can indexed temporal points, bounded incremental ranges and writable branches preserve pinned history, private divergence, exact absence and safe reclamation through relocation, schema/index change and late events?

**Prior findings and closed paths.** Keep [D054's exact prefix and bounded dictionaries](research/column-order.md), [local fencing](research/fence-order.md) and the [query semantics](query-semantics.md#8-retention-erasure-and-security). No 4 KiB case fit the D054 2 PB screen. Do not assume free per-request fencing walks, a second cold scan or whole-chain recheck. Event time, recorded time and source visibility stay distinct.

**Changed assumption.** [One-page selection on both axes](research/page-colours.md) needs more information as histories deepen. A [separate navigation sector](research/clock-page.md) failed once its audit was paid. Require a different projection, shared verified work or an independently justified change of service. Charge both sparse orders, fallback, deletion and movement.

**First discriminating test and prediction.** Fork deep divergent branches; hold an old pin across a late event, deletion, tie, move and index replacement; run point/absence and incremental range pages with a missing/absent negative control. Prediction: every answer and absence matches the oracle, pages are bounded and resume exactly, and private deletes stay isolated; a changed history, unbounded chain walk or gap read as absence refutes it.

**Stop / reopen.** Stop on stale-current output, resurrection/absence from unchecked coverage, unbounded chain or page work, lost sibling isolation, unsafe reclamation or uncharged renewal. Reopen only for a changed time, coverage or workload assumption with paid headroom and new cases.

**Handoff and boundary.** R4 owns version/key/branch/time resolution, exact point/range/absence and reclamation rules. **Boundary with R2:** R4 consumes R2 candidate locations and checked coverage as evidence, resolves deep keys and visibility itself, and returns exact negatives/versions to R2's route only through checked semantics. Handoff to R1 snapshots/visibility, R3 retained custody, R5 branch-visible search and R6 deletion/retention.

**Readiness.** Small exact local checks and negative controls are ready; representative wide-time/deep-key workloads and physical scale are externally blocked on authorised data and the matched service.

## R5 Search and continuous indexing

Goals: G02 G07

**Question.** Can ranked full-text search provide exact branch-visible answers and explicit coverage under live writes, backfill, updates and deletion without a quiet instant or hidden scan?

**Prior findings and closed paths.** Keep prebuilding as the control for new stores and [bounded refresh](research/handoff-live.md) as a test-only result; closed: online policies that missed coverage at both rates ([backfill](research/backfill.md)), chasing the head ([reuse](research/handoff-reuse.md)), re-analysis under the writer ([handoff-cost](research/handoff-cost.md)), D070's frontier and [D071](research/native-071.md)'s synthetic filter schedule.

**Changed assumption.** The [checked join](research/rank-bridge.md) rebuilt the suffix. [Score groups](research/score-bands.md) avoided that whole rebuild but rewrote every member of each changed class. Require smaller updates, bounded verification on restart and exact handling of many classes and denied tails.

**First discriminating test and prediction.** Extend a dense suffix repeatedly while suppressing prefix hits and changing unrelated corpus statistics. Keep the previous counterexamples and old pins. Prediction: exact global order, ties and paging agree after reopen without recurring full-suffix reconstruction or silently serving an older cut.

**Stop / reopen.** Stop on disagreement, hidden scan, lost ACK, served gap, unbounded backlog or unbounded construction/recovery cost. Reopen only for a changed read-path architecture or workload with enough headroom to pay selection, transition and fallback; do not retrain on exposed cases.

**Handoff and boundary.** R5 owns ranked text, corpus statistics, coverage and freshness; it consumes R1 transaction visibility, R4 branch/time/deletion semantics and R2/R6 location/position evidence. It may not treat a gap as covered or let a model decide truth or visibility. Handoff to R7 for safe physical actions and to VF for independent reranking.

**Readiness.** Local read-path models and exact small tests are ready. The production implementation, representative scale and online availability claim are blocked on the matched service, owner decision and production evidence.

## R6 Streaming and lifecycle

Goals: G01 G04 G08

**Ordinary-store recovery.** [Stillwater](research/stillwater.md)
kept the selected delivery and its exact token while the writer
advanced. [Towline](research/towline.md) showed that even a complete
event feed cannot recover all subsequent retry outcomes. R1 must
bind the image and subsequent decisions to one authority. R3 must
budget the database pages held while copying,
staging and a separately recoverable copy. R6 must reconcile consumer
progress without assuming that a checkpoint is a business event or
that restoring a token repeats a downstream effect safely.

[Breakwater](research/breakwater.md) checked all restored payloads
at 100 GB but retained a growing mutable catalog and an eight-frame
tail. [Lifeline](research/lifeline.md) recovered newer outcomes on
a separate small fixture, at the cost of blocking replies on the
first image. Do not splice these into an online service claim. R1
and R6 need an independently protected prior cut through every
rollover. R3 should separate live growth, pinned pages and staging
from the restored copy on the actual volumes.

[Mooring](research/mooring.md) kept archive debt low but missed
295 scheduled replies at the deadline. Measure the caller queue
and the archive queue separately. [Watchpost](research/watchpost.md)
showed why a valid older backup and its own valid tip cannot prove
freshness. Keep the latest independent selection in the failure
model and count its publication work on the same critical path.

[Capstan](research/capstan.md) lowered publication wait in both
orders but did not repeat its passing window. R3 must account for
both source and transfer service, including completion of the copy;
R1 must preserve the same commit and acknowledgement boundary.
R6 should retain [Jetty's interruption](research/jetty.md) with
the earlier base, outstanding records and latest selection still
required. A partial receiver is not a replacement for any of them.

[Sluice](research/sluice.md) met both deadlines twice with paced
restores, but foreground arrivals covered only the start of transfer.
[Quay](research/quay.md) separated readable bytes from the selected
reply after publisher exit. [Fairway](research/fairway.md) paid
for that step throughout a full copy and one layered replacement.
All six restored. Neither paced arm met the caller limit, despite
at most three unmerged records. R1 and R3 must change the combined
publication cost, not just transfer scheduling. [Lockgate](research/lockgate.md)
checked eleven interrupted selections between complete packages
with an old reader pinned. R6 still needs repeated layer retirement
and selection that survives the same failures as the backup.

[Basin](research/basin.md) carried every outstanding image in
the selected file. Across ten process exits no partial pair
became authoritative. The two paced paired runs still exceeded
the caller limit even with only four and five unmerged records.
R1 and R3 must account for source stalls during transfer, not
just total syncs. R6 must preserve the exact selected suffix and
consumer cuts even when a pair is only partly folded.

[Crosswind](research/crosswind.md) found source stalls during
receiver sync with and without an extra writer process. The worst
loaded call happened outside that interval. R3 needs both observed
host conditions; R1 must cover stalls before the selected record
exists. Keep the original deadlines and [review historical timing
assumptions](research/host-retrospective.md) before choosing controls.

[Lookout](research/lookout.md) compared the two live audit
placements on eight 100 GB cells, starting below the measured
contention thresholds. Separate kept up with acknowledged work
but could not verify as-yet-uncommitted transactions. R6 must
report both gaps and age. R3 must charge the interim syncs as
well as the final one: the common copy missed its deadline in
every cell. No change of default or field claim.

[Outrigger](research/outrigger.md) bounded receiver progress with
one outstanding sync. The copy finished on time in all four
Overlap arms. Three still exceeded the caller limit without a
128 ms reply gap. R1 must account for consecutive groups at
original due times. R3 must retain the deadline, bounded lead,
join and final sync. R6 must verify the actual selected history,
not count a worker completion as a protected reply.

**Question.** Can durable replay and live streaming preserve whole transactions, stable identities/positions, backpressure and recovery across replacement, retention, erasure and lagging independent consumers?

**Prior findings and closed paths.** Keep [selective delivery](research/delivery.md), the mixed-prefix and pre-admission controls; closed: claiming a smaller grant solves recovery, counting a live return as durable, promising future installation, shrinking the eight-position group without repricing, and reclaiming before live custody ends. D058–D061 lifecycle controls remain prior evidence, not permission for new deletion.

**Changed assumption.** [Logical cursor rollover](research/rollover.md) survived growth. [Page-specific borrows](research/path-lease.md) bounded retained old paths but paid for full state saves and required explicit release. [Rivet](research/rivet.md) preserved the early answer through moves via one ordinal correction, but [dispersed corrections](research/vise.md) can hit billions of sectors. Require a recoverable, bounded journal, failed-reader fencing and enough temporary space for the next increase in height.

[Loom](research/loom.md) separates a cold publication from a transaction and bounds how often either local publication or full retirement must occur. Keep its shared age limit and weekly drains. An optimal boundary schedule does not guarantee the intermediate deadlines.

**First discriminating test and prediction.** Carry a lagging consumer through a fork, multi-unit transaction, correction, deletion, split, move, index replacement, format upgrade, lost ACK, repair and restore. Prediction: the consumer can reconcile every whole transaction in order with stable identities, including redelivery of unacknowledged work. A replay gap, resurrected deleted body or unbounded retention debt refutes it.

**Stop / reopen.** Stop on missing or duplicated logical transactions, position change under movement, resurrection/false absence, premature reclamation, unbounded lag/debt or ninth recovery position. Reopen only for a changed retention, placement or lifecycle assumption with funded repair and erasure.

**Handoff and boundary.** R6 owns stream identity, ordering at the consumer, backpressure and lifecycle/reclamation evidence. It consumes R1 atomic transactions, R2 located retries, R4 branch/pin/deletion semantics and R3 physical survival; R6 cannot weaken deletion policy or authorise reclamation. Handoff to R5 for index/search freshness and R7 for safe lifecycle scheduling.

**Readiness.** Local models, bounded replay and small lifecycle controls are ready. Real replacement/failure, multi-host scale and erasure qualification are externally blocked on hardware, authorised data and owner approval.

## R7 Autonomous optimisation and AI

Goals: G01 G09

**Question.** Can learned proposals or runtime physical actions reduce total system cost against deterministic rules, with paid inference/telemetry, safe execution, fallback and no authority over truth, visibility, durability or deletion?

**Prior findings and closed paths.** Keep deterministic storage rules, the [opt-in compression predictor](storage-policy.md) control and ML1–ML3; closed: training selectors where even perfect/free choice added no joint margin (D055–D073), training on exhausted grammars or exposed holdouts, and advisory-only or manual execution failing G09. D074's neural generator found four non-control structures versus ten from the constructive heuristic; no ranking transfers.

**Changed assumption.** [Predicting page boundaries](research/keyspace.md#can-foresight-rescue-sorted-packing) and [mixed line packing](research/line-share.md) did not fund renewal. [Fullest first](research/thinnest.md) is worst-case optimal in the single-home online game. Even free hindsight leaves a [closing-week gap](research/landing.md) and cannot pay [whole-region reads](research/toll.md) on all inputs. A [two-endpoint predictor](research/vise.md) cannot guarantee stable choices even for feasible growth. Require a changed action or justified demand model. The [retry-sensitive placement reversal](research/slot.md#a-different-update-unit) does not itself fund moving old data. Charge cache refills, inference, training, telemetry, migration, failed changes, rollback and fallback.

**First discriminating test and prediction.** Run the ML1 upper-bound screen on a fresh workload: compare learned action with the strongest rule at identical permissions and profile the tolerable miss rate. If headroom exists, version action/features/model/exposure, test disjoint fresh evaluation, drift, out-of-distribution and correlated mistakes (ML2), then exercise invalid artifacts, unsafe proposals, rollback and recovery (ML3). Prediction: net cost per independently accepted outcome falls with no guarantee or safety regression; otherwise the rule stays. Do not train when the upper bound cannot pay.

**Stop / reopen.** Stop on no headroom, no transfer/fresh holdout, unsafe or irreversible action, failed rollback, cost increase, trust-boundary/privacy violation or advice-only result. Reopen only after a changed action, features, workload or physical envelope supplies paid headroom; models initiate physical work and deterministic checks retain authority.

**Handoff and boundary.** R7 owns learned proposal/action policy, cost/benefit and safe execution evidence; it consumes R1/R4/R5/R6 correctness invariants and R3's matched physical service. It cannot waive branch pins, authority fences, eligibility/coverage, erasure or reserve, and no model certifies absence.

**Readiness.** Upper-bound screens on existing evidence are ready; runtime ML execution and learned-policy admission are blocked on matched service, representative workloads, owner-approved permissions and headroom.

**Recombination, cost and recording.** Parallel results recombine at **one shared acceptance ledger and evidence workload**, not nine independent benchmarks: one growing domain history, one frozen verification fixture and one joint G01–G09 exercise on the same subject. R1 supplies the transaction cut/visibility boundary; R2 supplies checked location and retry coverage; R3 supplies physical completion and failure evidence; R4 supplies version/branch/time semantics; R5 supplies ranked search coverage; R6 supplies stream identities/replay/lifecycle; R7 supplies safe physical action and net cost. Interfaces and counterexamples are recorded once, and the [verification framework](roadmap.md#2-verification-framework) and [research intelligence](roadmap.md#3-research-intelligence) disciplines check them independently.

**Cost and exposure.** Charge construction, publication, exposure, readback, verification, fallback, recovery, migration, telemetry/model cost, reserve and displaced work. A shared operation pays for two obligations only when the same verified bytes at the right time satisfy both. No track may relax a gate, claim production release or authorise deployment.
