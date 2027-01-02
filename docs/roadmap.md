# QoreDB Labs master roadmap

**Reviewed 2027-01-02 · Mirrored decision writes, shared-host 100 GB recovery and P002 · no production release approved**

Build the indefinite authoritative history of **one whole domain**. Retain at
least **2 decimal PB (2,000,000,000,000,000 bytes)** of representative logical
application payload and keep growing while all [nine goals](contract.md#nine-goals)
hold together. Count each retained version once, not replicas, indexes,
backups, repeated branch ancestry or unrelated organisations.
The target is [one event source without a preset lifetime capacity](scale-model.md#keep-the-event-source).
Show how to add capacity and renew hardware and formats without a
mandatory application migration. Larger examples are not upper limits.

This is the plan across tracks. Start in Labs with the [campaign](campaign.md)
for the current experiment and stopping rule. Use [Choosing work](handoff.md#choosing-work)
to decide whether a production task can run alongside it. The [contract](contract.md) and
[query semantics](query-semantics.md) define what must stay true. The
[architecture record](architecture.md) explains decisions, the
[architecture references](architecture-references.md) keep alternatives
visible, and the [verification record](verification.md) holds results,
including failures.
If they disagree, check the evidence and correct this page, not the gate.

[Releases](#production-release-line) · [Current decisions](#current-decisions) · [Phases A–G](#delivery-phases) ·
[Seven research tracks](research-tracks.md) · [Supporting disciplines](#development-tracks) · [Goals and gaps](#goal-by-goal-evidence) ·
[Qualification](#qualification) · [Updating the plan](#keeping-the-roadmap-current)

## Production release line

**Shared machines are a normal operating condition.** For every new
performance, capacity or timed recovery claim require the [matched
host comparison](shared-host.md). Production's [OPS-009](handoff.md#ops-009-performance-on-a-shared-machine)
requires it in six proposed cases. Measure pressure in both conditions,
verify the concurrent work and assess each set of deadlines separately.
An idle-only benchmark cannot establish fit for the intended machine.

QoreDB Labs delivers [tested source references](source-registry.md).
The separate `qoredb` project owns the [single-node release](production-releases.md)
for a few terabytes. The research programme still targets the joint
multi-PB contract. These decisions share code and verification work,
but not qualification receipts. A source proposal is not a release.

| Milestone | Evidence and exit condition |
|---|---|
| **P001 · Stage a private candidate** | One locked ordinary Linux package, its revision and digest, both regression reports and reproducible paired comparisons. The first generated backup drill retained 1,027,276,800 B and restored the exact feed. It establishes the process, not TB capacity. |
| **Labs handoff · Registered** | [P001 source pin](../registry/00000001.json) resolves locally. A clean checkout reproduced the binary digest; the new review packet contains only evidence. Production owns the build recipe and an independent per-installation history. Labs reads regression case IDs and reproduces them without importing private logs. |
| **Paired operation** | `../qoredb` selects P001 independently. Run [the two-project check](handoff.md) before changes and at handoff. Track new releases, owner requirements, incompatibilities and recovery incidents without automatic source adoption or automatic release approval. |
| **P002 · Qualify the intended installation** | Freeze the actual size (provisionally 3 TB), representative read-only source, storage and access boundaries, limits and six suite inventories. Import in increasing steps, independently reconcile, run at least 24 hours under mixed load, then restore and audit the complete target. Measure RSS, downtime, latency tails and peak space. No extrapolation. |
| **P003 · Controlled release** | In `qoredb`, verify the exact candidate and field pins, review upgrade, rollback, security, durability and incident readiness, obtain explicit owner authorization and retain signed release records. Start with a shadow exercise. Only one active writer. |
| **Each subsequent release** | Keep the last approved binary and verified backup, compare with the previous release, retest compatibility on a copy and turn actual incidents into regression cases. New bytes, scope or limits need new evidence. |

**P002.2 mixed workload.** Production's `../qoredb/qualification/mixed.md`
at `11839e8215b30cf208e2b6c04e8bb654245870f8` reports a restored 100 GB
generated history and an indexing pause. This raises two [distinct questions](handoff.md#choosing-work):
how to operate the pinned store and how to improve online catch-up.
It does not qualify an installation or change the multi-PB decision.

**Index policy.** Production's follow-up compared two separate 10 GB
stores. Prebuilding saved 78% of the time to a searchable head on this
generated input. On [populated stores](research/backfill.md), both
online policies missed the full-service test in both orders at both
rates. A [test-only last-batch refresh](research/handoff-live.md)
then closed the gap under live 600/s arrivals in four paired trials,
but did not eliminate initial search refusals. **Pivot:** in the
[dense-document challenge](research/handoff-cost.md), one excess decoded
byte left refresh paying for 4 MiB twice with no extra coverage.
Scheduled p99 rose 66.41 ms against a 10 ms allowance.
[Preparing only the new work](research/handoff-reuse.md) met both
paired writer checks, but the exact-fit turn covered position 3 at a
locked head of 65. A [fixed boundary](campaign.md#production-feedback-new-stores-versus-existing-history)
remains a read-path alternative, not an answer to cross-application
transactions. Keep the production pin and scale decision unchanged.

**P002.2 service rehearsal, 2026-12-29.** Production commit
`1ed8b08e30009a0595ab75ad5add08d45817dced` adds private installation,
supervision, health alerts and offline checkpoints. Labs reviewed the
[OPS-001 service dependency](handoff.md#ops-001-private-service-compatibility).
Two generated histories each restored 10 GB but their physical backup
sizes differed by about 80×. Do not add histories or project either
compression ratio to 3 TB. Site alert delivery, independent field runs
and failure-boundary evidence remain open.

**P002 assessment, 2026-12-29.** Production commit
`8ac673804bcbb1b737f7413f1399dade195e5e8a` adds a read-only `readiness`
command and a proposed 20-case inventory in `../qoredb/ROADMAP.md` and
`../qoredb/requirements/p002-cases.json`. Labs checked all 18 shared
files at the committed revision: only the CLI entry point changed.
The planning report adds no release authority and changes no pins or
field gates. Its case inventory is not field evidence.

**P002 compatibility, 2026-12-31.** [OPS-005](handoff.md#ops-005-no-planned-writer-shutdown-for-backup)
accepts one trusted Linux user but requires backup without a planned
writer shutdown. P001 does not meet that requirement. Labs tested
[a single live snapshot](research/stillwater.md) and [replay after
an older image](research/towline.md) separately. The requirement
includes continued safe service, not just eventual replay.

**Scale priority.** Start meaningful screens at **100 GB** and
design for **1–10 TB**. Smaller fixtures can falsify correctness,
not demonstrate capacity. Count retained main-history payload,
not the source export or a sum of separate histories. Production's
[planning command](handoff.md#ops-006-capacity-planning-is-not-a-run)
prices the supplied volumes, not the capability of the current
runner. The 3 TB candidate target, independent field gates and
longer-term multi-PB campaign are unchanged.

**First 100 GB Labs backup comparison.** [Breakwater](research/breakwater.md)
verified both images and audited one full restore including growth.
It did not maintain an offered write load. [Lifeline](research/lifeline.md)
made post-cut recovery explicit but withheld replies on the first
image. Progress to larger backup exercises needs bounded catch-up
and verification while an older generation remains protected.

**Under load.** [Mooring](research/mooring.md) recovered all
acknowledged changes on a separate 100 GB history but missed the
offered schedule. [Watchpost](research/watchpost.md) separates
event coverage from current selection. [Jetty](research/jetty.md)
recovered after losing both source and incomplete receiver on a
small fixture; an earlier intact package was still required.
[Capstan](research/capstan.md) recovered in all four protected arms
but met the workload deadline in only one. [Sluice](research/sluice.md)
met both deadlines in two short paced arms. [Fairway](research/fairway.md)
kept arrivals active for the full copy and paid for selection before
each reply. All six recovered; neither paced arm met the caller
limit. [Lockgate](research/lockgate.md) recovered across eleven
publisher exits with a reader pin and a surviving selector. Keep
the 100 GB controls. [Basin](research/basin.md) removed both
separate slot writes by carrying the outstanding changes in the
selection. [Crosswind](research/crosswind.md) repeated that paired
path with and without an independent writer process. All eight
recovered, but the four concurrent copies missed the caller limit.
[Lookout](research/lookout.md) retested the separate audit worker
in both host conditions. It kept acknowledged work current, not
all scheduled work. No verified latency advantage. The common
receiver missed 60 s in all eight trials. [Outrigger](research/outrigger.md)
kept the final sync and bounded unconfirmed writes. Overlapping
one sync with copying met 60 s in four of four arms, but no arm
met all reserve conditions. [Convoy](research/convoy.md) put four
logical key ranges through one grouped commit and checked restore.
All eight arms recovered. Faster independent guard reads did not
establish higher protected throughput. [Catamaran](research/catamaran.md)
replaced serial source and recovery writes with two copies of one
decision. It cut active service in every raw pair but moved work
into two applied indexes. No Twin arm met the caller limit. Keep
the four workload shapes and verify the cost of protecting and
renewing the entire history, not just the foreground log.

**Large-run verification.** Production's [receipt stream validator](handoff.md#ops-007-validating-large-receipt-streams)
and [combined statistics check](handoff.md#ops-008-checking-receipt-and-latency-statistics-together)
verified the 10 TB schedule's 200 million synthetic receipts and
its seven latency streams, not 10 TB of database history. The
[existing verification and restore commands](handoff.md#streaming-the-existing-mixed-evidence)
also stream receipts, latency arrays and telemetry under their
original limits. The telemetry reader holds a complete row, not
the entire trace. The [collector](handoff.md#streaming-the-collectors-final-writes-and-reads)
also streams latency output and rereads the three files for their
pins. In-memory collection, the retained order, feed oracle and
outcome checks still need whole-run resource bounds before a larger
mixed schedule. Do not just raise the cycle limit.

The [first run](verification.md#single-node-release-rehearsal--2026-12-21)
is blocked on full-size evidence and operating requirements, not on
choosing a distributed protocol. Do not spend the release budget on a
multi-PB design change unless it fixes a demonstrated release constraint.

## Current decisions

**Core milestone:** demonstrate [scalable transactional event sourcing](campaign.md#scalable-transactional-event-sourcing)
on one growing domain. Evaluate durable ingest and strict transactions
while serving branches, temporal points and ranges, ranked search and
streams through maintenance and recovery. Include autonomous operation
and whole-system cost. Interfaces sit above this core. The
[shared sale](session.md) tests local behaviour, not the milestone.

**No measured path meets the joint target.** The
[physical comparison](research/protection-077.md) found no matched
configuration demonstrating the complete durable service. Even the
direct append with free byte transfer allows only 8,669 ns of common
startup. A queue cannot turn physical backlog into free service.

| Decision | Evidence we have | What would change the decision |
|---|---|---|
| Stop tuning one-base renewal schedules | [Twill](research/twill.md) needed 36.98 MB per 771 dispersed decisions against 34.25 MB with foresight and discounted pack reads. Free tags still left 36.28 MB. | Change the cost of checked data. Pay for fresh predecessor reads and cold reconstruction together through repeated replacement. |
| Keep compact order entries as the paid control | [Eyelet](research/eyelet.md) reduced file traffic but the shortcut missed order damage. Only the compact control fit with free recipes and ideal renewals. | Match refusals on damage and movement without adding more work to each version than the lookup saved. |
| Keep the existing whole-pack failure boundary | [Skein](research/skein.md) charged actual read sharing. Every ideal renewal keeping its JSON order leaves missed. Splits changed refusal; grouping across ACKs was unavailable. | Lower the lookup cost without weakening whole-pack checks or observing future requests. |
| Keep the complete predecessor check | [Clasp](research/clasp.md) avoided pack reads on intact stores but could not distinguish loss of both copies. Even ideal renewal plus distinct complete pack checks missed on the stamped layout. | Preserve fresh access to required history, not just a previously verified digest. |
| Price validation and publication together | [Pleat](research/pleat.md) cut encoded output but even the optimistic renewal bound missed with either class of reads alone free. | Require changes to both classes of work or a paid route to verified reuse. |
| Keep whole images as a control | [Tuck](research/tuck.md) shared ancestor verification and kept survivors readable, but dispersed updates exceeded the planning allowance on leaf transfers alone. | Keep cold access and recovery bounded while retiring prior versions. Charge the shared change, old input, proof and next rebuild on the same dispersed history. |
| Keep sparse index writes opt-in | [Darn](research/darn-cost.md) reduced file traffic 10.6% on generated growth but increased it 9.2% with a 4 KiB charge on index operations. | A different verified transfer rule or a layout that changes the separate page cost, not another stripe predictor. |
| Keep shared index syncs as a comparison, not a production default | [Weft](research/weft.md) changed 3,837 index pages with 486 index file syncs. It retained an inactive bank and still rewrote whole pages. | Reduce the bytes and dependencies on the same publication path without growing rollover, lookup or recovery debt. |
| Use [Keel](keel-engine.md) for integrated engine work, not for production | [Real transactions, process exits and four moves](research/keel.md) preserved old positions with bounded paths and a durable root. Metadata dominates the generated case. | Replace the publication cost without full-catalog rotation, new authority or unbounded replay. Require matched complete workloads and loss evidence before promotion. |
| Share new membership writes, not whole-base retirement | [Needle](research/needle.md) kept warm lookup at one membership page. [Twine](research/twine.md) exposed long merged paths. [Loom](research/loom.md) and [Selvedge](research/selvedge.md) charged waiting and repeated output. | Renew checked routing separately from most data while funding residual moves, proof delivery and cold replacement. |
| Keep direct boundary hits; change the unit of protected publication | [Tenon](research/tenon.md) measured demotion. [Lintel](research/lintel.md) charged positions and [Rake](research/rake.md) bounded batching. [Apron](research/apron-tiers.md) separated NVMe, block and online object work. | Share physical changes across paths with bounded verification, refill and retirement under the same profile and joint loss. |
| Retain exact prefix factoring; stop pricing the cut as free | [Spool](research/spool.md) widened positions locally. [Heddle](research/heddle.md) and [Fret](research/fret.md) tied projection costs to sparse stock. [Notch](research/notch.md) and [Welt](research/welt.md) exposed the cost of changing the directory. | Show one checked representation of a boundary and its member or a paid change in the read or update rule. Include continuous growth and recovery. |
| Keep local carries, change the cost of routing and verifying a name | [Shuttle](research/shuttle.md) kept independent replay and small writes. [Pitch](research/pitch.md), [Cleft](research/cleft.md) and [Thimble](research/thimble.md) exposed competing occupancy, memory and rate demands. [Clamp](research/clamp.md) showed the conflict on one history. | Change the independently updated representation or lookup dependency. Include the exact omitted bits, positional rollover, route renewal, proof and repair. |
| Keep stable replay positions, change the independently paid update | [Rivet](research/rivet.md) repaired displaced hints without altering old answers. [Vise](research/vise.md) forced corrections on a feasible continuation. [Ballast](research/ballast.md) exceeded the 2 PB cap even without those repairs. | Fund exact coverage and repeated replacement with a different update unit or a paid escape from fixed endpoint capacity; compare against full names on the ordered tape. |
| Retain mixed writes without assuming owners stay sparse | [Inlay](research/inlay.md) preserved old handles and nearly halved membership writes, not total writes. [Crowding](research/crowding.md) excluded two-page owners at high load. [Tandem](research/tandem.md) bounded the state for both lookup directions after repartitioning. | Show how a causally issued address survives subsequent splits, including the paid directory change, stale hints, skew, exact coverage and repeated expansion. |
| Keep checked local switches and linked reads, change the unit of renewal | [Bobbin](research/bobbin.md) preserved both directions through relocation. [Factoring](research/recompose.md) and [linked reads](research/dogleg.md) left 14.13 MB/s at 2 PB with dense growth, not enough for dispersed changes. Even with free probes [rebuilding regions](research/toll.md) can exceed the gate. | Require bounded input proof and paid coalescing across owners without losing complete current coverage, ordered recovery or a bounded route through the next expansion. |
| Bound how much of the route must change at once | [Prefix routes](research/prefix-route.md) preserved retries on handoff but required global checks. [Consecutive batches](research/ferry.md) exceed fixed advice with age. At the [2 PB exposed price](research/landing.md) a synchronized switch cannot fund the minimum necessary batch size. | Show paid local publication, complete negative coverage, recovery and bounded overlap under sustained skew. Do not assume that average conversion throughput covers the peak. |
| Keep late placement, not separate fixed-width labels | [Unordered batches](research/shoal.md) preserved one-page lookup. [Deferred choice](research/thinnest.md) improved grouping but its explicit tag consumed the memory advantage. | Fund a combined route or a temporary choice with bounded verification and renewal through buffer saturation. |
| Budget repeated index work separately from immutable events | [Age counting](research/youngest.md) excluded write-once one-probe membership under the tested memory and waiting limits. | Show how a paid amount of rewriting meets both lifetime and peak duties; do not infer a weekly rate from a lifetime bound. |
| Separate request lookup from the immutable answer | [Slot](research/slot.md) avoided capsule reads on misses. Narrow sorted renewal still missed at 2 PB. [Aligned transfers](research/line-share.md) also failed with the separate temporal workload. | Fund coalesced writes without repeated lookups, free root metadata, hidden repacking or stale exclusions. |
| Retain incident-edge repair as a control, not a universal placement | [Spoke](research/spoke.md) reduced replacement input at fixed width; a larger group raises worst retry reads. | Verify the demand mix and a complete placement, including correlated loss, partial rotations, link load, survival and readback. |
| Keep logical positions separate from physical location | [Rollover](research/rollover.md) preserved the first cursor through four increases in directory height. [Path borrows](research/path-lease.md) released 175 superseded pages with four stalled handles. | Bound journal and restart work, fence a failed reader, fund the next height increase and test live transitions through counter and format changes. |
| Keep request identity separate from storage age; stop sorted four-slot page replacement at this price | [Daily labels](research/run-labels.md) need growing information per key. [Key partitions](research/keyspace.md) split locally, but even a free lookup and the best of 961 placements missed the scattered-write screen. | Change which bytes must be updated together. Pay for complete membership, routing, publication, loss coverage, repair and online growth. |
| Do not assume a separate adaptive clock page is affordable | [Temporal selection](research/clock-page.md) matched the generated histories. At 2 PB, one extra direct read plus audit exceeded the cyclic 3× range budget before installation. | Share an already necessary read or change the projection while preserving arbitrary old cuts, ties, tombstones and exact absence. |
| Keep exact score groups as a semantic control | [Rank bridge](research/rank-bridge.md) joined a frozen prefix and a suffix. [Score bands](research/score-bands.md) extended the index but rewrote growing classes and verified every snapshot at open. | Bound distinct classes, policy and multi-term work, incremental changes and cold startup while preserving full-corpus scoring. |
| Keep the joined log on equally provisioned lanes | [Striping](research/stripes.md) reduced the largest vote lane for both arms. Per-fragment majorities could leave no complete voter. | Change a serialized dependency under loss, with exact recoverable decisions, two matching applications and no extra unpublished work. |
| Separate failure exposure; reject whole-run receipt compaction under the weekly stress case | [Folio](research/folio.md) cut the static 2 PB bill below 8 GB/s, but the cheapest offline compaction plan exceeded its margin by 6.79 MB/s, even with free merge inputs. | Bound the cost of proving a new request ID absent across changing coverage. Pay for the route at all replicas, exact fallback, renewal and recovery. |
| Keep independent body storage as a control; reject four complete historical directories at the tested price | [Joint loss](research/triad.md) preserved the generated answers but all 156 service cases missed their shared budgets with readback. Even unlimited cold sites left room for 24 B per update, not 48, on the 2 PB decision-heavy private frame with direct access. | Pay for historical selection and retries without full-directory replacement. Require exact negatives, bounded renewal, authorization and recovery under the same losses. |
| Keep first-change routing; reject a universal small grant for arbitrary late pins and keys | [Split history](research/freeze.md) answered across a home outage. Earlier copies shifted, but did not remove, the cost of restoring two complete homes. | Show a funded location and coverage proof under movement and loss, not just a shorter grant. |
| Reject two mutable head cells as a complete routing solution | [Local ranks](research/anchor-rank.md) survived conditional writer loss but required fresh attempt names and two sites. Ordinary scatter missed the startup screen at three changes. | Establish predictable surviving placement with paid movement or an affordable target-aware lookup under loss and growth. |
| Keep per-owner markers and count recovery positions before admission | [Selective delivery](research/delivery.md) allowed exact late reads in the model. A stalled owner could hide nine missing decisions behind one entry. One old gap still prevented the next full group. | Preserve directly usable authority after loss of the publisher, one voter and optional projections. Pay for predecessor addressing and prove the first new vote remains safe. |
| Keep entity and retry indexes as controls; stop tuning fixed crossed placement | [Routing comparison](research/crossbar.md) matched rectangular partitioning. A valid local version missed a newer one. Read-only decisions changed retry coverage at identical event heads. | Prove complete per-owner coverage without unpaid global state. Fund updates, replay, movement and renewal alongside queries. |
| Keep the indexed append; challenge the need to reinstall predecessors | [Resident history](research/resident-history.md) kept one unresolved window on three rotating pairs given direct access. One known-window bank reply matched an address oracle; serial lookup lost the finite-rate screen. | Prove complete routing and timely access through movement and loss, including negative answers, under the same durable and economic limits. |
| Preserve atomic decisions and complete dependencies; stop the verdict tree | [Verdict windows](research/verdict-window.md) separated in only 1/48 ideal depth comparisons. Omitting one dependency made a wrong proposal pass. | Demonstrate a change to the critical path that preserves predicate coverage, durable order and recovery, including setup and fallback costs. |
| Require one matched protection path; no new engine build | [D077](verification.md#coupled-protection-and-custody--2026-12-21) rejected the common 16 µs startup in 96/96 profiles. Local and detached queues need at least 95% and 99% of incremental rates provisioned separately in the calendar screen. | Demonstrate the complete clocks on the same authorized hardware, then verify power loss, handoff, sustained turnover, cost and independent placement. |
| Keep the joined durable log; do not specialize on a predicted caller | [D076](verification.md#post-choice-durable-evidence--2026-12-21) found a half-width residual with two fragments. The two forces together get 15,676 ns, below even one nominal 16 µs step. | Establish a different protected service and failure boundary at the required sustained cost. Include the full rollover, not just the last packet. |
| Keep both input and outcome protection as controls; stop searching the current grammar | [D075](verification.md#obligation-graphs-and-protected-service--2026-12-21) priced 442 recipes. One of eight profiles favored inputs. 48 had both a conditional fit and independent backup coverage; none with shared loss. | Change the information or service on the unavoidable post-choice path. Demonstrate that every surviving majority can still recover the exact decision and contents. |
| Keep constructive generation as the discovery baseline; no new engine yet | [D074](verification.md#protocol-discovery-tournament--2026-12-20) found 14 conditional non-control structures. Eleven programs survived a pause in primary state service, none a shared outage. | A competing design must displace a paid dependency with verified cheaper work. Show which resource assumption changes the decision. |
| Reopen architecture discovery; no default D074 implementation | [Generated owner messages](research/preorder.md) matched the engine in 158 local histories. Independent local verdicts sometimes cannot determine the global result. | Demonstrate a paid, recoverable alternative under changing inputs, authority and loss. A finite validation rule alone is insufficient. |
| Keep owned field delivery opt-in; require the whole physical inventory pin | [D073](verification.md#addressed-reads-and-physical-inventory--2026-12-20) won 24/24 response encodes but only 12/24 complete intervals against Index. Only 64 extra pass-bytes fit the conditional Fields price. | Demonstrate a paid applied root through validation, current reads, handoff and crash recovery. No stale authorization, invisible installation or waived caller turn. |
| Prepare immutable features early, never a verdict | [D072](verification.md#causal-construction-and-changing-responders--2026-12-20) matched 432 voter frames. Early won 135/144 construction pairs but only 69/144 complete intervals. Only one conditional rotation price survived. | Fund an end-to-end checked representation including authorization, delivery and handoff. No unverified value or extra full pass. |
| Keep the native search route opt-in and the archive offline | [D071](verification.md#native-transitions-and-exact-search--2026-12-20) matched 55,040 probes. Adaptive used 7,164 candidate groups versus 117,312 for scan on the final-cut workload. Five schedules survived the bounded crash screen. | Pay for construction, exposure, dependent reads and recovery through an actual interrupted handoff without assuming a fixed voting pair. |
| Keep Frontier opt-in and verify passive receipts independently | [D070](verification.md#projection-and-proof-lifecycle--2026-12-20) checked 288 ranked probes. Frontier used 18× the document fetches and missed all 16 final Reply frame limits. Passive won 48/48 later gaps, 22/48 complete. | Remove a serial storage dependency while preserving a recoverable applied root. Pay for read barriers, exact lookup, turnover and outstanding work under failure. |
| Retain complete votes and separate authorization | [D069](verification.md#shared-layout-and-fresh-views--2026-12-20) resolved 4,608 votes after reopen. Slices reduced payload 14.48% but raised ledger growth 1.81%. Projection was 81.45% of Base's combined growth. | Pay for projection and proof through the next decision, including catch-up, erasure, independent loss and fresh reads. Distinguish observation costs from service. |
| Keep the online directory opt-in | [D068](verification.md#online-indexed-serving--2026-12-20) matched 216 records. Median scalar Observe fell from 373,090 to 81,464 ns, but the next caller's View calls alone missed the budget. | Pay for construction, decision, authorization, application and delivery together. Require one funded layout across recovery and growth. |
| Do not fetch the body on demand by default | [D067](verification.md#voter-body-delivery--2026-12-19) checked 48 histories. Early loss cut scalar traffic from 45,391 to 26,605 B median. Late loss raised it to 45,807 B plus another round trip. | Safely avoid a late transfer or change how the record is produced and served. Pay for retention, validation and recovery at one price. |
| Keep completion accounting, not continuous polling | [D066](verification.md#owner-driven-completion--2026-12-19) cut paid scalar Reply from 189,909 to 68,810 ns median. Even 57,471 ns exceeds the tagged 20,312 ns allowance for Reply:2 at 100 Gbit/s. | Change both confirmation and publication costs. Require one funded allocation for caller, voters, protected storage, wire and cold work. |
| Keep resident dispatch as a control, not a default | [D065](verification.md#voter-dispatch--2026-12-19) cut serial Reply replay from 1,127,659 to 175,165 ns median. Even 162,240 ns, the fastest replay, misses 120,832 ns. | Show a different completion dependency with finite CPU, memory, protection and flight, then check full publication and recovery. |
| Keep one rotating and two fixed combiners as conditional controls | [D064](verification.md#upstream-reconstruction-and-pending-reads--2026-12-19) checked 1,008 reconstructions. Target traffic fell from 48 to 16 or 32 packets. Seven pending starts used 21 → 3 Inspect requests, retaining all seven reads. | Show paid helper, switch and protected quorum service **together**, including sequential callers, moving slow roles, revocation and recovery. |
| Compare upstream and direct repair before more scheduling | [D063](verification.md#finite-service-prices--2026-12-19) found no shared fit among 60 designs. Only two unit scan policies passed cold work with separate ingress. The recorded path allowed at most 24,392 ns. | Pay for every helper hop and show which barriers can be shared at an unchanged cut. Require a common price with 20% reserve under loss and growth. |
| Prioritise the joint decision, media and selection budget | [D062](verification.md#architecture-convergence--2026-12-19) crossed 468 designs with seven scenarios. No single ideal resource change rescues the baseline. Separate repair units retained all 36 higher-provisioned dispersed fits. | Show a finite service envelope at equal guarantees. Require real evidence for device safety, independent failure domains, geometry and cost. |
| Retain the exact prefix and bounded dictionaries | [D054](verification.md#cross-volume-temporal-columns--2026-12-18) checked 589,872 selections across two volumes per history. On scattered effective-time reads the dictionary removed 14,411 key lookups. Rotating the times forced fallback in all 16 segments. | Test wider event times and different correlations. No shortcut can infer absence from missing coverage or from the workload generator. |
| Keep local fencing, not per-request walks | [D055](verification.md#fenced-volume-reads--2026-12-18) checked the same answers and read charges in 48 pairs. The local mean fell from **89.71 to 59.25 µs**. Extrapolating the walk would need 2.23 quadrillion checks/s. | Show continuous protection across ownership changes and loss. No quiet alarm, cached grant or file mode is evidence of authority. |
| Reject a second scan of new cold bytes | With Guarded 3+2, adaptive Effective and 512 B service, 63/480 prices fit conditionally at 2 PB, none at 10 PB. No fit survived a second growth pass. | Bind live ownership during paid verification. Include wide links, grouping, staging, restart, erasure and ongoing repair. A whole-chain recheck would take over 430 days at the favorable scattered margin. |
| Verify before draining readers | [D056](verification.md#live-repair-custody--2026-12-18) saved 23.79 MB over ten matched repairs. [D057](verification.md#standby-repair-and-retirement--2026-12-18) cut median interruption from **16.59 to 3.19 ms** across 14 pairs, including a fresh reader's responses. | Require live evidence on every changed dependency. Reuse no grant across revocation or restart. |
| Share one selection for ready, disjoint repairs | [D058](verification.md#paired-repair-selection--2026-12-18) cut median cumulative interruption from **6.04 to 3.05 ms**. Changing any holder in a volume invalidated other proofs for that volume. | Require fresh evidence for every dependency after a change. Do not wait for unrelated repairs. |
| Retain exclusive ownership until cleanup finishes | [D059](verification.md#bounded-retirement--2026-12-19) cut median selector occupancy from **16.88 to 5.55 ms**. Only forced stalls kept cleanup active across a second selection. | Require exact selection and bounded recovery through failures. Count running and failed claims. |
| Reserve once, before preparation | [D060](verification.md#bounded-repair-admission--2026-12-19) let a three-pair pool publish while late booking was blocked. Each covered **73/960** planning cases at equal scratch, none with one available cleanup worker. | Reopen late booking if the pool's extra handles and watches exceed real limits, or if measured scheduling separates the policies. Neither creates independent lanes. |
| Pin standby files without blocking an unrelated cut | [D061](verification.md#standby-readback-isolation--2026-12-19) cut median first response after the peer's first block from **19.40 to 6.63 ms**. Both separate orders missed every writer budget. Only a shared selection retained 73 optimistic cases. | Show paid preparation and publication across independent pairs, including donor reads, grants, conflicts and recovery. Do not treat a provisional read as authority. |
| Keep the single-step indexed log as write control | The [fastest local paired persistence step](verification.md#indexed-outcome-files--2026-12-17) was **646,641 ns**. The tighter [Guarded window](research/route-order.md#durable-ordering) allows **75,520 ns** for the complete path. | Measure a different irreversible dependency or independently protected device path with the real record, loss of a voter, majority application and recovery. |

These are **planning screens**, not owner-approved service levels. The
[workload model](research/frontier-plan.json) uses 100 MB/s of useful ingest,
200 MB/s of point answers, 64 MB/s of ranges, 100 scoped searches/s and 20%
reserve. Keep the [recovery and audit reservations](research/mount-order.md#price-a-complete-placement):
450 GB in 900 seconds, seven-day replacement and a 30-day audit. A 512 B
Linux transfer does not establish the price of a media read. No 4 KiB case
in D054 fit at 2 PB, and no case fit the measured decision clock.

### D078 admission decision

1. **Measurement contract exercised.** [Joint trace replay](research/intervals-078.md)
   distinguishes a fit from a missed caller deadline with identical
   storage spans. The three full sweeps were synthetic. The checks reject
   mixed setups and missing positions, and preserve unfinished work.
2. **Seek the smallest decisive evidence.** Subject to authorization,
   test the direct indexed path first against all five
   [panel requirements](research/protection-replay.md). Never initiate
   destructive tests on an unapproved device.
3. **Separate timing from survival.** Keep the [campaign](campaign.md)
   blocked on actual service, failure-domain, replacement and economic
   evidence. Conditional pricing does not admit an engine or a policy.

## Delivery phases

The phases describe dependencies, not a calendar. A and B can proceed
together. C can test a decisive hardware assumption early. E and F run
alongside development; integrated results require D. G requires independent
evidence and owner approval. The campaign's **compare → test → refine or
pivot → qualify** rule applies throughout.

| Phase | Status | Work and exit condition |
|---|---|---|
| **A. Historical reads and lifecycle** | Position continuity through local expansion; daily routes exceeded memory and ordered receipt pages exceeded the update budget | Bound helper work, concurrent preparation, retirement, selection, proof transfer and global point and range work through growth and renewal. Demonstrate live custody and reclamation under skew. |
| **B. Durable ingestion** | Rotating quorum recovery checked with addressable predecessors; [exact renewal](research/twill.md) missed even on compact order entries | Demonstrate a protected, recoverable cut for validation, current reads and delivery without moving the ACK barrier. |
| **C. Physical deployment** | Blocked on a matched protected-service panel and authorization | Declare hardware, network, fencing and correlated failure domains. Measure media amplification, sustained capacity, power cuts, partitions, loss, restoration and cost while growing. Do not count colocated replicas as independent sites. |
| **D. Integrated database** | Cross-application decisions checked against the ordinary store; staged search missed live closure | Carry viable A–C designs into [one service](reference.md). Preserve transactions, branches, points, ranges, search and replay through online movement, schema/index changes, authorisation, erasure and restore. |
| **E. Autonomous administration** | Experimental | Compare automatic rules with safe learned actions under drift. Require useful execution, bounded debt, refusal and rollback, with all costs charged. Advice alone does not satisfy G09. |
| **F. Whole-system verification** | Frozen program search, checked pricing, local differential replay and whole-file pins | Exercise D and E concurrently with real maintenance, skew, failure and upgrades. Reconcile history, useful work, tails, resource peaks and outstanding debt against a frozen plan and independent oracles. |
| **G. Representative qualification** | Not admitted | Meet the [qualification requirements](#qualification) for one continuing domain and deployment. A collection of successful component studies cannot substitute. |

## Development tracks

The [seven research tracks](research-tracks.md) organize independent
architectural questions. DB, VF, RI and ML below are the four supporting
disciplines across those questions. Use [one research memory](research-memory.md)
and one verification and cost comparison; never award the same remaining
capacity to two tracks. These are decisions to evaluate, not claims that
experiments are running.

| Track | First deliverable | Decision it supports |
|---|---|---|
| [Database](#1-database) | DB1–3 price [fresh predecessor validation and index renewal](campaign.md#current-decision-expand-without-replacing-the-event-source) together | Can a different unit of checked data pay for both while preserving refusals? |
| [Verification framework](#2-verification-framework) | VF1–2 keep [order damage and exception rollover](research/eyelet.md), [mid-call loss](research/skein.md), [base loss](research/pleat-layout.md), [single survivors](research/tuck-layout.md), [repair](research/triad.md) and [growth](research/folio.md) | Can we expose omitted members, stale coverage and unpaid rollover even when every surviving file verifies? |
| [Research intelligence](#3-research-intelligence) | RI1–3 distinguish [eliminating a lookup](research/eyelet.md) from making the control cheaper to read | Which changed dependency could overcome an absolute limit? |
| [Autonomous optimisation](#4-autonomous-database-optimisation) | ML1–3 retain [continuous hindsight](research/twill.md#a-boundary-is-a-real-state) as the control; do not learn a refresh date on the excluded menu | Does learned execution reduce total cost while preserving G01–G08? |

### 1. Database

**Baseline:** the [ordinary store](../README.md), [integrated local
reference](reference.md) and [D062 serving controls](research/convergence-deployment.md).
Retain working implementations and compare at equal guarantees.

* **DB1 · Read path (A).** Retain D064's byte-exact control; establish
  live authority through relay loss and movement. Record bytes
  per useful answer, reads including misses, coverage at each switch,
  index size, renewal and restart cost, and adjacent pass/fail cases.
* **DB2 · Commit path (B–C).** Retain the observed later Guarded windows
  (9,440 useful B and 20,480 B per voter) and the Reply dependency chain.
  A small final mark only counts after its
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
At P001 both 231-check store plans and both nine-pair concurrent gates passed
on the isolated ordinary package. The [source handoff](verification.md#qoredb-labs-source-handoff--2026-12-21)
reproduced its binary digest; 3,142 tests passed in each of debug and release.
Retain D076's ungated serial point p95 regression on identical binaries.
These are regression controls, not the 49 joint checks. The local
dashboard has no G09 cost gate.

* **VF1 · Verify the verifier.** Keep [D062's model](research/convergence-model.md)
  as a byte-identical control. [D063](research/finite-replay.md) checked
  19,200 finite coordinates, 21 negative controls and nineteen historical
  replays. [D064](research/upstream-replay.md) reconciled helper and
  switch charges over 4,000 coordinates. [D065](research/dispatch-replay.md)
  checked 348 clock boundaries, 828 paired live and isolated rounds,
  and 32 negative CLI controls. [D066](research/owner-replay.md)
  checked 1,656 replayed fan-outs, 160 timing boundaries and 40 negative
  CLI controls, with separate cancellation and live recovery tests.
  [D067](research/delivery-replay.md) checked 2,304 boundaries,
  612 compact transcripts and 52 negative CLI controls.
  [D068](research/online-replay.md) checked 216 online record images,
  2,304 repriced boundaries and 68 negative CLI controls.
  [D069](research/layout-replay.md) checked 9,216 price cells, 4,608
  reopened values and 84 negative CLI controls.
  [D070](research/lifecycle-replay.md) checked 6,912 protection
  thresholds, 288 voter marks and search at three reopened cuts.
  Two false accepts required independent readback of the sealed
  genesis and closed history frames. The corrected verifier refused
  all 98 adverse cases. Retain the physical stores for replay.
  [D071](research/native-replay.md) checked 7,938 crash cuts,
  51,840 price boundaries, 20 native files and 61 adverse CLI cases.
  [D072](research/causal-replay.md) checked 10,368 rotating-pair
  observations, 864 selected frames and 87 adverse CLI cases.
  [D073](research/address-replay.md) reconstructed 2,112 fields
  and split 864 read exchanges into their constituent costs. The
  v3 check rejects changed unused bytes and all 119 adverse cases.
  [D074](research/tournament-replay.md) reproduced the frozen
  proposals, checked 294 price vectors and rejected 35 adverse cases.
  [D075](research/obligations-replay.md) generated checked operation
  graphs, replayed private validation races and tested the adjacent
  passing and failing protected-service boundaries. Independent
  arithmetic matched 3,536 prices. All 40 adverse CLI cases failed
  for the expected reason.
  [D076](research/choice-replay.md) checked minimum additional evidence
  on 243,000 channels and reconciled 896 complete-price rows. All 45
  altered inputs were rejected.
  [D077](research/protection-replay.md) exposed a one-ns false fit from
  pooled transfer rounding. Check per-operation charges, interrupted
  custody, absolute workload coverage and co-occurrence of all duties.
  For each new rule,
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
are not training material. D054's [rotation control](research/column-order.md#exact-columns-and-transfer-control)
changed the routing decision without changing column histograms.
[D055](research/fence-order.md) separates synchronous withdrawal from
notification. D056 distinguishes a live descriptor from a pathname
and tests both sides of the verification boundary. D057 distinguishes
unlock from the first completed read using the new grant. D058
distinguishes service resumption from release of the selector.
D059 separates a forced safety test from observed overlap and
distinguishes the lifetime of a cleanup claim from worker time.
[D060](research/admission-060.json) gave early booking the same
scratch as the split owner, changing the choice of control.
[D061](research/readback-061.json) timed first service from a real
read and charged the occupied gap between selector calls.
[D062](research/convergence-062.json) indexed seven reviewed sources
and tested search on a generated grid. The adaptive order found
32 surviving cells versus eight in 96 evaluations each where
headroom existed. No fresh holdout or automatic promotion.
[D063](research/finite-063.md#research-implications) revisited the
same failure family with joint finite prices. Distinguish conditional
overlap from actual simultaneous requests and lower bounds from viable designs.
[D064](research/upstream-064.md) separated destination from total traffic
and checked the pending-read precondition against the original caller.
[D065](research/dispatch-065.md) isolated dispatch without letting the
predecoded replies decide anything. [D066](research/owner-066.md)
distinguished submission from retirement, blocking calls from independent
execution and active CPU demand from paid capacity across idle periods.
[D067](research/delivery-sources.md) separated a missing request
from a missing reply. [D068](research/online-068.md) separated
private inputs from the accepted page and the applied read root.
Identical input bytes admitted different outcomes.
[D069](research/layout-sources.md) separated sharing bytes from
sharing permissions and exposed opposite changes in payload and
stored frame sizes. Do not treat a smaller request as a storage win.
[D070](research/lifecycle-sources.md) distinguished proof of a gap
from evidence of a complete final window, and hot turnover from
authorization to retire a prefix.
[D071](research/native-sources.md) used 67 counterexamples to
generate sufficient release observations in a finite language.
Scope the search by what is known at each decision and test its
outputs on previously unseen failure schedules.
[D072](research/causal-sources.md) distinguished a change of responders
from a change of membership and showed an ambiguous recovery when
accepted terms were omitted.
[D073](research/address-sources.md) separated a shared lifetime from
an avoided copy, and frame identity from whole-file identity.
The [first generated validation program](research/preorder.md) was
compiled from single actions, not selected from prewritten complete
algorithms. Its bounded state space is not an open-ended inventor.
Treat its revealed counterexamples as regressions, never fresh
holdouts. An offline neural proposer must earn its place against
exact search and simple generators, independently of runtime ML.
[D074](research/tournament-074.md) trained a bounded neural program
generator. It found four non-control structures, two exclusive,
but the constructive heuristic found ten at lower proposal work.
No ranking transfers from this exposed task set to a new domain.
[D075](research/obligations-sources.md) distinguishes an inexpensive
metadata decision from recoverable contents and independent execution
from independent failure. Exhausting the finite choices is a reason
to change the language, not to retrain on the exposed cases.
[D076](research/choice-sources.md) generated minimum distinguishing
labels instead of choosing among hand-coded messages. Separate the
amount of new information, number of irreversible steps and price
of the physical service. They can move in opposite directions.
[D077](research/protection-sources.md) checked device and persistence
claims against the actual record sizes and load. No matched panel.
Recoverability, media completion and usable application are distinct.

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
it withheld 307 useful attempts and avoided no wasted ones. Keep the rule.
D054 uses exact sizes, not ML. Even perfect choice among D055's
sampled groups cannot pay for a second growth scan. No D056 group
can afford to reread all its packs for each isolated repair. D057
does not establish that the assumed correlated work is available.
Even perfect choice between D058's measured schedules still leaves
the selector over budget. D059 fixes that local constraint, but
even choosing the better schedule per pair misses the two-credit
limit for one of six sparse pairs at 138 repairs/s. Even free
choice between D060's larger pool and split policies adds no
calendar fits. In D061 no measured order met both the first-response
sensitivity and the capacity screen. Do not train a selector on
those assumptions. In D062's new local workload the learned
compression arm withheld 106 attempts and missed 57,501 bytes
of savings. Keep deterministic execution; the research acquisition
policy is a separate experiment. D063's shared-link menu has no feasible
action to learn. D064's rotating routes survive lower compute where fixed
roles fail, but no choice fixes a narrow common cut or the serial clock.
In D065 every serial replay missed even with voter work removed.
Perfect choice between those two worker policies cannot rescue it.
D066's optimistic per-round choice between Resident and Polled fits
none of twelve later scalar windows at 100 Gbit/s, 1 µs flight and
32 µs protection, even without a CPU veto. In D067 even knowing the
loss schedule in advance added no joint price beyond push. No free
choice of measured delivery path rescued a later codec window at
16 µs protection. D068's indexed data path won 33/36 later data
comparisons, yet even perfect per-window choice added no live fit.
D069's three alternatives were subsets of Base at matched prices;
even free treatment selection added nothing. In D070 every later
four-way choice still missed the complete clock. Do not train these
selectors.
In D071 a deterministic dynamic program applied per-transaction
filter widths under a fixed byte budget. The final query set left
only **two** group fetches of same-cap oracle headroom. Do not train
on this synthetic set. Test different representations or workloads
with enough headroom to offset selection and transition costs.
D072's earlier feature extraction won every matched binding
comparison, but even perfect selection across all eight arms
rescued no complete window. Do not train a phase selector.
D073 found no later window where even the cheapest local reader
execution fit the entire budget. Changing the codec or choosing
among these readers cannot fix agreement and installation.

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
| G01 · Administration | Automatic split, indexing, packing and relocation; bounded repair admission and [local expansion](research/rollover.md) | Add and replace capacity before reserve is exhausted, with old pins and stale owners. Bound handoff, verification and retirement debt without an application migration. |
| G02 · Ingest | Durable publication, canonical input votes, measured ledger and projection growth, [dispersed updates](research/tuck.md), [replacement differentials](research/pleat.md), [scheduled and issued tails](research/handoff-cost.md), [post-ACK arrivals](research/handoff-reuse.md) and a [conditional handoff bound](research/resident-history.md) | Sustain useful durable bytes/s and tail latency under reads, search, backfill, audit and repair. Account for refused and unfinished work. |
| G03 · Transactions | Guarded decisions, [predecessor evidence](research/clasp.md), [neighbour damage and atomic publication](research/skein.md), [cross-application conflict replay](research/verdict-window.md), fresh permission-checked quorum views, lost ACK and bounded adoption after restart | Prove strict serializability across owners and schemas, including read-only, absence, uniqueness, phantom races, real-time precedence and atomic recovery. |
| G04 · Branches | Writable forks and pinned snapshots | Exercise deep, divergent graphs through movement; preserve sibling isolation, private deletes and safe physical reclamation. |
| G05 · Points | Live indexed predecessor reads, [paid and direct pack access](research/eyelet.md), [checked branch lookups after relocation](research/crossbar.md), [two-axis page bounds](research/page-colours.md) | Prove global routing and exact absence at scale; handle deep keys, wider times, deletion, denial and missing coverage. |
| G06 · Ranges | Pinned temporal pages | Bound total work under skew and reconcile every page through splits, ties and late corrections. |
| G07 · Search | Ranked text, 4,056 bounded comparisons, 288 reopened search probes, 55,040 native probes, [18 boundary cases](research/handoff-cost.md) and [checked suffix joins](research/rank-bridge.md) | Independently rerank the large corpus under changing statistics, policy and missing postings. Bound dense work, initial refusals, renewal and handoff cost. |
| G08 · Streaming | Durable replay, live handoff, backpressure, [selective owner streams](research/delivery.md) and [cursor replay across formats](research/rollover.md) | Recover lagging independent consumers across live replacements; preserve whole transactions, stable identities and positions. |
| G09 · Cost | Finite joint prices, [leaf floor](research/tuck.md), [exact renewal costs](research/twill.md), [actual pack sharing](research/skein.md), [locator amplification](research/eyelet.md), separate payload, serialized and frame measurements, discarded analysis, helper and switch charges, CPU and force limits | Demonstrate safe autonomous advantage under real workloads, including failed changes, energy, transfer, renewal and model costs. |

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
