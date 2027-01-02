# QoreDB Labs campaign: product and framework

**One product objective:** all [nine goals](contract.md) together on a
consistent, indefinite history of one whole domain. Multiple PB means at
least **2,000,000,000,000,000 retained representative logical payload
bytes** in that domain, not many unrelated stores. Keep growing past it.
The [framework](goal-framework.md) helps choose and check experiments;
research efficiency and Burn's physical policy are not substitutes for G01–G09.

**Design for the next expansion, whatever the current size.** The
application should never have to change its event source because
capacity ran out. [Keep its identity through change](scale-model.md#keep-the-event-source).
2 PB is a qualification floor, 10 PB a stress case. Neither is a
design ceiling. Price each new unit and expose any eventual bottleneck
in addresses, directories, rollover, recovery and ongoing verification.

**Design for two [storage profiles](scale-model.md#storage-profiles):**
NVMe + EBS + S3 on AWS, and NVMe + SSD + RustFS locally. Neither
profile needs HDDs, physical tape or another slow archival tier.

Use the [seven research tracks](research-tracks.md) to choose parallel
questions. The [master roadmap](roadmap.md) keeps the four supporting
disciplines, dependencies and evidence still needed for each goal.
This campaign records decisions, not a single serial work queue.

**Plan the next round here.** Check [research memory](research-memory.md)
before proposing work, including work in another track. Follow [Choosing work](handoff.md#choosing-work)
to weigh production findings alongside the research questions. Continue
experimentation by default. A concrete production decision can proceed
in parallel on its own evidence, without waiting for the multi-PB goal.

**Always test performance with other processes running.** A shared
host is normal for the first application. Every new timed performance,
capacity or recovery comparison needs a measured low-contention
baseline **and** a matched concurrent-work condition. Apply the
[shared-host rule](shared-host.md) before freezing a plan. No added
load is not proof of an idle host. Missing conditions or measurements
leave the comparison incomplete, not a quiet-host success.
For [earlier timing decisions](research/host-retrospective.md), keep
the negative rows but distinguish a missed threshold from a causal
rejection. [Lookout](research/lookout.md) reassessed the separate
audit lane. Indexed checkpoints still need the writer-selection
and bounded rotation conditions in their original finding.
If the production question depends on an untested idea, test it here first.

Design for use across organisations without assuming they share a trust
boundary, workload or data. Start with the [workload and design map](domain-history.md#start-with-the-design-space).
New algorithms and new ML/AI models are in play. Before training or
specializing, test whether even a perfect choice could remove the
constraint at an acceptable cost. Never give a prediction authority over
truth, visibility, durability or deletion.

| Milestone | QoreDB decision | Framework decision |
|---|---|---|
| **1. Compare whole architectures** | Derive the cost of authority, order, version visibility, search, recovery and renewal at multiple PB. Find a constraint a different design could remove. | Check prior art, give the strongest control the same optimisations and specify a falsifier before building. |
| **2. Test the difference** | Try to break one distinguishing prediction with the smallest exact history. Then exercise real failure boundaries, growth and concurrent work on the minimum topology that can answer the question. | Keep the oracle and guarantees fixed. Record an equivalence or refutation, not a win for added complexity. |
| **3. Refine only a viable design** | Refine the measured bottleneck only if the complete architecture has a credible path to all nine goals. Include skew, cold history, failure and maintenance debt. | Require absolute budgets and headroom, not just a faster local component. |
| **4. Qualify the joint product** | Run the [multi-PB profile](baseline-multipb.md) with authorized representative history, intended placement and declared limits. Test continuity across replacement while serving and growing. | Require every G01–G09 report and a joint history exercise on the same subject. No synthetic promotion. |

## Scalable transactional event sourcing

**The database is the product.** Its authoritative history records
what committed, in what order, on which branch and with which
dependencies. State changes and events share one atomic decision.
Different database interfaces can expose that history without becoming
independent sources of truth. Replacing an application database is a
possible consequence, not the criterion for choosing work.

**Start the next round with a scaling question:** as one domain grows,
can adding resources increase useful, durably acknowledged throughput
without forcing every transaction through one serial execution path
or moving the bottleneck into reads, maintenance, replay or recovery?
One consistent order does not require one physical executor.

Keep the [architecture references](architecture-references.md) in view
even when a design is not in use. Scalog asks how to order records
stored in parallel. Meta's Delos asks how to change the implementation
behind that order without losing the end of the old log. For QoreDB
the two questions meet when a writer disappears after a reply:
the successor must recover the same outcome and feed position, not
just find a readable copy of the event.

Compare whole designs against the strongest existing control. Identify
what work must finish before acknowledgement, what can proceed in
parallel and what must remain recoverable. Account for hot predicates,
interactive choices, failures and the cost of keeping old cuts usable.
Require a credible path to [all nine goals](contract.md#nine-goals)
on **the same growing history**. Check prior failures before choosing
an experiment. Reopen a stopped design only when a changed assumption
could overcome the limiting constraint.

Look beyond database designs, including unconventional hardware and
new algorithms. Autonomous ML-driven physical optimisation belongs in
the core under G09; deterministic checks enforce correctness. Neither
a faster component nor a new interface demonstrates joint scalability.
The [shared sale](session.md) remains a local regression fixture only.

### Current decision: expand without replacing the event source

**First useful scale: 100 GB. Design for 1–10 TB in parallel with
the open-ended campaign.** [Breakwater](research/breakwater.md)
restored and checked 100,000,000,017 logical bytes. Short reads
moved 25,000 frames off the final snapshot, but left 241,400
non-frame rows there. The whole history still had to be staged.
The fixed eight-frame tail is not a sustained-write design.
The workload compressed well and is not the P001 service screen.

**Recovery decision.** [OPS-005](handoff.md#ops-005-no-planned-writer-shutdown-for-backup)
rules out stopping writers for backups. [Stillwater](research/stillwater.md)
preserved an earlier cut; [Towline](research/towline.md) showed
that event-only replay loses durable outcomes. [Lifeline](research/lifeline.md)
captured a checked suffix, including a consumer ACK. Replaying it
after deleting the source worked, but waiting for the first base
blocked every reply. Do not count local commits as continued service.

**A protected prior generation helped recovery, not enough for service.**
[Mooring](research/mooring.md) moved the next full transfer off
the reply path. After source loss a new 100 GB history recovered
with two pending archive records. But the caller queue grew to 294
unissued operations at the deadline. Only 217 of 512 operations had
replied. [Watchpost](research/watchpost.md) refused stale evidence
at an equal event head only while a trusted later selection survived.

**Fewer waits helped, but not repeatably.** [Capstan](research/capstan.md)
verified all four protected recoveries after source loss *during*
transfer. Fixed slots removed the per-call directory syncs, but
only one of two runs met the deadline (234 and 512 replies out
of 512). The ordinary writer met the end count but still had a
2.38-second scheduled p99. [Jetty](research/jetty.md) lost the
receiver as well and recovered from the intact earlier package;
its incomplete copy was unusable.

**Keep a paced copy as a control.** [Sluice](research/sluice.md)
used protected slots in every arm on a fresh generated 100 GB base.
The two foreground-only controls and both paced transfers completed
all 512 replies on time. Unrestricted restore managed 431 and 512.
Pacing kept scheduled p99 below 9 ms and completed the copies in
55.42 and 56.68 seconds, with little reserve against 60 seconds.
Only 8.192 seconds of arrivals competed with each copy.

**Pivot: copy pacing alone cannot protect the caller queue.**
[Fairway](research/fairway.md) charged a separate synced selection
before every reply and continued arrivals through the copy and
one layered backup switch. All six 100 GB trials recovered.
Paced runs answered 2,534 and 4,096 of 4,096 by 65.536 s; the
copies took 61.85 and 52.11 s against 60. Neither had headroom.
Even without a competing bulk copy, 906 and 841 replies were late.
The archive stayed within three records. [Quay](research/quay.md)
and [Lockgate](research/lockgate.md) both ruled out selecting
by the newest local bytes, even at the same event head.

**Pivot: shortening publication did not bound the reply gap.**
[Basin](research/basin.md) put all unmerged changes in the
independently retained selection. Ten publisher exits recovered
whole groups. All six generated 100 GB arms recovered. Pairing
reduced active service against Fairway in both orders and the
copies finished in 52.19 and 57.70 s. But only one paired run
replied to all 4,096 on time. Queues peaked at 25 and 517 against
eight. Pairing did not consistently beat individual publication.

**Control: measure both transfer and host activity.**
[Crosswind](research/crosswind.md) found long source calls inside
receiver data sync in all four paced trials and none reaching
100 ms with the copy deferred. One loaded trial also had ten
outside that sync. The added process delivered its planned
contrast in all four pairs but the joint p99/stall prediction
held only once. Only one pair started with low measured contention
on both sides. No concurrent trial kept the queue within eight.
Keep these observations separate from [earlier rank uncertainty](research/host-retrospective.md).

**Keep a separate audit lane as a freshness control.**
[Lookout](research/lookout.md) retested Inline and Separate in
both orders with low measured entry and a metered competing writer.
Separate finished all acknowledged verification in four of four
runs. Its worst audit age was 395 ms; Inline reached 23.70 s.
This did not establish faster replies: no pair completed all
foreground work on both sides. All eight 100 GB trials recovered.

**Keep bounded receiver overlap as a control.**
[Outrigger](research/outrigger.md) allowed one 64 MiB sync in
flight, at most 128 MiB unconfirmed and no worker left at final
sync. All four copies finished within 60 s, versus none of the
serial periodic copies. Three met the combined deadlines, but
caller queues peaked at 114, 165, 236 and 18 against eight.
Two deferred controls had incomplete host evidence for a matched
claim. All 16 generated 100 GB trials recovered.

**Why change the writer:** can it bound cumulative work
in a busy interval, not just the longest operation? Three Overlap
runs exceeded eight callers without a single 128 ms reply gap.
At one peak, 186 consecutive groups consumed 6.535 s with only
4.848 s available. Even perfect scheduling at the same group
boundaries would need 25.8% less active work there.

**Separate logical order from physical work.** [Convoy](research/convoy.md)
ran the actual indexed guard reads by key range, then resolved
compact conflicts in order and committed the group. The same
protected history carried independent, occasionally shared,
cross-range and contended writes. All eight 100 GB trials recovered.
In all four raw comparisons four workers resolved independent
requests faster, but only once did protected service for those
groups fall by at least 10%. No pair met all foreground and audit
requirements. This is a local control, not scale-out evidence.

**Why change both durable writes:** even free resolution left 23–189 callers
against eight for Four. In one [80 ms interval](research/convoy.md#where-the-remaining-time-went)
the source alone took 228 ms after removing resolution; the rest
took 225 ms. Even perfect overlap of those unchanged costs fails.

**Keep one decision for both destinations.** [Catamaran](research/catamaran.md)
changed both operations. The ordinary Store became a private view
over an immutable file; each grouped decision was synced and checked
at the source and retained path before reply. All eight 100 GB
trials recovered. Twin used 21.6–60.7% less active writer time
in the raw pairs, but had worse scheduled p99 twice. Its four
queues peaked at 44, 32, 15 and 28 callers. One verified copy
met 60 s. No complete matched win. Keep the one-bank rollback
counterexample: a complete earlier selection is not proof of
freshness, even with two valid linked checksums.

**Next architecture decision:** can a design bound the slowest
durable round during replacement **and** the delay before another
group can be admitted? In [three of four Twin peaks](research/catamaran.md#why-the-caller-queue-still-failed)
bank sync alone exceeded the whole interval. In the fourth, even
free bank sync leaves 214 ms against 208 ms; all five groups waited
on index installation. Keep both costs in the same comparison.
Overlap with periodic copy syncs is not proof of causation. Require
the same mixed arrivals, pressure conditions, verified copy, current
reads, audit, exact retries, non-writes and pending tokens. Do not
increase either eight-position limit or assume a full catalog rotation
will scale.

Keep a hard distinction between a protected starting copy and
enrolling a live store. Count every volume; [OPS-006](handoff.md#ops-006-capacity-planning-is-not-a-run)
through [OPS-008](handoff.md#ops-008-checking-receipt-and-latency-statistics-together)
describe production tooling limits, not an engine capacity result.

**Stop tuning one-base refresh schedules.** [Twill](research/twill.md)
kept the compact paid order lookup and charged cold reconstruction
and every verified write. Even with foresight, unrounded transfers
and an optimistic discount for repeated pack checks, complete
literal items needed 36.28 MB per 771 dispersed decisions and the
actual recipe needed 36.98 MB against 34.25 MB. Adding independently
minimized intervals understated the best continuous price by 82,059 B.
Keep the exact solver as a control, not an online policy.

**Next decision:** what must change in the unit of checked data
to pay for both fresh predecessor validation and index replacement?
Without the discount, the debug control spent 31,973,672 B before
index work. Holding the optimal index, writes and other controls
fixed would leave only [981,343 B for 4,626 predecessor checks](research/twill.md#the-guard-still-has-to-read-the-pack).
Changing either side can change the other. Require a joint bill
for reads, copies, readback, routing, renewal and recovery on the
same ordered history. Preserve refusal on neighbour loss, mid-call
loss and damaged order data. Stop on an unfunded favorable bound,
hidden age-dependent work or a ninth unresolved decision. No
production change or relaxation of the physical gate.

### Prior decision: charge the replacement recipe

**Keep the compact paid lookup. Reject the shortcut.** [Eyelet](research/eyelet.md)
removed 13,878 predecessor order reads while checking every pack.
It also accepted a plan when the independent order leaf was damaged
and the normal guard refused. Copying a 45 B pin into each version
added 2.70 MB of index writes in the dispersed interval. A compact
order entry with a narrow version reference reduced total file
traffic by 20.2% against the original and kept the paid check.
Keep that test layout for comparison only.

**Question tested by Twill:** can the compact control pay even the minimum
cost of recording and reconstructing changed rows and child links?
It is the first of these four arms to leave room in the
[ideal renewal calculation](research/pleat.md#can-better-renewal-decisions-remove-the-shortfall),
about 2.6 MB per 771 decisions. But the calculation gives away the
entire recipe. Even free packing with the tested recipes still
missed by 20.84 MB. Bound the required edits against each eligible
base **before** optimizing renewal. Include split rows, changed
child pins, verification and the next cold read, without making
independent choices for the same physical state. Stop if even
foresight cannot pay, a change can expose stale data, or replay
needs a ninth decision. No change to production or the physical gate.

### Prior decision: locate the whole pack

**Keep the original failure boundary. Pivot to the order leaf.**
[Skein](research/skein.md) reduced actual predecessor pack reads
from 4,626 to 1,170 by reusing checked data within a call. No two
successive dispersed groups could legally be joined. Splitting packs
changed which neighbour failures a guard could detect. Even reuse
within a call missed a new loss between two reads. Neither change
is a default.

The stronger control needs no [Clasp](research/clasp.md) stamp when
it reads the complete pack. With optimistic renewal, removing just
the upper order path saved 73,568 B. Removing the last order leaf
as well saved another 5,034,010 B. Only the latter case fell under
the planning ceiling, leaving 44,794–92,068 B per 771 decisions
in the two shared-triple runs. All real layouts missed.

**Question tested:** can the selected history itself supply a checked
route from a position to its whole pack without a separate order
leaf on each cold predecessor? Compare the [radix selector](research/rollover.md)
and a paid locator with direct addressing plus explicit exceptions.
A [reservation](research/anchor-rank.md) or an old hint is not proof.
Charge reads, creation, repairs, extra entries and their renewal
together. Vary pack lengths and group widths; force repeated moves,
old cursor replay, an abandoned replacement, loss of one then both
copies and rollover. Stop on stale selection, changed refusal, a
hidden full directory, a ninth unresolved decision or no path to
funding the complete system. No production change.

### Prior decision: share actual verified inputs

**Keep the complete predecessor check.** [Clasp](research/clasp.md)
made the same 1,542 decisions on intact stores. On dispersed writes
it avoided all 4,626 guard pack reads, but the full control could
already share those down to 1,170 within publications. Losing both
copies of one older pack separated the plans: the full guard refused
while the metadata-only guard still planned a commit. The damaged
case published nothing. Keeping a valid index entry cannot guarantee
the selected history is still readable.

**Question tested by Skein.** Even with
free order navigation, adding one checked copy per distinct prior
pack to the optimistic covered renewal price exceeded the budget
by 532,326 B. Can independent requests share more of the required
checks under the same failure rule? Separate the decisions that
must publish together from the bytes that must be read together.
Compare complete triple packs, smaller independently protected
units and the best legal grouping with equal verified reuse. Charge
more order entries, proofs, verification, cold reads, recovery and
retirement. Keep [ordered publication](group-publication.md) and
the [eight-position cap](research/origin-015.md). Never combine
offers across a caller that needed the previous ACK. Try loss of
the relevant member and of a neighbour separately. Stop on a
changed refusal, unaffordable optimistic price, hidden wait or
unbounded replay. No production action.

### Prior decision: cover the predecessor on the version path

**Pivot from smaller output alone to fewer predecessor reads.**
[Pleat](research/pleat.md) reconstructed each changed Keel node
from at most one base plus one replacement differential. On the
dispersed interval, encoded index output fell 53.3% but total
traffic rose 19.4% at a 4 KiB charge per separately addressed
block. Even with free placement and all recipes free, the best
renewal schedule still misses if either all index input or all
other input is free, but not both. This is a planning comparison,
not a device or product result.

**Question tested:** what must a guarded write know about the prior
version **before** it can commit? Can the already checked version
path supply that evidence without also loading the old order path
and pack? Compare with the full lookup and the same verified cache
on both sides. Account for the larger index, splits and cold fallback.
Try a stale write, a delete and restore, private divergence, an empty
range that becomes nonempty and two decisions in one group. Preserve
the [missing-dependency regression](research/verdict-window.md),
[current coverage](research/crossbar.md), complete retry answers,
old pins, replay and the eight-position recovery bound. Stop at
the first different outcome, an unpaid proof or no credible joint
margin on the dispersed history. No production change.

### Prior decision: replace a whole page or just its changes

**Pivot from rearranging complete pages to changing what must be
replaced.** [Tuck](research/tuck.md) let a changed descendant host
its ancestors in the same 4 KiB transfer. The last survivor still
had its own bank. The model brought the original Keel growth mix
below the generous traffic ceiling. Giving an unrelated sibling
the same privilege lost that sibling on the second host change.

On a second 771 decisions in the same domain, each group of three
updated 18 dispersed entities. Even giving away **everything but
one write and check per changed leaf** needs 48,734,208 B against
34,247,640 B for the entire planning screen. No choice of ancestor
hosts, even with hindsight, changes that result. With unrelated
pages freely pooled, even giving away every input read leaves
37.35 MB in complete Weft frames, current controls, both payload
copies and their checks. This is a generated stress case and
conditional tariff, not a device limit.

**Question tested:** can the publisher check a small change against
the version it already has to read, instead of writing a complete
new page for every changed path? Keep proof of which changes apply
to the selected cut. Price both reconstructing one cold member and
eventually retiring its old base while updates continue. Compare
against [pooled full images](research/tuck.md), [Darn](research/darn.md)
and [bounded checkpoint replay](checkpoint-replay.md) on the same
grouping. Force repeated edits of one key among otherwise scattered
updates, a split, a stale base and a lost publisher. Stop on a stale
answer, a growing lookup chain, a ninth unresolved decision or an
unfunded rebuild. No change to production or the physical gate.

### Prior decision: share transfers across changed paths

**Pivot from smaller writes to fewer separately paid pages.**
[Darn](research/darn.md) changed Keel's inactive index banks
without adding replay to the reader. On 771 generated decisions
it cut index write bytes by 56.8% and total file traffic by 10.6%.
Full verification caught an abandoned writer's stale bytes. Keep
the opt-in layout for comparison. Leave Keel's default and the
ordinary production line unchanged.

The [cost comparison](research/darn-cost.md) reverses at a 4 KiB
charge per index block per call: 9.2% **more** total traffic.
On this mix even free selected index reads and one 4 KiB write
per changed page miss the entire 8 GB/s planning envelope at
180,100 decisions/s. Neither a better change predictor nor an
input cache alone solves that case. This is a conditional screen,
not a hardware measurement. [Replay the evidence](research/darn-replay.md).

**Question tested:** can changed nodes from different paths share
the same physical write and verification, yet remain individually
readable, replaceable and reclaimable? Keep the same transaction
groups, proof, stable pins and bounded recovery. Give whole and
sparse controls the same read sharing. Unlike a [sealed payload
pack](packed-unit.md), one member can change again while the
rest stay live. Unlike [indexed checkpoints](indexed-checkpoints.md),
pay for reclaiming the old containers. Test the case where all
but one member of every group move, then repeat across growth.
Stop if locating survivors, verifying them, moving them or keeping
their old storage breaks the joint budget. Do not assume
[a free directory](research/selvedge.md) or extend the eight-decision
recovery window. No production decision depends on this result.

### Prior decision: share index syncs in Keel

**Keel now supports shared index publication.** [Weft](research/weft.md)
reused pairs of slots, writing only the inactive side until the
checked root changed. On the same 771 decisions, index file syncs
fell from 3,837 to 486. All counted syncs including payload,
control and directory work fell from 6,686 to 2,819. The compact
loose control separated the effect of smaller pages from sharing
syncs. The second slot costs capacity. Neither slot supplies
independent custody. Keep both modes opt-in.

The [address check](research/weft.md#what-stopped-the-first-allocation-design)
excluded 32-bit bank numbers before two days of target arrivals.
Keel uses 64-bit bank numbers and bounded offsets within each
extent. At the 2 PB planning checkpoint even perfect occupancy
still needs billions of these extent files, before counting state.
Changing the address width was necessary, not a scaling solution.

The [Weft comparison](research/weft-replay.md) left open which
index bytes could remain unchanged without a growing replay chain.
Darn tested that question against the same paired publication path.

### Prior decision: integrate the first Keel engine

**Keel is the new integration baseline.** [Use the Rust engine](keel-engine.md)
on fresh local data, not a production directory. It runs guarded
transactions and writable forks against its own persistent authority.
One selected root covers decision positions, exact retries, version
paths, branch feeds and durable consumers. The ordinary engine is
still the semantic control and the only production source line.

The [first run](research/keel.md) kept the original cursor through
growth to 257 packs, four relocations and encoding changes. The last
retry went from [Rollover](research/rollover.md)'s full scan to six
index page reads and one pack. A move replaced just the placement
path and two data copies. Publication and retirement survived
process exits; the trusted filesystem and exclusive owner remain.

**Keep the separation, not the per-page file bill.** The first small
history paid about 19.5 kB per decision in control and index writes
alone. A faster codec cannot establish a path to all nine goals.
The question was whether [fused publication](fused-publication.md)
can replace multiple file installations with a bounded, durable group
of changed paths, **without** rotating a full catalog or replaying
the history. Compare the same actual Keel and ordinary transactions,
give the control equal grouping, and price read amplification, proof,
retirement, rollover, stale or corrupt paths and replacement after
loss. Stop at an incomplete outcome, unbounded catch-up, ninth
unresolved decision or unaffordable joint cost. No production change.

### Prior decision: shared writes and local retirement

**Group the new names. Keep their original decisions independent.**
[Needle](research/needle.md) put three additions from unrelated full
pages into one new page. After dropping and reloading the route, 107
hits needed 107 membership reads; two populated misses needed two
and no outcome reads. A checked [17-bit test](research/twine.md)
keeps the old names reachable. This is not a bound on lookup CPU:
a miss crossed 128 redirects using only two test coordinates.

**Stop repacking the whole local base to retire those rules.**
[Loom](research/loom.md) found exactly how far staggered retirement
can go in a relaxed schedule. At 2 PB every tested literal layout
with an eight-byte rule fails either RAM or transfer, even granting
direct reads. [Selvedge](research/selvedge.md) also found why the
cheapest-looking one-week case fails: it uses more than the shared
day of waiting. A hypothetical smaller locator leaves 31.46 MB/s
on [the two profiles](research/selvedge-tiers.md) at 512 B before
paying for access to the proofs. A separate exposed probe per
admission or 4 KiB random reads each remove that margin.

**Question tested:** can a verified, bounded rewrite of routing
information leave most membership pages in place? Use the negative
page already obtained at admission or evidence already needed for
audit only if it covers the right version at the right time. Compare
the static [flat page labels](research/prefix-route.md) with the
current forward rules. Unlike [permanent run labels](research/run-labels.md),
allow paid moves where necessary; [Youngest](research/youngest.md)
already rules out promising never to move. Account for distinguishing
old placements, acquiring proof, replacement after loss, order
rollover and the next growth cycle. Stop on a stale negative,
lost position, ninth unresolved decision, accumulating unpriced
state or a failed optimistic bill. [Replay](research/needle-replay.md).
Production unchanged.

### Prior decision: authoritative boundaries and protected output

**Keep the boundary shortcut, not the assumption that promotion saves
a write.** [Tenon](research/tenon.md) answered an exact boundary
hit without its leaf body. All 107 old decisions remained accessible
by position. But demoting a boundary moves its position as well as
its name. Seven changes grouped together touched 460 logical bytes
versus 444 with a duplicate key. [Lintel](research/lintel.md) also
found that returning positions from memory raised the minimum
non-excluded leaf width from 29 to 38 for the 32-bit prefix case.

**Pivot from private leaf writes to shared protected output.**
[Rake](research/rake.md) rules out combining a week's moves into
one publication per path on the constructed schedule. Even one
512 B change per touched leaf per batch misses the 2 PB limit by
72.93 MB/s in [Apron](research/apron.md). The [tier breakdown](research/apron-tiers.md)
places protected hot decisions and mutable indexes on EBS or local
SSD, sealed online history on S3 or RustFS and disposable work on
NVMe. A full verified NVMe mirror with refill did not rescue the
4 KiB screen. These are planned workloads, not measured devices.

**Question tested:** can updates to unrelated paths share a sequential
protected write and still give a bounded, current lookup after a
cache loss? Compare a paid position read, duplicated key and exact
boundary hit. Granting fully pooled change bytes leaves about
70 MB/s at 2 PB before the lookup and proof costs it introduces.
Unlike [Inlay](research/inlay.md), don't require the new entries
to fit alongside the old ones on a small fixed set of pages. Unlike
[per-batch conversion](research/landing.md), require a bounded
way to retire the changes while still serving and replacing storage.
Charge reads, requests and transfers on both profiles. Stop on a
stale negative, lost retry or position, ninth unresolved decision,
growing lookup chain or unpaid recovery. [Replay](research/tenon-replay.md).
Production unchanged.

### Prior decision: prefix factoring and separator renewal

**Keep the exact prefix, not a second copy of every changing cut.**
[Spool](research/spool.md) reconstructed 128-bit names from a scoped
32-bit prefix and the remaining 96 bits. All 107 decisions replayed.
The index widened one owner while another was offline, without
rewriting earlier answers. But the checked file still replaced an
entire owner, and the 112 B miss projection needed another 864 B
of header and proof.

**Pivot away from uniform slot packing.** [Heddle](research/heddle.md)
shares transfer lines. [Fret](research/fret.md) shows why increasing
prefix width can cost far more leaves than the shorter keys save.
Even without directory writes, [Notch](research/notch.md)'s best
exposed 2 PB price misses by 2.68 MB/s after the exact routing
screen. [Welt](research/welt.md) gives away movement input and
degradation, permits arbitrary bit layouts and credits all padding.
With a separate literal minimum updated on every move, the uniform
seven-transfer rule still misses by 1.85 MB/s. Selective padding
or reuse of old parity changes that test. No blanket exclusion.

**Question tested:** can the directory's separator be the authoritative
membership entry for that boundary, rather than a copy? Compare
against [Shuttle](research/shuttle.md) and the best factored layout.
Moving a minimum into the route also moves its ordinal, proof and
recovery responsibilities. Charge demotion of the old minimum,
new leaves, every miss and the path for old and new positions through
repeated expansion. A valid path still isn't
[complete coverage](research/crossbar.md). Stop on an ambiguous
negative, stale permission, ninth unresolved decision, unbounded
repair or a failed optimistic joint bill. No new hardware or
production decision. [Replay](research/spool-replay.md).

### Prior decision: bounded movement and routing space

**Keep the checked move, not the full selector.** [Shuttle](research/shuttle.md)
moved one record at a time toward a vacancy. It could answer a miss
without reading a position or outcome. All 107 old decisions replayed
after reopen. But eight long carries wrote 576 B of existing slot
data and 13,200 B of selector and journal. The bounded file format
still stops at 512 positions or earlier.

**Pivot away from tuning leaf size and radius.** [Pitch](research/pitch.md)
showed that almost the sparsest reachable index can still force the
longest carries for a whole week. [Small transfers](research/thimble.md)
recover some bandwidth, but a [resident sorted route](research/cleft.md)
can cost more than all available memory. [Clamp](research/clamp.md)
put both demands on the same inputs. Under the isolated seven-transfer
rule at 2 PB, a direct name scan permits at most 18 slots per leaf
and even a flexible monotone route needs at least 19. The best
remaining price misses by 5.19 MB/s **before** extra verification,
ranking and movement reads. This isn't an exclusion of other updates.

**Question tested:** can the route supply part of the exact name,
instead of paying for the same bits in the route, every slot and
every changed transfer? [Inlay](research/inlay.md) factored a public
prefix but [Ballast](research/ballast.md) exposed fixed-home pressure.
Keep adaptive intervals within a prefix, or pay for the way out of
a crowded range. Compare against the full-name scan and the 96 B
ordered answer. Count empty and singleton ranges, alignment,
adversarial gaps, proof replacement, position-width transitions and
every extra probe. Retain a usable old event source throughout.
Stop if a partial name could certify a false negative, an old reader
can release a stale result, or even the best joint price fails. Do
not spend one final hot day each week. [Replay](research/shuttle-replay.md).
No change to production.

### Prior decision: causal addresses and saturated alternatives

**Keep the logical position, not the original physical choice.**
[Rivet](research/rivet.md) issued half an ID at ingest and filled in
the other half at the original position if membership later moved.
All 107 outcomes survived. Taking an open slot first cut written
bytes by 14.6% on the fixture. On [other feasible inputs](research/vise.md)
both rules had to move half the old choices. No predictor using
these actions can promise otherwise. Do not confuse a single
correction per position with a single write per correction sector.

**Pivot away from one immutable sector per public endpoint.** At
36 slots, a common alternative can be full even when the other
endpoint has only 19 old entries. On [that input](research/ballast.md)
every cold arrival forces its own write. Even with free reads the
2 PB screen misses by **77.20 MB/s**. This failure needs neither a
bad placement choice nor an old-handle correction. A 96 B ordered
answer avoids inverse repairs but [does not pay for coverage](research/ballast-service.md).
The 10 PB proportional allowance is not a substitute for the floor.

**Question tested:** can many independently checked membership changes
share a protected write **without** searching another accumulating
layer on a miss? Compare against a self-contained ordered answer
and the sparse two-choice control. The changed fact since
[Line Share](research/line-share.md) is a 14 B member rather than
24 B, with an explicit second candidate and paid replay. The optimistic
391 B ceiling per changed leaf omits discovery, proof and every
probe. Model the actual aligned transfer, occupancy, old parity,
corrections, readback, coverage renewal and repeated replacement
before any device work. Require a route for overfull components and
format transitions with no change to the logical source. Stop on a
stale or incomplete negative, ninth unresolved position, unbounded
retirement or a failing joint price even with the best action.
[Replay](research/rivet-replay.md). Production unchanged.

### Prior decision: sparse writes and inherited addresses

**Keep shared writes for sparse owners.** [Inlay](research/inlay.md)
let several identity prefixes occupy one sector while retaining
exact lookup by name and by replay position. All 51 earlier handles
survived a prefix split without changing the ordered answers.
Membership writes fell from 47 to 24, but total writes fell by only
1.9%: a whole small directory still moved. Don't extrapolate that
directory or its full split scan.

**Change the two-page constraint before tuning the packer.** With
43 members on at most two 28-slot pages, an owner needs at least
15 slots on both. Two such owners cannot share. On [a fixed 2 PB
input](research/crowding.md), even free lookup, free proof and the
cheapest separate protection of old and new bytes miss by 14.29 MB/s.
More than two billion original owners must escape that constraint
before the bound stops excluding the design. This is a constructed
load, not a claim that all prefixes fill together.

**Repartitioning also has an information cost.** Under [two-sided
routing](research/tandem.md), even unrestricted mixed placement can
need more than 2,048 GB at 2 PB. This holds for some assignments
within groups of 1,400 names when a name nominates two pages and
its old chronological handle nominates one. It doesn't require run
labels or fixed leaf boundaries. A hint chosen using the final sorted
set works on small cases but spends information unavailable at ingest.

**Question tested:** can a handle issued from information available
now stay useful as later arrivals force splits? Compare the late
choice with a causal one and a paid adaptive read. Price old-handle
translation or rewriting, proofs of exact absence, the worst number
of contacts and how much of the directory changes per publication.
Keep [linked reads](research/dogleg.md), both replay directions and
all other joint duties. Do not assume another probe on every miss is
free. Stop on a stale retry, unavailable selection read as absence,
a ninth unresolved decision, an unbounded correction chain or debt
that cannot be retired while serving and replacing storage.
[Replay controls](research/inlay-replay.md). Production unchanged.

### Prior decision: local switches and linked reads

**Keep the local handoff. Change what must be read and written
for each update.** [Bobbin](research/bobbin.md) published a change
while a different routing region was inaccessible. That other region
refused lookup, not a false absence. All 107 generated outcomes were
recoverable by name and by position after relocation. A stable slot
let the ordered answer shrink from 104 to 88 B. Losing the name
plane can now block ordered recovery; both directions need protection.

**Two reads are not the same as two independent failures.** At the
[changed cold price](research/recompose.md), a directory and its
child can both be paid for in the dense model. [Rotating the child
placement](research/dogleg.md) inside the parent's triangle cut the
worst lookup from six sectors to four. At 2 PB this leaves 14.13 MB/s,
compared with 0.91 MB/s at the best independently placed control.
These margins do not include updating the upper selection proof.

**Don't optimize another whole-region rebuild.** Even with free
route state and no separate lookup charge, [old input](research/toll.md)
alone with the first checked output can put the 88 B design over
budget by 7.42 MB/s on a fixed input, or 130.95 MB/s with feedback.
Conversely, even **without** that input, dispersed fixed-owner
updates to a [directory and child](research/dogleg.md) required
93.36 billion output pairs against 35.00 billion affordable with
free probes. These are distinct stresses, not a sum or a forecast.

**Question tested:** can updates to unrelated owners share a physical
write without making a lookup search an ever-growing list of changes?
The proof must let the publisher verify just the changed inputs and
the reader check exact coverage at the selected cut. Keep flat labels,
linked placement and reversible answers as controls. Count the cost
of making changes discoverable, integrating them into the next
generation, surviving lost or stale ownership, and releasing old
paths while another batch arrives. Require the same temporal, search,
replay, erasure and protected-ACK obligations. Stop on an unpaid
backlog, hidden full scan, false absence or ninth uncovered decision.
An 8 B handle isn't an expansion plan: test remapping before the
first width limit without changing a logical cursor or retry.
[Replay controls](research/bobbin-replay.md). No production pin change.

### Prior decision: the size of a publication

**Change how much of the index must switch at once.** The
[prefix route](research/prefix-route.md) moved 64 of 107 generated
decisions to permanent pages without moving their answers. All 76
negative lookups used one membership page and no outcome data.
But a flat page map was smaller even on skewed input. More importantly,
changing just one region still required checking every member and
writing the entire root. Keep the checked front, explicit empty-region
proof and inactive-slot handoff, not that publication cost.

**Don't train a calendar selector.** Even letting a planner see all
future arrivals, [one settlement](research/ferry.md) into consecutive
permanent batches needs a growing route. At 230 cold days, even the best
tile width needs at least 2.763 TB for two complete global prefix maps
during a switch, before in-tile addressing. At 1,156 days even an ideal
single copy needs at least 5.654 TB. This is a limit on these layouts,
not on adding hardware or retaining the event source.

**Distinguish peak work from average work.** At the [mature 2 PB
price](research/landing.md) a drained calendar needs at least one
10–12 day batch to keep the ideal route in memory. Under exposed fresh
probes with temporal work, the week of a synchronized conversion can
pay for at most 8–9 days. Direct access changes that comparison.
Smooth turnover leaves 0.79–6.23 MB/s for everything omitted; it
does not prove a schedule. Don't spend that margin several times.

**Question tested:** can the database replace and verify a bounded part
of its routing state while continuing to serve and grow the rest?
Require an explicit limit on the overlap, construction input, durable
coverage and deferred work, including skew concentrated on one region.
Compare with flat page labels and smooth turnover on the same bill.
A different [temporal projection](research/clock-page.md) matters only
if it demonstrably shares an already necessary verified read while
preserving sparse recorded and effective cuts. Do not remove a duty
to fund a different one. Preserve the [earliest cursor](research/rollover.md),
branch isolation, exact retry and checked retirement across the next
expansion, loss and format change. Stop at a false exclusion, a ninth
unresolved decision, a hidden full-history walk or unfunded debt.
[Replay controls](research/ferry-replay.md). No production pin change.

### Prior decision: placement choice and rewrite obligations

**Keep batching, change how a placement is remembered.**
[Unordered membership pages](research/shoal.md) let unrelated
requests share a write. Every generated cold lookup examined one
index page; the 76 misses needed no outcome bytes. But the tested
per-shard maps alone exceed the 2 PB memory allowance. Making shards
smaller shortens labels and leaves fewer opportunities to fill a
page before the front is full.

**Do not optimize the same flush rule.** For the [online game](research/thinnest.md)
the fullest-shard rule is already worst-case optimal with one fixed
destination. At the optimistic one-copy memory threshold it guarantees
three first placements per output. Direct pricing needs five;
the exposed tariff needs seven. Four possible destinations chosen
only at flush can guarantee nine **if routing is free**. Two fixed
choice bits per retained name reduce that to three at this budget.
This is a controlled stress case, not a forecast.

**Allow paid index rewrites, not history replacement.** Even without
fixed shards, the [age bound](research/youngest.md) forces repeated
index writes for some arrival orders. That does not require rewriting
event bodies, renumbering positions or changing the event source.
Account separately for work over a lifetime and the work due during
the next loss. These rates cannot be added together.

**Question tested:** can the choice and local page be encoded together,
or can flexibility be limited to recent names with a funded path to
permanent placement? With four choices and the tested local-width
charge, the exposed case leaves less than 0.518 extra bits per old
name. Require a constructive update rule, not a static fit. Price
the transition from recent to old, authorization, old pins, route
and seal renewal, adverse demand and repeated expansion. Stop on
false absence, hidden full-history recovery, unfunded rewrite debt
or a ninth unresolved position. Retain the [independent controls](research/shoal-replay.md)
and the existing protected-service gate.

### Prior decision: separate membership and custody

**Keep exact membership separate from outcome storage.** The
[file test](research/slot-files.md) resolved 76 misses without
reading a capsule. A read-only decision invalidated a pending miss
without advancing either event feed. Keeping the correct keys and
ordinals was not sufficient: a misrouted member can become invisible
even when all page digests verify. Check range boundaries, coverage
and current authority before trusting an exclusion.

**Place the two workloads differently.** With dense updates the
[repair comparison](research/spoke.md) favored ten spokes on rarely
read outcomes and triangles on the mandatory lookup. That saves
37.18 MB/s against the joined 2 PB control. It is not a general win:
the [price reverses](research/slot.md#a-different-update-unit) under
the tested higher retry tariff. Hold placement fixed across losses
and measure actual hit demand before choosing a code.

**Pivot from isolated changes.** With one paid cold probe per fresh
request, even a 24 B mutable entry in place of a 128 B receipt did
not fund sorted 512 B renewal at 2 PB. Neither did changing every
entry independently on [aligned 32 B lines](research/line-share.md)
when the additional temporal read and audit were charged. Do not
train a different layout selector for the same alternatives.

**Question tested:** can a bounded batch place unrelated membership
changes together and still prove an exact negative without another
sector on every new request? Compare the [detached control](research/slot.md)
and checked recent labels. Account for the mutable front, split and
spill, routing state, capsule integrity, old generations, repeated
rollover and repair. Force uncooperative arrivals, an exhausted
buffer, a failed handoff and a read-only decision at the same feed
head. Stop on a stale negative, ninth unresolved position, hidden
history walk or a transfer bill that cannot cover the other goals.
The per-leaf route and per-sector seals in the file model still
grow with age. No change to the protected vote or production pin.

### Prior decision: change which bytes move

**Pivot: a local split is not necessarily a cheap update.**
[Keyspace](research/keyspace.md) eliminated the arrival-day search.
The generated file-backed index split 16 leaves and returned the
expected decisions through loss of one home and any two storage
roles. But keeping complete receipts in sorted four-slot sectors
can scatter the next week's inserts across too many different
pages. Even with all receipt queries free, ideal scheduling and
the best of 961 placements, the adverse 2 PB screen needs at least
8,000,792,806 B/s against 8,000,000,000. This is a conditional
exclusion, not a system capacity limit. In particular it does not
exclude a separate key dictionary with unordered receipt packing.

**Question tested.** Can a small, independently
updated membership record locate the original decision or certify
an exact negative while immutable outcomes are still written in
dense append order? Give the control the same addressing, batching,
placement and caches. Compare the [sorted split](research/keyspace.md),
the [base plus recent labels](research/run-labels.md) and a
complete directory. A pointer is not a receipt. Charge the separate
read on hits, exact fallback for ambiguous misses, index protection,
update granularity, growth and replacement. Stop on a stale answer,
hidden directory, ninth recovery position or unfunded work. Do not
train another page scheduler to choose among excluded layouts.

**One budget for lookup and renewal.** [Adaptive clock pages](research/clock-page.md)
could name the right temporal selector without a resident vector.
One extra direct sector per point plus just one monthly audit of
the auxiliary pages already misses at 2 PB with 3× ranges. Using
free receipt checks, the most favourable global ordering bound and
the best placement for those costs together gives **8.118 GB/s**
before charging navigation installation or search. Do not add the
two standalone shortfalls; the underlying bill is paid once.

**Keep logical progress independent of physical borrows.**
[Path leases](research/path-lease.md) let four readers retain their
14 superseded pages without holding the other 175. A lagging cursor
replayed a whole three-member transaction across a lost ACK and
reopen. The tested state writer still rewrote 783,869 B over 247
saves. Count the incoming height when reserving staging space.
Require recoverable incremental journaling and positive reader
fencing, not a timeout, before claiming live reclamation.

**Give physical parallelism to the incumbent too.** In the
[striped vote comparison](research/stripes.md), a majority for
each fragment did not imply two complete voting sites. The
joined log could use the same lanes without the extra selection
record. Keep that control, not independent fragment publication.
This does not rule out parallel execution. The [physical service
gate](#multi-pb-decision-require-a-matched-durable-service) is
unchanged.

**Keep exact score grouping, change its maintenance.** For one
eight-row page [score bands](research/score-bands.md) parsed eight
of 41 repeated-term matches. Distinct inputs required inspecting
23 groups; a denied tail could require all members. Rewriting a
growing group and checking every old snapshot at startup do not
meet the open-ended requirement. An immutable application pin
must not turn a missing override into permission to serve an
earlier version. Keep the [replay and counterexamples](research/second-growth-replay.md).

### Prior decision: separate position from request identity

**Keep logical positions independent of storage generations.** The
[R6 rollover trial](research/rollover.md) grew from one to 257
immutable units. The original pin and cursor still worked after
replacing the first unit in a different format and retiring the
old path. A known position needed one path; the last request ID
still scanned 257 units. Neither a bigger counter nor a small
root alone solves open-ended operation. Require a way to reclaim
unreachable metadata without dropping live readers or pinning an
unbounded list of old generations.

**R2 pivot: stop inferring permanent placement from the arrival day.**
[Member-only labels](research/run-labels.md) preserved exact retry
answers on the small fixture. But at a fixed probe count the
worst-case information per opaque ID grows with the number of
independent immutable runs, even without charging the page address.
The 2 PB screen permits two direct probes; even a single resident
map for two candidates needs at least 3.071 TB against 2.048 TB.
Neither a perfect predictor nor more training can avoid this under
the same assumptions. Paying for more resources is legitimate;
name the growth rate and who has to keep the state.

**Question tested:** can request-key partitions split independently of
event packs, so the receipt itself or its exact exclusion evidence
is reached without figuring out which day the key first appeared?
Compare a storage-side partitioned directory, checked filters and
the best base-plus-delta route. Do not duplicate all event bodies or
assume free local RAM. Challenge skew, a stale split owner, identical
IDs on unrelated branches, a read-only decision, lost ACK, old
subscriber and a replacement while writes continue. Charge growth,
publication, adverse misses, rebuild and reclamation, including
the first split beyond each fixed-width limit. Stop on a hidden
full-history pass, false absence, ninth unresolved position or
unfunded obligation.

**Parallel handoffs.** [R4](research/page-colours.md) rules out
free one-page access on both time axes for arbitrary histories.
Charge its route and R2's together, or test a paid adaptive lookup.
[R5](research/rank-bridge.md) showed how exact suppression and
corpus correction can join two indexed parts; it did not bound dense
queries or incremental extension. Do not re-run a local top-list
merge. R1 and R3 still need a [matched durable path](#multi-pb-decision-require-a-matched-durable-service).
R7 should screen opportunities for automatic movement and renewal,
not learn to certify a miss. These are separate bounded studies,
not a single deployed architecture.

### Prior decision: bound the work of ruling out an old request

This earlier **R2** decision is not a prerequisite for R1 or
R3–R7. Use the same authoritative decision order, failure boundary
and shared resource budget when combining results.

**Pivot.** [Folio](research/folio.md) moved selection and retry
records into the immutable archive. Using different storage pairs
for different parts of an answer limited one degraded point to five
sector reads instead of nine. Separating the pairs used for point
reads from those used for receipt checks reduced the worst joint
price from 8.078 to 7.895 GB/s against 8 usable at 2 PB. Keep that
control. It assumes sixteen independent cold domains, full pages,
free addressing and no search work; the actual files were sparse.

**Stop whole-run scheduling.** Even giving away compaction inputs
and ignoring the previous archive, the cheapest seven-day plan
cost 111.97 MB/s against the remaining 105.18. The tested one-page
history also failed on a seventh version for one key. Do not assume
the file's two seeds or a complete resident directory can serve
arbitrary histories.

**Question tested:** can the durable history maintain
an exact *set of possible locations* for each opaque request, rather
than searching every immutable run or rebuilding old receipts?
A routing structure need only include the correct location for
members. For nonmembers it may name an arbitrary candidate, but
absence requires checked coverage and a real negative at every
candidate. An omitted member is a correctness failure. Compare a
compact retrieval map, safely checked filters and a partitioned
directory against [the offline trade](research/folio.md#the-weekly-bill-for-proving-a-miss).

First bound the price of a growing route. Avoiding 103,108 ppm of
the additional lookups would close only the optimistic weekly
shortfall. Include the whole older prefix, publication, mutation,
proofs, fallback under adversarial misses, recovery and cost of
the route itself. Challenge the choice with mixed branch IDs,
non-writes at identical feed heads, missing or stale routing bits,
revocation and one more group with an unresolved older position.
Stop on a false negative, hidden directory, unbounded rebuilding,
ninth recovery position or no joint margin for the other goals.
Keep historical points, deep keys, late times and the [physical
gate](#multi-pb-decision-require-a-matched-durable-service) in the
same design. No model may certify absence.

### Prior decision: move historical selection out of the serving replicas

**Pivot.** [Independent custody](research/triad.md) separated payload
movement from serving-home replacement. Eight passes over a generated
history answered the ordinary branch pins, ranges and retries across
joint home and storage loss and repair. But the open directory was
doing real work: 22.08 MB of file reads for 543 kB of point bodies
plus the outcome probes. Giving an incomplete root authority returned
version 18 instead of 27. A correct location is not evidence that
no later version exists.

With four complete serving directories, [all 156 cases](research/triad-service.md)
missed the shared budget after charging readback. Even unlimited
independent cold sites and free cold repair leave room for only
24 extra bytes per committed update on the private 1,800+1 frame
at 2 PB, assuming direct access after one storage loss. The file
locator costs 48 B. Stop tuning this code, adding sites under that
assumption or predicting the direct source. Keep the exact directory
and [indexed append](research/resident-history.md) as controls.

**Question tested:** can an immutable part of the history
carry its own exact selection and retry evidence, so that each serving
home needs only a bounded current root and the protected recent
decisions? Compare [D018's archived metadata](research/repair-018.md),
the [cross-generation directory](research/directory-order.md) and
a co-located, checked answer path. Give every control the same
placement, caches and readback. Do not assume a known ordinal, a
complete oldest-to-newest scan, or a permanently resident index.

Start with the [joint price](research/triad.md#why-test-a-different-directory).
Even a favorable sixteen-domain planning case leaves only 406.4 MB/s
for omitted work at 2 PB. Test selection and proof traffic first.
Try an arbitrary late key and branch pin, a retroactive update, a
deleted winner, and an exact retry after a non-write at unchanged
feed heads. Lose the common serving home and a storage role, then
withhold another helper. Require current authorization, proof of
absence and usable coverage without replaying a ninth decision.
Stop on a hidden full directory, unbounded maintenance or an extra
read that consumes the margin. The [physical gate](#multi-pb-decision-require-a-matched-durable-service)
and all joint limits remain open; no sixteen-site deployment is assumed.

### Prior decision: separate historical custody from serving homes

**Pivot.** The [first-change experiment](research/freeze.md) split
history across two surviving sites. A point before a key's first
change during an outage can still use its original home. Later pins
can use the replacement, given complete versions and checked routing.
The reopened files matched the ordinary store before and after
restoring both copies. This did not establish continuous admission.

Compressing a common grant by switching many keys together forced
old winners to move. For arbitrary balanced schedules of 10,200
independent changes, even 12,800 copies and 20,736 routing bits
cannot guarantee a single direct contact when the key and pin are
both chosen later. A target-aware directory escapes that bound.
If the common site is permanently lost and both survivors need
complete copies, even perfect reuse of early transfers only changes
**when** the base and suffix must move. Stop tuning the grant.

**Question tested:** can the old payload stay in an
independently protected, immutable tier while only compact version
references change serving homes? Keep fresh transaction bodies and
outcomes in the protected append; do not assume the new tier can
protect an unknown input ahead of its choice. Compare a target-aware
directory over full copies, direct resident records, and resolving
the exact version at the current read barrier with direct delivery
from its retained location. Charge every extra address lookup, read
and link, including the barrier's own routing and recovery.

First try to break the transition between hot and retained authority:
lose the common site and one declared storage dependency, hold an
old branch pin, revoke access and replace a location during a read.
An absent body cannot become a negative or revive its predecessor.
Require independent survival, exactly one current authority and
bounded handoff without charging the same repair reserve twice.
Use [D018](research/repair-018.md), [D076](research/choice-076.md)
and the [physical gate](#multi-pb-decision-require-a-matched-durable-service).
Stop on a hidden copy, an unavailable required path, a ninth recovery
position or no paid advantage over the control.

### Prior decision: pay for a predictable surviving location

**Pivot from mutable shadows.** The [address experiment](research/anchor-rank.md)
could reopen two voter files without rebuilding an owner map.
But an allocator restarting at the last *selected* number plus one
exposed an abandoned write in every loss case. A protected writer
term prevented reuse in the model. Repeated overwrites of one
colliding key left a direct current answer after 4,096 changes;
the 33rd distinct 472 B key overflowed a bucket. A genuine old empty
slot could also hide a committed key if non-rollback failed.

The compact directory moved work to scattered writes and two-site
reads. Even a single responding-pair change can require one bit per
independent target to pick the sole surviving holder without a
lookup. A common 2,560 B grant cannot do that for 65,536 targets.
Do not tune that layout or train a predictor to certify the address.

**Question tested:** can we keep a predictable serving
home without waiting for it on every commit? Separate which sites
order an update from where the reader normally expects its installed
record. Give the control a target-aware directory and the same
background repair. Compare fixed placement, a third complete copy
and a bounded set of departures from fixed placement. Count the
cost of *making* the assumption true, not just encoding exceptions.

Withhold one home while changes cover distinct keys, then return it
and lose the common responder. Demand a current retry, old branch
point and range miss. Distinguish retained readable authority from
undelivered hints. Charge every transfer, rewrite, replacement and
revocation before reusing a home. Stop on an unbounded backlog,
forced global wait, hidden extra contact, or loss of the eight-position
recovery guarantee. Require a credible absolute path over the
[physical control](#multi-pb-decision-require-a-matched-durable-service)
before engineering a routing service.

### Prior decision: separate serving lag from recovery

**Pivot.** [Selective delivery](research/delivery.md) reduced 884
all-owner deliveries to 170 addressed updates on a generated branched
history. A common grant listing only unconfirmed installations let
the reader choose its target later. It did not beat the simpler rule
of attaching the necessary position while routing a known request.
Neither eliminates the authority's per-owner state. A small grant
does not imply a small recovery.

Keep the [mixed-prefix test](research/delivery-takeover-protocol.md)
and the [pre-admission rule](research/delivery-admission-protocol.md).
One old gap and eight later, already installed decisions need not
mean nine missing positions. But even one gap leaves room for at
most seven more, not another full group. With 64 offers, the gain
from tracking distinct missing positions vanished at the existing
width of eight. Do not promise future installation, count a live
return as durable, or shrink the group without repricing it.

**Question tested:** can a missing projection be only
a cache miss, never a recovery obligation? Make the selected record
directly usable at its original sites *including the routing state*.
Compare a complete copy-on-write directory, the joined indexed
append with per-owner markers, and an order in which each affected
owner's next address is reserved **before** the decision. A reserved
location cannot imply commitment. Charge abandoned reservations,
cross-owner closure and the cost of finding the selected address
after the publisher and one site are lost.

First discard every volatile tail and all optional projections.
Require a checked, bounded path to a current retry and a prior value
behind a long run of unrelated edits on the same owner. Include
range absence, a branch pin, permission changes and movement; a
record pointer alone is not a complete answer. Try to break the
very first vote of the next eight-position group. Stop on a hidden
directory rebuild, an unbounded chain walk, a ninth position or
no advantage over the paid control. Keep [D071](research/native-071.md)
and [resident history](research/resident-history.md) as prior work,
not new evidence. No physical or production admission.

### Prior decision: make complete coverage affordable

**Pivot from locating the bytes to proving which updates matter.**
The [crossed layout](research/crossbar.md) matched an ordinary
rectangular partition. Across 2,627,625 balanced four-bank layouts,
the best worst-case line width was two. That exceeds the fixed CPU
reservation for replacing a predecessor transfer. This concerns
fixed sets of owners for dense independent payloads, not points
with an already trusted per-version directory.

An exact retry already supplies the original input. With events
partitioned by entity and decisions by request, an indexed point
and an outcome each took one bank in the file experiment. That
moved work to up to four banks per publication and all four for
replay by position. A verified local version at 18 missed another
bank's version at 27. A read-only decision changed a previously
valid request miss **without advancing either event feed**.
The prototype binary proofs also failed the 2 PB capacity screen.
Do not tune that encoding or train a predictor for this layout.

**Question tested:** can an ordered stream of decisions
tell each owner exactly which updates it must have, without sending
every decision to every owner or making the reader fetch a second
global directory? Compare a transactional copy-on-write directory
and full ordered fan-out against publishing a compact record of
changes to owner streams with the decision itself. Give all designs
the same storage-side execution and caller-verified retries.

First try two histories with identical local observations but different
required answers. Withhold an affecting write, a rejected request,
a range invalidation or a policy change during reassignment. Include
an idle owner, an old branch pin and a lost participant. A stale
positive or negative ends the design. Count refusals against service.
Require an advantage over the simplest equivalent control after
charging the writer, verification, recovery, replay and renewal at
the 2 PB floor. Keep current fencing, matching majority application,
the eight-position recovery limit and the
[physical gate](#multi-pb-decision-require-a-matched-durable-service).

### Prior decision: leave history at the original sites

**Conditional, not an engine selection.** The
[resident-history comparison](research/resident-history.md) changed
an assumption of the direct indexed append: a returning voter can use
the surviving installed record **where it is**, rather than paying
another protected installation. All 244,944 bounded recovery observations
stayed within eight unresolved positions with full access. Remove one
directed route and 272,160 of 489,888 observations lost direct access
to a selected window. This is not a count of real outages.

Sending a request ID to an already located storage site returned a
checked directory and input together for 96 retained probes. A second
caller round for the largest input missed every finite rate tested.
One reply left **323 ns at 16 GB/s or 1,316 ns at 32 GB/s** for all
additional work at the conditional 16 µs protected startup. The test
did not measure those times or show that a general query fits one
contact. A proof of one window cannot establish global absence.

The [routing experiment](research/crossbar.md) removed the known-window
assumption for bounded point and request lookups, not the cost of
selecting and maintaining complete roots.

### Evidence from earlier approaches

**Pivot · don't optimise the last index turn or the validation tree.**
The [verdict experiment](research/verdict-window.md) tested composing
the effects of possible outcomes instead of serially interpreting
every guard. The only ideal-depth advantage in 48 cases was explained
by a cheap guess. It did not survive at eight positions. The valuable
distinction is between **checking a decision** and **knowing everything
that could invalidate it**. Omitting a shipping-range dependency made
a wrong checkout appear consistent even though the writes used
disjoint keys. The ordinary store caught the conflict.

Keep the missing dependency as a regression for any new transaction
architecture. A change that makes a previously empty range nonempty
must be detected even when the reader and writer use different views.
The [comparison](research/verdict-protocol.md) did not remove the
durable publication requirement or establish a scalable execution path.

## Production releases: a separate single-node decision

**Project boundary.** QoreDB Labs owns development, research and the
[source registry](source-registry.md). The separate `qoredb` project
owns release builds, qualification and operations. Compared with passing
a private executable, an exact VCS reference moves the build and its
provenance checks to the owner. A clean consumer must be able to resolve
and build the same source without a Labs binary. Stop on a missing
revision, changed inventory or divergent history. Reported regressions
inform test selection; they neither rewrite prior results nor change a
gate. A successful Labs check never approves a release.

Run the [paired change check](handoff.md) for both projects. Shared
interface drift, major notices, unresolved critical issues and production
regressions must reach the other owner without requiring the projects to
share a working tree. Routine new candidates do not move the production
pin. The measurement and approval requirements below are unchanged.

**P001 · release the ordinary store against its own operating envelope.**
The immediate need is a few terabytes. Start with a configurable
3 decimal TB target for the retained logical payload on one main
history, not the size of an import file or a claim about today's build.
Do not wait for distributed multi-PB qualification to prepare a useful
local release. Do not replace or rescore that qualification either.

The [reference release process](production-releases.md) is available to production.
The control is the existing Rust/Linux `qoredb` package, with the same
user, one local authority, sync-honoring storage and exclusive offline
backup. No experimental voters, external placement or cross-site
availability promises. Moving the boundary shifts risk to catalog
memory, full recovery, maintenance, backup downtime and restore space.
Treat a successful small regression as evidence to **stage**, not to
ship. Require a full source/restore comparison at scale, one matched
configuration and reviewed workload, predeclared limits, failure and
upgrade drills, security review and explicit human release approval.
Stop on missing evidence, an altered artifact or a failed bound.

### Production feedback: new stores versus existing history

On a fresh generated 10 GB store, production's paired P001 screen
reported **176.66 s** to a searchable head with an empty index prepared
first, versus **804.89 s** on demand. Preparation shifted work to commits:
the write phase was 5.5% longer, but there was no text backlog at the end.
Use prebuilding as the control for **new** stores needing ranked search.
It cannot fix an uncovered cut on a running store. The five searches per
arm did not establish availability while the index was behind. See the
[failure-mode check](verification.md#mixed-service-compatibility).

**Populated stores · pivot from pacing to handoff.** In the
[fixed-arrival comparison](research/backfill.md), neither online setting
established sustained full coverage. At 600 writes/s the 16-row, 1 ms
worker nearly drained the backlog but refused 83 of 96 current searches.
At 1,200/s short issue-to-ACK times hid 6–9 s scheduled-to-ACK p99.
Even the already covered control missed the faster write target. Keep
the two clocks, refused reads and outstanding demand separate.

**Live handoff · useful on the original workload.** The
[bounded refresh](research/handoff-live.md) caught up under continued
600/s arrivals in all four held-out comparisons, versus none for 16/1.
It replaced one overtaken batch per arm. First observed coverage took
4.76–5.76 s, with 3.46–6.49 ms holding the writer on the closing batch.
Current refusals fell from 183 to 40 of 256. Every post-handoff probe
succeeded. This is not uninterrupted availability: the initial gap
remains. The experiment ran in a test-only server, not the product.

**Dense handoff · pivot away from re-analysis under the writer.** In the
[byte-boundary comparison](research/handoff-cost.md), exceeding 8 MiB
by one decoded byte forced both workers to install only the first of
two transactions. Refresh analyzed that transaction twice. The writer
hold rose from 5.21 to 86.84 ms; scheduled write p99 rose from 6.66 to
73.07 ms. The 66.41 ms increase failed the 10 ms allowance. Both arms
met the 100 ms absolute checks. Stop at this pair; the exact-fit cases
establish correctness, not performance. No production source, operating
limit or scale decision follows from a test-only mechanism.

**Reuse · pivot from chasing the head.** [One extra read](research/handoff-reuse.md)
closed the exact-fit race in isolation without repeating analysis under
the writer. Both contended pairs met writer limits. But during the
93.625 ms preparation and subsequent wait, 62 new positions arrived.
The index served position 3, not the locked head at 65. Even when there
was room, a late publication kept the worker one behind for 32 turns.
Stalling writers until that preparation finished would have failed the
paired tail bound. Keep reuse as a cost control, not a closure mechanism.

**Read-path alternative, now tested in [R5](research/rank-bridge.md):** can a fixed prefix and an independently indexed
suffix deliver one exact ranked view without requiring a quiet instant?
Compare with a fully covered index, an authority scan and a prefix with
a bounded scan of the missing tail. At 62 missing positions a raw scan
already exceeds the eight-examination probe. First test the join, not
throughput: a suffix edit or deletion must suppress a prefix hit in
latest but not all-version search. A nonmatching change can alter the
score of an untouched hit. Require exact corpus statistics, global
order, ties, paging and old pins before and after reopen. Never mark a
gap covered. Stop on disagreement, hidden scans, lost ACKs or unbounded
work. Charge suffix construction, foreground delay, space and recovery
before any service claim. The initial backlog and production decision
remain separate.

## Multi-PB decision: require a matched durable service

**D077 · blocked on physical evidence.** The
[coupled service comparison](research/protection-077.md) exposed an
assumption in D076: the vote could take 16 µs only with much cheaper
durable work around it. A common 16 µs startup failed **all 96**
profiles. Even with free byte transfer, the strongest append permits
8,669 ns per operation. The fastest conditional queue designs still
need separately provisioned capacity and evidence of survival through
power failure and movement. Keep the direct indexed append as the
first control. No product or learned-policy change is admitted.

**D078 · replay implemented, physical decision blocked.** The
[interval verifier](research/intervals-078.md) accounts for 235,548
offered decisions across 56 direct outcome windows and four device-load
seconds. Holding the storage spans fixed and moving a reply one ns past
its deadline changed the verdict. A refusal and an unfinished offer
could not disappear from the denominator. All three inputs were
synthetic. No observed setup, promotion or qualification is claimed.

**Reopen the physical question only with a matched configuration.**
The next useful evidence is an independently inventoried capture, not
another invented service curve.

* Freeze one complete configuration: hardware and firmware, durable
  command semantics, routing, queueing, placement and failure groups,
  fencing, retention, shared loads, budget and test authorization.
  Preserve the independent inventory, binary and configuration pins.
  No implicit access to a live device or permission to interrupt power.
* The smallest timing falsifier is the indexed path on that same
  configuration. Measure 30,720 B predecessor installs, 24,576 and
  28,672 B votes, 2,048 B terminal proofs and busiest-device occupation
  at the actual offered load. Keep scalar and pending callers, missing
  responders and the whole joint intervals. Reconstruct every elapsed
  and busy interval, including refusals and incomplete work. Do not
  splice setups, infer tails from medians or sum unrelated percentiles.
* Before trusting a timing pass, require protected coverage after real
  loss, interrupted transfer and restart, changing authority and loss
  of the leader. Check that the alleged independent copies survive the
  declared failure. Keep the original restoration, growth, scan, audit,
  erasure, economic and reserve gates. One timing match is not
  architecture admission or any of the 49 product checks.
* Without that configuration and permission, keep this path blocked.
  Use the [replay contract](research/intervals-078-protocol.md) to
  challenge new recording methods, keeping synthetic cases separate.
  No new timing trial on the same local service. Reopen architecture
  search only for a changed dependency that can cross the coupled
  requirement, not another queue size.

### Why the protection duties were coupled

**D076 · stop reducing the last packet.** The
[recovery-channel search](research/choice-076.md) found a fixed
placement that halves the vote payload with two fragment confirmations.
It still needs a second protected completion and 4,992 B more hot space
than reserved. Even a menu containing every actual choice cannot
eliminate the fresh selection. Keep the joined log and its equivalent
staged options. Do not tune encoders, train on this finite grammar or
rerun the same persistence trial.

**D077 admission test, now exercised:** is there a physical path through
all of the binding constraints at once? Invert the comparison. Find the
minimum service and independence each architecture actually needs, then
challenge those requirements with evidence. No new default deployment.

* Compare the strongest single protected indexed append, a bounded
  failure-independent durable ingestion tier with continuous paid
  destaging, and a protected queue co-located with each serving voter.
  Distinguish a media acknowledgement from durable completion of a
  recoverable record and from majority application. Include the real
  dependent Reply, the urgent Guarded interval, leader loss during
  drain and simultaneous loss of all volatile or shared resources.
* Generate the surviving authoritative bytes at **every** handoff.
  Try to lose an ACKed decision by interrupting admission, migration,
  power loss or reclamation. A second tier buys no relief if its
  completion needs the original force, its only copies share a failure,
  or it transfers more than eight unresolved positions to takeover.
  Bound backlog, burst time to exhaustion and recovery while growing.
  A fully decided but undrained history still costs space and service.
* Require one consistent placement, not a collection of independently
  optimistic minima. Charge the extra copies, fabric, fencing, power
  protection, replacement, audit, exact search, erasure and 20% reserve
  over one growing domain. Keep the 450 GB/900 s urgent reservation,
  seven-day site replacement and 30-day audit. No inferred independence,
  no product claims from a device specification or synthetic trial.
* Stop before implementation unless the service envelope intersects
  defensible latency, capacity, failure and economic evidence. If
  evidence is absent, identify the smallest discriminating measurement
  and the named missing input. Do not respond by adjusting another
  validation constant or loosening the product gate.

### Why post-choice durability binds

**D075 · keep the comparison, pivot the architecture.** The
[obligation graphs](research/obligations-075.md) reproduce D074's
control prices without inheriting its totals. Protecting inputs
instead of outcomes won by 523 ns in **one of eight** resource
profiles. Two independent validators removed the advantage. Of 442
recipes, 100 fit a conditional price, 48 also covered independent
primary-state loss, none covered correlated loss. These are model
results, not measured service or an engine change.

The best complete price permits **18,894 ns** of protected service.
No choice in this grammar makes the earlier 646,641 ns local step fit.
Keep the simple paid shadow and both agreement objects as controls.
Do not train on this exhausted menu, tune the codec, repeat the same
flush trial or treat a smaller final record as a faster durable step.

**D076 admission test, now exercised:** can the amount or path of newly
protected information change the complete clock?

* Start from a real dependent caller, not a generated batch that is
  known in advance. Hold the protected prefix fixed. After the same
  observation, vary the choice among a predeclared alternative, an
  arbitrary unseen write, and a refusal following revocation. Include
  a retry after the reply is lost and a lost responder during transfer.
  Model what each surviving pair can actually distinguish; compare
  with the [earlier information bound](research/origin-015.md).
* Give the strongest joined log the same private preparation, parallel
  validators and protected staging. Compete with preinstalled
  alternatives plus a fresh selector and independently protected
  immutable fragments plus an exact order and coverage record. Generate
  the minimal **new** durable dependencies from indistinguishable
  histories, not a fixed list of extra message types. Separate bytes,
  number of serial completions and service time. Count abandoned
  preparation, identity, verification, revocation, recovery, admission
  debt and erasure. A digest or predicted caller choice cannot replace
  unavailable contents.
* For each design, first grant perfect prediction and free computation
  as an upper bound, never as a candidate price. If one unavoidable
  post-choice force already misses the whole dependent window,
  eliminate every route using that service. Require a distinct,
  falsifiable protected-service envelope before proposing a build.
  No claim that a different failure domain or device exists without
  evidence. Keep durable majority acceptance then majority application,
  current-term reads, exact retries, the eight-position union, the seven
  maintenance calendars and 20% reserve. No synthetic promotion.

### Why the scoring rule changed

**D074 · pivot the cost model, don't tune the winner.** The
[tournament](research/tournament-074.md) generated and tested
programs across all four proposed families. Of 182 distinct frozen
proposals, 104 passed the finite semantic and availability screen,
26 also had a conditional price, and 14 structural signatures were
outside the controls. None is a qualified database. The constructive
heuristic found ten such structures, the offline neural generator
four, including two that the other searches missed.

The audit found that D074's intact control plus surcharges could
not credit any further displacement of work. It could test whether
alternatives fit, not which architecture is ultimately cheaper.
In a [separate intervention](research/tournament-intervention.md)
11 proposals could still decide with current-state access paused.
A basic outcome control with the same access to shadow state kept
more margin. If backup and primary share the failure, all wait.
The 275 ns break-even difference for the basic shadow is a question
about service independence, **not** a measured saving.

**D075 admission rule, now exercised:** construct a cheaper complete
dependency graph rather than adding operators to an intact one.

* Start with obligations, not a favorite architecture. Price obtaining
  actual input, selecting order, checking predicates and permission,
  protecting decision and contents, applying, serving, retaining and
  recovering from a common inventory of operations. A shared operation
  may pay for two obligations only if the same verified bytes at the
  right time satisfy both. A deleted operation needs a proof or a
  counterexample. Charge work across all owners, including displaced
  compilation, cold rebuild and fallback.
* Before running any proposer, ask whether the language and prices
  permit different architectures to win under different declared
  bottlenecks. Prove the best achievable relief or produce a change
  of ordering on a controlled resource intervention. If the same
  mechanism dominates by construction, do not spend a search budget.
  Test independent **and** shared loss, including a changed parent
  and a caller whose next input does not yet exist.
* Freeze fresh graph families and workloads outside the proposers.
  Reuse D074's failing `mixed` case as a regression only. Give the
  strongest control every compatible optimization. Keep a learned
  method only if it adds verified feasible mechanisms at defensible
  total cost. No inference from three seeds to other organizations.
* Require the same joint service, recovery, reserve and product gates.
  Distinguish conditional prices from measured service. Stop before
  building if no candidate replaces a binding dependency with paid,
  recoverable work and a credible route through the whole gate.

### Why the architecture search reopened

**Post-D073 pivot.** The proposed applied
root remains a control, not the next default build. Across D069, D070,
D072 and D073, **zero of 1,152** measured windows passed the complete
clock. The studies differ; that count is not a performance trend.
Even the fastest relative result among D073's 96 later windows took
about 165 times its own planning budget. Verification improved.
Product feasibility did not follow.

The [discovery reset](research/discovery-reset.md) compares ordered
outcomes, deterministic execution after ordering, participant-owned
state and generated validation before order selection. The first
[executable search](research/preorder.md) found a distinction:
independent owner verdicts lost necessary information in 48 of 72
cross-owner order/split combinations. Generated state messages worked
at a fixed parent, but not under arbitrary loss. This is evidence
about one dependency, not grounds to select the generated design.

### What earns the next implementation

1. **Keep competing systems alive.** For each family state what
   agreement protects, where current reads execute, what makes a cut
   recoverable, and who pays for indexes, growth and repair. A new
   representation, actor count or policy on an unchanged dependency
   graph is not another architecture. Give the strongest control
   every compatible optimization.
2. **Generate programs, not only settings.** Let exact synthesis,
   human proposals, search heuristics and learned generators propose
   different operations or dependency graphs. Execute the proposal
   against the same independent semantics. Preserve the smallest
   counterexample and feed it back into generation. Deduplicate
   equivalent mechanisms. Do not add a bespoke benchmark command
   just to support the next nominated variant.
3. **Separate two learning questions.** A perfect selector over
   four failed readers cannot fix D073. That says nothing about a
   network proposing a new algorithm. Compare an offline learned
   proposer with enumerative and heuristic search on unseen tasks,
   equal evaluator calls and total compute cost. Score independently
   verified new feasible designs, not proposal count. Runtime ML is
   a different track: safe physical action, fallback, drift, net
   benefit and no authority over truth.
4. **Reject before refinement.** First test the hardest dependency:
   can a protected common parent, exact validation and recoverable
   application coexist without another serialized owner round when a
   participant disappears or authority changes? Challenge each family
   with the same changed parent, unknown caller choice, minority loss,
   pinned reader, revocation and retry. Then compare paid paths under
   both losses, term loads, all seven calendars and reserve. Include
   all G01–G09 obligations. No admission on an isolated result or an
   unfunded assumption. If none survives, change the search space.

Report product progress, designs ruled out and verifier improvements
separately. A successful test suite cannot pay a missed deadline.

### Earlier admissions and controls

**D073 · keep owned field delivery experimental.** In the
[four-arm comparison](research/address-073.md), Fields fetched
23.61% fewer bytes than whole-entry Index on later reads and won
24/24 response encodes, but only 12/24 complete intervals. No
complete deadline passed. Only the [v3 verifier](research/address-replay.md)
checks the full closed-store inventory against an external pin.
Keep that check, even on unused bytes. Do not tune the codec,
repeat the flush trial or train a reader selector.

**Unselected root proposal · can one applied root replace separate validation,
authorization and projection work without turning a vote into a read?**
Compare a materialized root prepared privately and selected after
agreement with a persistent base plus directly readable ordered
changes. Give both the same immutable input, local ownership, D072
early features, current-term confirmations and bounded retention.
The actual Complete implementation remains the recovery control.

* Start with dependencies, not a faster local View. D073's fastest
  later scalar local execution cost 673,005 ns without codecs or
  tracing. Even removing all local reads, Offer preparation, the
  slower ledger interval and post-read work leaves at least 553,558 ns
  against 120,832. A credible alternative must change both sides.
* Generate the state needed to validate and serve each cut. Include
  branch ancestry, temporal precedence, overwritten and absent keys,
  exact retry outcomes, feed positions, corpus statistics and **live**
  policy. Keep the predecessor selectable until the new result is
  proved. Require a counterexample for each omitted dependency or
  a checked equivalence. Price mutable state, invalidation, proof,
  turnover, rebuilding and recovery rather than assuming a free cache.
* Price all four contexts, both losses and term loads, seven calendars,
  20% reserve and real sequential calls. D073's conditional Fields
  price can absorb only 64 more pass-bytes per decision; View can
  absorb 2,176. Require an explicit replacement for any removed work
  and a positive common price before a trial. No prediction of
  future input, cached authorization or weaker ACK.
* If admitted, interrupt root selection on both sides of acceptance
  and application with a pinned old reader, revocation and a rival
  vote. Change the responding pair only after verified installation.
  Refuse any ninth outstanding position across replay, adoption and
  catch-up. Stop on lost coverage, stale service or unpaid work.
  A stored index or a fast local run alone cannot qualify the system.

**D072 · keep the early constructor as an experimental control.**
The [live study](research/causal-072.md) verified 432 matched
voter frames. Earlier work won 135/144 construction pairs but
69/144 complete intervals. None of 576 windows met budget. On
rotation the joining voter must finish installing the preceding
prefix **before either new vote**. Keep the incumbent Complete
path, the native format and the physical checker. Stop tuning
feature preparation or training a width selector.

**D073 question · can one checked transaction representation serve
both voter validation and current answers without another full pass?**
Do not repeat D069's input slicing or assume authority from a
fingerprint. Compare typed inputs and materialized serving against
a representation with directly addressable fields, a separate
decision-dependent directory and exact, scoped delivery of selected
values. Give both arms the same treatment of transport and tracing.

* Derive a byte and dependency budget first. D072's best price leaves
  about 332 ns per decision, less than one 512 ns pass over one
  later Guarded body. Keep both terms, losses, seven calendars and
  reserve, prior installation, current-term confirmation and explicit
  final closure. Model the real reader's footprint and worst supported
  input, not only the generated mean. Reject a proposal with no
  positive common service price.
* Separate the cost of constructing an answer from representing it
  on the wire and recording it. Even the fastest later scalar point
  plus Follow cost 196,795 ns and the local Views cost 517,906 ns
  separately against 120,832 ns for the whole window. No caller
  dependency may be removed. Keep every byte, permission and response
  independently checkable, including misses and failed work.
* If admitted, test a rotating pair with a competing acceptance and
  a disappearing common voter. Preserve the eight-position recovery
  union through the first and second acceptance. Challenge a changed
  offset, alternate encoding, missing value, revocation, overwrite,
  pinned reader and late retry. Measure actual protected publication
  separately from any derived export. No repeated local flush trial
  or promotion on a lower-bound or isolated speedup.

**D071 · keep the addressable transition as a candidate, not
authority.** The [native experiment](research/native-071.md) tested
all three research tracks together: generated crash schedules, a
single-copy indexed record and automatic exact search filtering.
Adaptive used 7,164 candidate groups against 117,312 for scan, only
two more than the same-cap oracle. Fixed 16 bits used 5,281 with a
larger allowance. Stop changing fingerprint selection or training on
this workload. The live overlay still pays for the ordinary ledger
and materialized store. The measured closed constructor is too slow
to substitute directly.

**D072 question · which parts of a serving transition can finish
before the parent decision is known?** Compare a direct voter-side
constructor with D071's closed conversion, ordinary Complete and
the best preinstalled root. Start with actual supplied bytes. No
forecasted transaction, permission lease or early publication.
Reuse the previous results, not the failed device trial.

* First extend the generator from a fixed voter pair to changing
  quorums and competing proposals. Enumerate both orders of an
  interrupted handoff. Require the surviving bytes to distinguish
  every incompatible recovery result. Check the eight-position union
  on **every participating member**, including adoption, replay and
  catch-up. Count fenced cases as unavailable. Do not turn the
  abstract guard table into a voting protocol.
* Price a single checked pass over each received input against
  rebuilding it. Separate immutable features and tentative offsets
  from verdicts, visibility, current policy and the predecessor proof.
  At D071's best 100 Gbit/s scalar price a seal every three decisions
  allows **14,069 ns**, not a second 16 µs force. Keep all caller
  turns, both term loads, losses, seven calendars, verification and
  20% reserve. Reject schedules that charge a shared pass twice as
  savings or fail to pay for a final seal and cold turnover.
* If admitted, instrument actual application and the subsequent
  authorized View, point and Follow calls. Compare scan, fixed and
  adaptive controls on common, repeated and changed terms with
  skew, overwritten keys, an old reader, a revoked right and missing
  data. Require physical readback and exact replay across the new
  failure cuts. Stop on a changed answer, a second unpaid window,
  or no joint service path. No promotion from a closed-file result.

**D070 · keep full materialization as the control.** The
[projection and proof comparison](research/lifecycle-070.md) halved
stored projection growth but required 18× the search group fetches.
All 16 final Frontier Reply windows exceeded the projection cap.
Passive evidence removed the synchronous inspection from the post-ACK
gap, not the audit. It won 22 of 48 complete later pairs. No live
window passed. Stop tuning the tile representation or observer.

**D071 question · can the next full decision use one protected write
per voter without losing the previous applied cut?** Compare the
checked Complete path and [D047 private roots](research/wave-order.md)
with an indexed acceptance that includes a complete, directly
addressable serving change and the prior decision proof. Unlike
[D048](research/file-order.md), it must handle live agreement,
authorization, overwrites, loss and recovery. A private candidate,
hash, application receipt or acceptance alone is **not** permission
to serve. A separate proof or installation barrier, if necessary,
must be priced. Keep the simpler control if the designs coincide.

* Refresh primary work. Model both paths first at the D070 prices,
  both losses and term loads, all seven calendars and 20% reserve.
  Even removing **all** projection bytes from that screen leaves at
  most 24,518 ns for protection, not two 16 µs steps. Derive a
  bounded transition at every crash cut, including interruption of
  the next vote. No reliance on either a prior in-memory selection
  or eight replay positions plus eight unresolved. Refuse before
  implementation if the combined limit or joint price fails.
* Change the read path too. The later scalar local View, Observe
  and Follow calls alone took at least 713,552 ns against 120,832 ns
  for the whole window, even excluding majority exchanges. Price exact
  point, absent and ranked answers from one applied root with
  current-term confirmation for each true caller dependency. Include
  the cost of producing, verifying and replacing the historical
  coverage behind it. Do not shorten the sequential caller, grant a
  lease, pool the failed D070 byte limits or repeat the flush trial.
* Distinguish a cheaper installation from a transfer of debt. Challenge
  two consecutive full decisions, a cold handoff with a pinned reader,
  an interrupted vote, missing addressed data, revocation and an
  eight-position lag. Require exact retries and complete history after
  recovery. Retain the passive mark with independent full verification.
  Stop on changed semantics, unpaid work, or no credible path through
  the complete service gate. No learned policy without headroom.

**D069 · keep complete commands and separate authorized reads.**
The [four-treatment comparison](research/layout-069.md) reopened all
4,608 vote values. Canonical slices cut payload by 14.48% but **raised**
stored ledger growth 1.81%. Joined authorization helped the single
Guarded View; even the fastest later scalar View work still took
630,248 ns against 120,832 ns for the whole window. No new joint
price or live fit. Keep the new paths experimental. Do not tune
the header, pool permission checks or train a selector.

**D070 question · what must be installed before the next decision?**
Base added 2,615,112 B of ledger frames and **11,483,872 B** of
serving projection across two voters and 24 repeated histories.
That projection is 81.45% of their combined growth. Compare the
current complete materialization with an authority-first design
that retains the exact outcomes and installs only a bounded serving
frontier. Give the control the same incremental directories, shared
inputs and legal scheduling. Do not drop unmeasured branch,
authorization, ranking or subscription work.

* Refresh primary work and model physical growth, renewal and
  replacement **together**. Separate transient hot writes from
  retained bytes and logical payload from actual device traffic.
  Carry the D069 scalar caller, both loss schedules, positive flight
  and protection, both term loads, seven recovery calendars and 20%
  reserve. At the best 100 Gbit/s Base View price a 32 µs step
  still misses by 4,690 ns. Show how both service and capacity could
  fit; a smaller projection alone is not an admission.
* Treat evidence as work. D069's gap from ACK to the next broadcast
  includes two synchronous measurement calls and coordination.
  Test passive, bounded receipts against the full synchronous audit.
  Require the same frontiers, charges and failure detections. Count
  buffering, verification, tracer loss and drain separately. Do not
  report subtracting a whole gap as an observed speedup.
* Before implementation, reject any purported fit that carries an
  eight-position suffix into another unresolved eight. For a surviving
  architecture test two consecutive full windows, a paused installer,
  a dependent read, a policy change, lost learning and recovery with a
  lagging voter. A bounded representation must still support exact
  application and answers, erasure and replay. No early ACK, expired
  proof, speculative caller input, presumed independent hardware or
  repeated local flush benchmark. Retain the simpler control on a tie.

**D069 admission · separate representation from authorization.**
The [frozen comparison](research/layout-protocol.md) crosses each
change with both serving paths. Keep the full canonical check and
the cost of encoding the envelope. Moving the current View into its
quorum exchange still requires an independent permission check on
each responding voter. At 100 Gbit/s, 500 ns one-way flight and
32 B/ns, three combined scalar View prices and two Index prices
survive the 16 µs time screen. Recheck cold work before execution.
No 32 µs case survived. A local win cannot relax either limit.

**D068 · the index can answer, but it cannot fund this path.**
The [online study](research/online-068.md) matched 216 independently
reconstructed voter records. Median scalar Observe fell from 373,090
to 81,464 ns. The index won 24/24 dependent observations but only
11/36 later complete windows across the three modes. None met the
live clock. Retain the materialized view, bounded suffix and direct
push as controls. Do not tune point lookup or train a selector.

**D069 question · can one immutable input layout serve validation,
durable acceptance and a fresh authorized view?** Compare the
current separation of transport, accepted bytes and serving state
with a design that delivers independently checked input slices in
their final layout and binds a small result directory only at the
actual decision. Give the materialized control the same encoding,
content verification, compact checks and incremental permissions.
Do not equate sharing a layout with sharing memory across sites.

* Refresh primary work and model both complete paths first. At
  12,563 decisions/s the best D067 32 µs push price leaves only
  66,656 additional pass-bytes per decision at 32 B/ns. D068 would
  need to remove 109,120 B for View or 123,008 B for Index if nothing
  else changed. Even free preparation saves only 98,304 B. Charge
  every independent check, vote, force, directory switch, read,
  catch-up and maintenance action. Reprice changed wire and cold
  obligations over both losses, both term loads and all calendars.
* Account for the **caller** separately. After removing every fan-out,
  Observe, Follow, drain and final audit, the nine View calls alone
  still cost at least 537,583 ns on the later scalar Index path.
  Test whether a voter can return a cut and check the corresponding
  permissions in one current-term exchange. No reuse of a prior
  confirmation, suppressed scalar turn, provisional root or client
  assumption. Require observed and unobserved keys and both sides
  of a revocation; challenge split ownership and unavailable bytes.
* Stop before implementation unless the changed dependencies have a
  common price at positive flight and protection with 20% reserve.
  Require byte-exact election and retry after a lost ACK, correct
  historical views and complete feed, and eight combined replayed,
  unresolved or catch-up positions. Durable majority and majority
  application remain distinct. If a second force or a second
  representation is unavoidable, retain its cost and reconsider
  the architecture. Do not repeat the local device test.

**D068 admission · build in causal order.** The initial
[price screen](research/online-protocol.md) retained positive
16 µs single-step prices across both loss schedules and the cold
controls. No 32 µs or double-force case survived. Use a small
generated paired test, not a deployment.

**D067 · keep direct push, stop tuning the transport.**
The [delivery comparison](research/delivery-067.md) found no joint
price unique to fetch. Early loss saved bytes, but a late request
added 416 B and a round trip. Three scalar push prices and one
fetch price still fit the 32 µs model. All require 500 ns one-way
flight and 32 B/ns per body pass. **No live window fit.** Even
deleting every fan-out, drain and final audit leaves at least
347,109 ns for later Guarded and 1,322,518 ns for scalar Reply on
the traced compact paths. This rules out codec work alone.

**D068 question · can the authenticated outcome itself serve the
next caller?** [D048](research/file-order.md) built indexed records
from complete, audited histories. Compare constructing that serving
representation online with the strongest direct-push control that
maintains a materialized view and an exact bounded suffix. Give both
the same immutable input slices, compact confirmations, incremental
indexes and ability to prepare private work before publication. No
future verdict, predecessor, client choice or certificate at Offer.

* Refresh primary work and price both complete paths first. Separate
  inputs known at Offer, results fixed only at durable acceptance,
  state established at majority application and later caller work.
  Include authorization, branch selection, retries, feed, read barriers,
  erasure, recovery, cold placement and maintenance. A private index
  is neither applied state nor permission to acknowledge.
* Under the fastest surviving 32 µs push assumptions, 12,563 decisions/s
  leave 63,679 ns per sustained decision. Only 9,123 ns remain for
  body work after the other charges, including the original local
  price. Recompute changed bytes, forces, validation and read costs.
  Require positive flight and persistence, one price across loss,
  all seven calendars and both term loads with the 20% reserve.
* Stop before implementation if no full price survives. Otherwise
  challenge the smallest deciding prefix: identical early inputs
  followed by distinct legal histories. Include an intervening
  conflict, changed policy, failed acceptance or learning, fresh
  election, exact retry, unavailable data and a dependent scalar
  read. Require byte-exact authoritative reconstruction, majority
  application before ACK and eight combined unresolved, replayed or
  catch-up positions. Refuse if an online reader needs an unbounded
  walk or unpaid reconstruction. Keep the simpler control on a tie.
  No repeat of the failed device trial or training on this grid.

**D067 admission · compare body delivery, not another scheduler.**
The [protocol](research/delivery-protocol.md) holds the compact
confirmation and immutable encoding fixed. In the retained Reply:2
row, a voter that never fetches saves 24,368 projected wire bytes
relative to push. If it fetches before its reply is lost, pull instead
costs 416 extra bytes and another round trip. Price both losses at
one allocation. Before the cold check, only three push and one
fetch scalar prices cover 32 µs in both schedules. All require
100 Gbit/s, 500 ns flight and 32 B/ns for each body pass. Require
an actual change in selection, not a victory on early loss alone.

**D066 · keep completion accounting, reject continuous polling.**
The [matched trial](research/owner-066.md) cut scalar Reply dispatch
from 165,831 to 46,056 ns median. With registration and packet creation
the median was 68,810 ns; the best was 57,471 ns. Neither independent
path met all required windows, and active polling exhausted the
four-context CPU budget. Do not optimise the polling loop. Keep the
indexed outcomes, Native serving path, deterministic storage rule,
exact cancellation semantics and both conditional cold allocations.

**D067 question · what must each voter receive on the critical path?**
Compare direct push of one encoded immutable request with a split
path: voters answer small current-term checks directly and fetch a
bound publication body only when it is needed. Give push the same
compact checks, shared encoding and bounded progress machinery.
Compare both with D066. Do not assume a shared address space between
failure domains, a cached read grant or a predeclared scalar caller.

* Refresh primary work and model the complete paths before implementation.
  The scalar chain has **eleven Inspect and three write rounds**.
  Even removing all measured Inspect costs leaves only 4/12 later
  Polled windows within the 100 Gbit/s allowance. Removing only the
  write costs leaves 0/12. At 1 µs flight and 32 µs protection, the
  tagged Reply:2 control requires `11 × check + total write overhead
  ≤ 20,312 ns`. With 1,000 ns per check, 9,312 ns remain across Offer,
  Publish and LearnRun. One additional serial round trip per original
  round would cost 28,000 ns. Reprice any changed bytes and dependencies.
* Count preparation after Observe, each network hop, each independent
  body check, source retention, overwrite fences, caller and voter CPU,
  missing peers and bounded recovery. Charge any background progress
  through idle periods. Keep all seven recovery and growth scenarios,
  the shared fabric, urgent restoration and 20% reserve. Require a
  positive flight and protected step; never combine separate best cases.
* Stop before building if neither complete allocation can cover the
  binding clock and CPU demand. Otherwise challenge the smallest
  surviving difference: delay a body past cancellation, a higher term
  and slot reuse. Require fresh confirmation per scalar request,
  exact selected bytes, durable majority then majority application
  before ACK, exact retries, policy and erasure enforcement and the
  eight-position takeover bound. If equivalent retain direct push.
  A model pass still needs independent live publication and protection.

**D066 admission · post before collecting.** Removing the two outer
gaps of every resident dispatch still leaves a best 27,741 ns across
the serial rounds. The [owner comparison](research/owner-protocol.md)
changes progress ownership. Test separately what is possible with
ready completions, what independent endpoints cost and what work
returns when packet creation and registration are charged.

Charge six 4 KiB descriptors as well as the inherited frame and
stack reserve. For continuously polling endpoints charge the greater
of the observed process CPU and three whole offered interarrival
intervals plus measured caller CPU. Add the D065 local-work price.
Require four contexts at 80% service, a positive flight and step,
and a tagged cold fit on the same route. No parallel credit for
inline blocking or already available local replies.

**D065 · keep ready workers as a control.** All 36 later paired
replays favored resident dispatch, but even the fastest serial Reply
replay took 162,240 ns against 120,832 ns before charging voter work.
No live window met the through-drain screen. The
[dispatch study](research/dispatch-065.md) rejects another thread,
queue or priority adjustment. Keep the scalar caller and both D064
cold controls; no device or permission assumption changed.

**D066 question · can one coordinator issue independent sends without
waiting for worker scheduling?** Compare the ready-worker control with
an owner-driven transport that submits independent operations and
collects completions directly. Give both the same prepared buffers
and identical response checks. Serial blocking calls are a control,
not a substitute for parallel votes. No lease, future read, early ACK
or grant carried between rounds.

* Establish the joint price **before** implementing a transport.
  At 100 Gbit/s even free dispatch leaves 24,392 ns at 2 µs flight.
  At 1 µs flight and a 32 µs protected step, serial Reply:2 allows
  **20,392 ns for fourteen dispatches**. The corresponding 50 Gbit/s
  allowance is 15,766 ns. A model fit needs a credible way to pay
  for both network and persistence, not either in isolation.
* Challenge the smallest decisive dependency. Charge message creation
  after Observe, registration, finite in-flight buffers, active CPU,
  late and repeated completions, cancellation, missing voters, election,
  validation, application and replay. Preserve every real round and
  the eight-position takeover limit. No new admission while the owner
  still owes a completion that can affect authority.
* Reject immediately on changed answers, stale authority, changed retry
  or unfunded work. Stop if a prepared path cannot cover the deficit.
  Even a pass must face the independent live service and storage gaps
  from D065. Do not train a chooser or repeat the local flush benchmark.

**D065 admission · measure a necessary condition.** In the checked
InlineSeal histories, the calls serving reads on one member already
exceeded the entire budget in all forty later Reply and Guarded
windows. [Separate dispatch from service](research/dispatch-protocol.md).
Keep actual publication, retry and recovery as correctness controls;
give no durable credit to the optimistic run.

**D064 · upstream combination changes which port binds.** In the
[checked comparison](research/upstream-064.md) one rotating combiner
reduced destination payload from 48 to 16 packets but raised total
traffic to 56. Two fixed combiners used 32 and 64. Two modeled
choices cleared cold work with a shared 50 Gbit/s destination and
six at 100, **only with a wider fabric**. No choice cleared a common
100 Gbit/s cut. Seven starts submitted together used one confirmation,
not seven. The witnessed scalar caller cannot take that credit.

**D065 question · what can a continuously ready voter actually save?**
Keep D064's rotating path at 50 and two fixed leaders at 100 Gbit/s
as conditional cold controls. Retain direct repair and separate links
as sensitivities. Compare the existing per-call quorum exchanges with
a bounded resident voter service that pays for preparation, message
handoff, validation, fencing and application. Use the same indexed
record, caller dependency, membership and history. Do not cache a
read grant, overlap a later request with a response it needs, or give
a speculative result durable credit.

* First invert the recorded path, independently varying protected
  persistence, per-exchange flight and local work. At 100 Gbit/s
  Reply:2 must save 7,608 ns to fit 32 µs. With fourteen rounds,
  even zero **additional** overhead requires one-way flight no
  greater than 1,728 ns if only flight changes. At unchanged
  flight the entire protected step must fit in 24,392 ns.
* Reuse checked packets and outcomes. Test the smallest complete
  Reply and later Guarded chains under a missing voter. Distinguish
  preparation before arrival from work on the actual caller path.
  Compare individual and pending starts separately. Include queue
  admission, stalled or stale workers, uncertain ACK, term and policy
  changes, retry and applied recovery. Price extra memory and CPU
  alongside upstream work, not on an uncharged service.
* Stop on changed answers, authority, guarantees or unpaid work.
  If even optimistic overlap cannot buy the deficit, change the
  architecture rather than tune dispatch. No repeat of the failed
  local flush, four-volume trial or learned policy. A surviving
  model needs independently protected hardware and observed links.

**D064 admission · test upstream combination and already pending reads.**
The [frozen comparison](research/upstream-protocol.md) admits one or
two target-sized contributions at 100 Gbit/s before pricing the other
hops. A caller needs at least two fewer round trips at that rate.
Keep the original synchronous sequence as a separate control.

**D063 · no shared price fits.** The [finite comparison](research/finite-063.md)
found that the 10 PB replacement needs at least 122 Gbit/s with ordering
and reserve, beyond the 100 Gbit/s menu. Separate ingress leaves two
Array8 unit scan policies. Even then the recorded path permits at most
24,392 ns for a durable step, not the 32,000 ns probe. Only a hypothetical
change to both ingress and the read schedule reaches that probe.
Retain Native, indexed outcomes and the deterministic rule. The
four-volume selector trial cannot change either bound.

**D064 question · can we reduce destination traffic without hiding it?**
Use D063's best separately addressed scan as the direct-repair control.
Give it the same topology, scheduling choices and legal read batching
as a challenger that combines repair contributions upstream. Keep
the shared port, 20% reserve, both term loads, all seven rows, urgent
and full deadlines. Keep separate links as a priced sensitivity.

* At the 100 Gbit/s unit control, move or eliminate at least
  **1,290,626,317,850,503 B** of weekly destination traffic. Charge
  incoming and outgoing bytes at each helper, the slow path, CPU,
  additional custody, partial states, verification and restart.
  No colocated helper or cache creates an independent failure domain.
* At the same price the recorded Reply:2 needs **7,608 ns** less
  non-device work to allow a 32 µs step. Test which reads are already
  in flight at a common barrier. Challenge a later caller, a term or
  policy change, and a missing voter. Do not batch across Observe or
  predict a request. Otherwise require a protected step within the
  recorded ceiling, not the coalesced one.
* Model the joint bounds first. If even ideal legal aggregation cannot
  cover the deficit, stop before implementing it. If it could, test
  the smallest reconstruction and one distinguishing caller history
  against direct repair and the scalar oracle. Stop on a changed cut,
  answer, retry, source authority, erasure, eight-position bound or
  unpaid obligation. Do not relax the gate to obtain a survivor.

**D063 admission · spend the decision and repair bandwidth once.**
The [finite comparison](research/finite-protocol.md) keeps D062's
original controls. Price the actual guarded outcomes, dependency
chain and posting pressure across one deployment envelope. Do not
grant authority to a prewritten body, a missing index or a sensitivity.

**D062 · pivot from repair scheduling to a joint service envelope.**
The [convergence review](research/convergence-062.md) found no
all-scenario fit among 468 designs. At the 2 PB baseline neither
unlimited decision capacity nor unlimited repair selection alone
rescued a candidate. The only minimal common set of ideal changes
was decision, shared media and selection. It buys twelve hypothetical
scan designs, not a deployment. Stop choosing another repair
experiment by succession.

Hold the guarantees fixed. Keep indexed outcomes, the primary
serving control and deterministic compression. Compare eager
postings to a verified secondary and a no-postings scan. Model
separate repair addressing explicitly: with one of 64 members
useful, none of the grouped layouts survived even the higher
provisioning at 2 PB. The unit option pays for metadata and memory.
The [local deployment](research/convergence-deployment.md) restored
all three arms, but only Native met its mixed deadline screen.

**D063 original question · which finite prices change the choice?**
Find the smallest *joint* resource changes worth measuring for the
same design at 2 PB, continuing growth and skew. Retain the original
prices as controls. In the better-provisioned cases, changing just
the decision link from 10 to 11 Gbit/s admits five designs across
those five cases; at 12 Gbit/s, two eager Run designs also enter.
All assume a 32 µs protected step, independent domains and parallel
repair owners. None is evidence of available hardware.

Use the actual Guarded record, interactive dependencies and a lost
voter to distinguish eager indexing, protected secondary catch-up
and scan. Include urgent replacement and audit on the same priced
resources. Require an exact fallback on missing coverage, explicit
irreversible dependencies and a neighboring failed price. Stop
before implementation if even optimistic finite service cannot
cover the declared profiles. Where the choice turns on a device,
require independently protected hardware evidence; do not rerun
the local flush benchmark. Admit the four-volume test only if
measured pair independence could change the resulting decision.

The research learner found 32 simulated fits versus eight at equal
budget on cases with headroom. Test it on fresh, independently
graded experiments; it cannot promote itself. Do not transfer
that result to the database's physical policy.

**D062 admission · return to the whole architecture.** Replace the
automatic four-volume investigation with a [convergence review](research/convergence-protocol.md).
Keep the readback implementation and its proposed test as a control.
Ask which combination of order, serving, protection and repair is
worth implementing before making another component faster.

**D061 · retain private readback for progress, not capacity.**
In all eight [unpaused comparisons](verification.md#standby-readback-isolation--2026-12-19)
the pinned arm delivered a fresh answer before its peer finished
verification. The held arm never did. Median first response from
the peer's first block fell **19.40 → 6.63 ms**. Both individual
selections still held the writer reservation between calls.
Neither split order passed any service price. The [decision](research/readback-061.json)
keeps one selection for already-ready pairs. Do not use the
triggered latency improvement to claim independent lanes.

**Candidate test · can disjoint pairs own their preparation?**
The single ready-pair control retains 73 optimistic D060 cases.
Synchronising all lanes and publishing one pair at a time retains
none, even with pipelined cleanup. A hypothetical fused marker
retains 73 only if we give away cleanup. Test the assumption behind
**staggered** progress, rather than making singleton cuts faster.

At scattered 2 PB, 128 sites, 64 volumes/group and 138 repairs/s
with 63 useful members, eleven lanes need 986 whole group pairs in
900 s. Synchronous waves have 125 ms per step, leaving 9.355 ms
after preparation. Even a single 7.150 ms selection leaves only
2.206 ms. With 15 reservations and one stalled, a full new wave
needs eight of the eleven old claims released. At the worst measured
14.493 ms cleanup on two workers that takes 57.973 ms. Double
buffering both waves plus the stalled claim would take 23 slots,
11.407 GB of target scratch instead of 7.440 GB. Price this stronger
control too, including descriptors, recovery and the cost of a
wider cut. No such fused marker was measured.

Compare independent preparation of two pairs on **four volumes**
with the strongest coordinated control at equal resources. Keep
one serialized selector and one immutable logical history. Hold
one pair inside donor reconstruction. Can the other rebuild,
verify, publish and serve a fresh reader before release, with no
second donor pass or lost claims? Challenge overlap, revocation,
out-of-order completion and interruption. Count occupied slots
from reservation to settlement and the time already-ready work
waits. Stop if any reader mixes cuts, a proof outlives its
dependencies, the waiting budget fails or the coordinated control
does as well. This is a test of independence, not a license to
scale the [eight-generation trial](../crates/engine/src/quorum/indexed/generation/sector/volume.rs)
by assumption. The separate durable decision and qualification
gates remain open.

**D061 admission · isolate readback, not authority.** The
[protocol](research/readback-protocol.md) compares a ready subset
with and without the global lease during verification against a
single coordinated selection. Reuse D060's pooled reservations.
Do not give a private proof any right to publish.

**D060 · equivalent calendar coverage. Keep the early pool.**
The [admission test](research/admission-protocol.md) gave the
control the same scratch and restart bound as the challenger. A
reservation follows one pair through the bank switch. With two
claims outstanding, the pool prepared and selected a third pair.
The split owner prepared it but needed a free cleanup entry before
staging the marker. Both rejected a changed proof or donor.

Across [960 placement, group and rate cases](verification.md#bounded-repair-admission--2026-12-19)
both covered **73** with one stalled claim and two available
workers, **69** with 5 ms of extra waiting and **none** with just
one worker. No selector, learned or otherwise, gains a case here.
The pool pays more for displaced holders. Reopen the split if
those resources bind or observed contention separates the orders.
The [decision](research/admission-060.json) is not a deployment
approval. Neither the actual one-preparer station nor the measured
durable decision fits.

**D061 decision to model · must standby readback hold up another cut?**
The scattered 2 PB, 128-site, 64-volume price assumes eleven
independent preparation lanes. At 138 repairs/s, 63 useful members
per group allow just **2,307,690 ns** additional wait per pair.
Each of the 24 queued D059 workers spent **13.62–24.42 ms** from
`Reading` to `Checked` inside a lease on the whole selection. Even
the shortest would span a full **11.594 ms** pair interval. These
are elapsed sections, not observed writer waits. More reservations
cannot make a blocked writer independent.

Retain the [pooled owner](architecture.md#d060--reserve-one-pair-through-the-bank-switch).
Compare the strongest shared-lock control, including publication
of just the ready subset, against private readback under pinned
volume dependencies with a short checked handoff. Also price
coordinated waves of already-ready work; do not delay an urgent
repair waiting for peers. Keep physical scope distinct from grant
authority. Charge pins, validation, rejected preparation, marker
actions, reader drain, time until settlement and both deadlines.

Hold one readback open. On a disjoint volume require a durable
selection **and a completed fresh read** before release, followed
by safe use of the continuously covered proof. Change a dependency,
revoke or interrupt the handoff and require refusal or exact
recovery. Stop on doubtful ownership, an unpaid second read, no
advantage over the control or insufficient service headroom.
This tests one necessary independence assumption, not all eleven
lanes. Donor reconstruction, the durable write gap and representative
qualification remain separate constraints.

**D059 · release the selector, not the claim. Pivot to admission.**
[Queued retirement](architecture.md#d059--retain-the-slot-claim-through-cleanup)
cut median selector occupancy from **16.88 to 5.55 ms** over 12
matched pair selections. The next preparation overlapped cleanup
in all six unforced windows. Only a deliberately held cleanup
overlapped the next durable selection. That test also rejected
conflicting reuse, a third claim and obsolete cleanup after the
old name returned. [Complete pair work](verification.md#bounded-retirement--2026-12-19)
did not get faster.

At 138 repairs/s, two credits from selector entry through settlement
allow **23.188 ms**. Scattered peaked at 22.232 ms, sparse at
24.447 ms. Even perfect choice between the measured orders misses
one sparse case. Booking before preparation, as implemented, needs
11–12 credits at those maxima, not two. No price fits the actual
one-preparer station. Do not tune the selector or count conditional
prices as service capacity.

**D060 decision to model · when must a cleanup credit be held?**
Compare D059's combined reservation with separately bounded private
preparation and retirement. A prepared file still needs exclusive
ownership of its exact inactive slot throughout. Can the owner
reserve disposal capacity only once a verified pair is ready, but
**before** changing the marker, without invalidating queued work?
Give both schedules the same total scratch, reader guarantees,
incarnation checks and mandatory recovery. Compare a fully priced
larger combined reservation too; adding uncharged slots is no win.

At the 2 PB, 128-site, 64-volume screen the observed times require
at least three late credits to cover both profiles, four to tolerate
one stuck claim. Four plus eleven preparation lanes would reserve
7.44 GB of target scratch scattered, before queueing overhead.
These are sizing hypotheses, not new limits. Price ready-work
residence, collisions, wasted preparation, independent progress and
stalled-slot demand. At 62 useful members per 64, scattered traffic
allows just 879 failed attempts per million useful repairs.

Fill the disposal queue, prepare a disjoint candidate, and prove
that no selection or overwrite slips through. Release one claim
while changing either an unrelated slot or a dependency. Require
fresh validation of any surviving work and charge refused work.
Interrupt admission and recovery at the handoff. Stop if ownership
is ambiguous, stale work survives, memory or deadlines fail, or
the same-budget control can do as well. Durable decision latency
and representative qualification remain independent gates.

**D059 admission · keep ownership after the selector returns.**
Use D058 shared publication in both arms. Capture the same exact
displaced files, retain the old handles and observer, issue the same
grant and pay for every unlink and directory sync. Compare settling
the claim before returning against transferring it to a bounded
cleanup worker. Block reuse of the same volume and role, including
while a worker has taken its job. Reserve at most two pairs of slots
across staging, queued work and running cleanup. Never use a filename,
elapsed time or a stale cleanup ticket as authority.

The 138/s scattered case leaves 4,558,345 ns between D058's
worst delivery and the 11,594,202 ns selector ceiling. Two credits
permit at most 23,188,405 ns from selector entry through settlement.
Delivery and post-delivery maxima need not coincide; measure the
combined interval directly. Also price the stricter reservation
before preparation, dispatch, one stalled credit, retries and both
deadlines. Allow two extra guarded pages per role for metadata and
another 991,952,896 B of retained slots at 64 volumes per group.
Do not infer independent preparation or deletion service.

Separate unforced timing from a deterministic test holding the first
cleanup across a second publication. Require safe out-of-order
completion, refusal on capacity or slot conflict, revocation and
recovery from partial cleanup on both sides of publication. Replay
an old claim while its old name is active again. Stop on live-file
loss, an unknown cut, unpaid or unbounded cleanup, or no path through
the service and resource screens.

**D058 · keep one cut for ready, disjoint work; pivot to retirement.**
[Eight matched pairs](verification.md#paired-repair-selection--2026-12-18)
reduced median cumulative reader interruption from **6.04 to
3.05 ms** with one marker instead of two. Separate publication
retained a continuously checked proof on the other volume. Changing
even a non-donor on the same volume invalidated its peer. Publish
one ready repair alone when necessary; the comparison did not
measure a policy of waiting for a second repair.

**Reader availability is not writer capacity.** At 138 repairs/s,
69 selections of two repairs have 11.594 ms each with reserve.
On scattered history the shared selector took up to **22.662 ms**
from call through cleanup. Even giving away all preparation, no
price meets the serialized selector screen. Do not tune the reader
lock, grow the batch or train a scheduler to fix that dependency.

**D059 decision to model · can publication release the selector
without losing retirement ownership?** The strongest control is
D058 shared publication with cleanup on its original worker. Compare
it with retaining the old handles, observer and exclusive slot claims
in a bounded retirement queue after delivering the new grant. Give
both the same checks, work, scratch and power-loss requirements.
The distinguishing prediction is a **second durable selection**
on different slots before the first cleanup finishes, not merely
another successful read.

At the scattered maximum, ending serialization at delivery would
charge 7.036 ms per pair or 485 ms/s. The largest post-delivery
interval alone requires 1.142 s/s, hence at least two independent
cleanup workers under the same reserve. These are separate maxima
and optimistic scheduling bounds, not observed pipeline throughput.
Charge stalled cleanup, retries and forced backpressure. Preserve
the full 900 s and weekly deadlines, audit, correlated-loss and
memory screens. At 128 sites and 64 volumes/group even the shared
case assumes eleven paired lanes and at least 63 useful members.

Hold a displaced slot across another cut, force a conflicting
reuse, revoke a grant and interrupt cleanup on either side of
the next marker. Try to apply a stale cleanup to a newly selected
file with the old name. Stop if any live holder can be deleted,
debt grows past the declared bound, recovery needs a guessed
selection, or separation cannot meet service and resource limits.
The durable decision and representative qualification gaps stand.

**D058 admission · two preparations, one or two selections.**
Give both schedules the same two already-due targets, three
authenticated donors per target, parallel staging and Early
verification. Compare a single selection for both ready repairs with
two serial selections after the same preparation. The latter may
carry a proof only while its volume's original observer, bindings
and permission remain valid. It must use the new grant. Do not
infer independence from distinct filenames. If the other repair
is not ready, test that one can publish alone without waiting.

The 138/s scattered screen permits 11,594,202 ns of total
interruption per pair at 20% reserve. Keep the 5,797,101 ns
single-event comparison too. At the favorable D057 placement,
one fewer guarded selector write and two fewer reads per pair save
at most 861,120 B/s. Repeating even one D056 repair per pair
would cost over 1.27 GB/s. Measure both workers, admission,
queueing, proof reuse, selection, service and cleanup. Price
deadline-rounded paired lanes and conflict traffic, not just
elapsed time until the first member finishes.

Start with different volumes. Then challenge two roles in the
same volume, revocation, staged damage, a changed serving file,
and interruption before and after the selector sync. Reopen from
the exact expected cut only. Bound debt to two slots and refuse
further work until it is settled. Stop on stale visibility,
lost coverage, an unpaid extra pass or no plausible service and
traffic fit. Prefer one selection for equally ready work unless
the separate cuts show a distinguishing benefit.

**D057 · retain early verification, pivot to concurrent selection.**
In [14 matched repairs](verification.md#standby-repair-and-retirement--2026-12-18)
the time from closing admission through a new reader completing its
hit and miss fell from **16.59 to 3.19 ms** at the median. The old
selection served during every Early readback. Median complete repair
did not fall. The implementation has one lane and **no** single-lane
price meets service demand. Do not tune the drain in isolation.

At 2 PB with 128 assumed sites, 64 volumes/group and 138 scattered
pack repairs/s, the measured maxima imply **18** staging lanes and
4.464 GB of private staging on the target. Even if bandwidth lets
62 of 64 members be useful, 18 lanes need **all 64** for both the
urgent and weekly limits. This is conditional on actual correlated
loss and perfectly independent progress. No dispersed, 10 PB or
measured decision-clock case passed.

**D058 decision to model · can already-due repairs share a selection?**
Every [D057 publication](architecture.md#d057--verify-before-draining-readers)
invalidates the old grant. Starting 18 copies of that protocol does
not make 18 useful lanes. Compare one checked cut over already-ready,
disjoint repairs with separately selectable repairs that prove which
dependencies stayed live through intervening cuts. Give both the
same donors, early verification and bounded scratch. Include the
strong control of serial selection after parallel preparation.
Never wait for unrelated requests to fill a batch.

At the favorable scattered price there is **19,068,170 B/s** left.
Even D056's optimistic 18,503,424 B full retry allows only 1.03
retries/s, under 0.75 per 100 useful repairs. Charge conflicts,
changed donors and key copies, selector traffic, peak scratch, queueing,
reader drain, failed publication and retirement. Separate the service
time of one selection from the work to get its inputs ready.

Start with two preparations on the same grant. Publish one, then
test both disjoint and shared dependencies, damage between verification
and selection and interruption after the selector sync. The other
must retain a complete live proof or be refused and charged. An
old reader may finish but no old grant may re-enter. Stop on stale
visibility, unbounded debt, no defensible parallel capacity or no
advantage over a shared cut. Keep the protected decision bottleneck
and representative qualification separate.

**D057 admission · can a verified standby shorten withdrawal?**
Use two fixed names per role. Compare D056 Live with readback
inside exclusion against the same verification on an independently
observed inactive name. Give both the same reconstruction, early
staging, durable selector, drain and bounded retirement. No rename
of the verified payload. The decision is about when to exclude
readers, not about which history is true.

Include replacement of the colocated root and key files, even
when they are not the preferred copy. Charge three transfers of
each on three roles in five and another two guarded selector pages
per repair. At 138 repairs/s scattered, this adds 61,082,112 B/s.
It eliminates the 24-site fit and leaves 19,068,170 B/s at 128
sites and 64 volumes/group. Even an ideal extra read per unnecessary
member now needs 62 useful repairs out of 64. Compare a whole
co-placed loss against isolated changes, without waiting for work.

Reserve 20% of the second too: one global selection can take at
most 5,797,101 ns per repair. D056 without the readback interval
had a 1.963 ms median, but would need roughly 14 parallel staging
lanes at the measured component medians. Price those lanes, scratch,
deadline rounding and failed retirement. Separate service during
readback from exclusive time and end-to-end throughput.

Try to invalidate a candidate before selection without invalidating
the old owner. Hold an old reader across withdrawal, deny new entrants,
interrupt publication on both sides of selection, reopen only against
an explicit selection and require safe retirement before reuse.
Stop on lost coverage, an eligible stale grant, a second pass,
unbounded debt or no credible service and traffic intersection.

**Measurement correction.** The first sparse Late repair left
524,288 thread storage bytes beyond its direct transfers, too much
to exclude another key-table read. Keep that observation but give
it no credit for avoiding rereads. Read and pin the runner before timing and
independently count bytes returned by read and write calls on each
side of the drain. Keep the storage counters and D056's key-table
residual limit. Count root files, selector checks and the sampler
itself separately; do not assume a cause for unaccounted I/O.

**Service boundary.** Unlocking is not service if the new grant
is still private to the writer. Deliver the capability before
retirement and price the interval through a fresh reader's completed
hit and miss. Use the earlier unlock-only trace for diagnosis only.

**D056 · keep the verified file, pivot away from a global repair
pause.** In [ten paired repairs](verification.md#live-repair-custody--2026-12-18)
the owner took the checked replacement without another pack read.
Both arms also authenticated three donors. Keeping continuous
observation of the other files saved **23,789,568 B** of reads
versus checking the rest of the volume. All 30 paired query sweeps
agreed. The original reader, full renewal and full audit remain.

The shortest measured sequence under withdrawal still took **14.44 ms**,
against 7.25 ms at 138 repairs/s even with no readers. Grouping
dispersed replacements into bigger files does not fix this: none of
480 prices could pay to reread the rest of a group for each repair.
Only 56 fit the higher traffic sensitivity when the selected root
and key copy stay live. The [trial](research/custody-order.md) refuses
a change to that selection. Even an optimistic fallback to full
verification just for such changes removes all 56 fits. Do not tune
the lock, train a selector or call this a deployable repair policy.

**D057 decision to model · what must actually stop to admit a
repair?** Compare the D056 verified transfer with a second immutable
name under its own observer. Can a complete candidate be synced and
read back before draining the old view, leaving only the checked
selection and retirement under exclusion? Give the control the same
early work wherever possible. If both need the same proof, keep the
simpler one. Removing the measured readback interval entirely would
reduce the Live critical work from 2.133 to 0.281 s per second at
138/s. That is a counterfactual, not free verification. Account for
the staging lanes, protected selection, scratch, revoked readers,
root/key replacement, interrupted publication and stale files.

First bound the physical unit. A lost site might require every
member of a co-placed group; sparse repairs need not. At 128 sites
and 64 volumes per group, even charging *only* an extra read per
unneeded member requires at least **56 of 64** useful repairs per
group on a uniform schedule. At 24 sites and 512 volumes the floor
is **489 of 512**. These optimistic bounds spend all post-Live
margin. Distinguish actual loss correlation from an assumed batch;
never wait for unrelated work. Keep the 900 s and weekly deadlines.

Test a candidate that loses its binding while the old view still
serves and a reader that straddles withdrawal. A damaged standby
must not poison a still-authorised old selection or silently become
eligible. A withdrawn grant must never return. Stop on missing
coverage, unbounded retained copies, a second pass, or no path to
both the resource and service budgets. Protected commit latency,
independent placement and the 10 PB map remain separate gates.

**D056 admission · distinguish a paid repair from a second acquisition.**
Give full-volume verification **all three donor reads and the target
readback**. Compare with retaining the other continuously observed
immutable holders. Neither arm needs a new authority or can trust
an inode number alone. The change is the scope of invalidation.
Read back the installed, synchronised replacement through the same
descriptor that would serve reads. Withhold service until selection.

For Guarded scattered at 2 PB, try both 105 pack repairs/s (a
proportional share of cold readback) and the 138/s all-repair
sensitivity at 24 and 128 sites. Charge both an extra 64 B per
4 KiB on four transfers, two guarded pages for the root and two
for a selection journal. At 138/s this costs 33,667,584 B/s. Even
at 105/s, full verification would add over 344 MB/s for the key
table and usually one more pack. Count the extra pack only when
the second omitted site is not among the other four roles.

Test this difference on actual repairs, not just copies. Stage
privately while the old grant works, then drain it, retain
uninterrupted observation of every other selected file, and verify
the replacement before activating it. Include an absent role with
another still missing. Try to invalidate a retained or new binding
on either side of readback. Charge a second copy, failed handoffs
and group amplification separately. One globally paused reader
cannot spend even 7.247 ms per change at 138 repairs/s. Measure the
pause and do not equate a traffic fit with service availability.
A saved read must not depend on replaying stale evidence.

**D055 · pivot from checking every file to paying for changes.**
Keep the [local ownership fence](architecture.md#d055--fence-the-reader-before-changing-a-volume)
as an experimental control. Across [48 paired sweeps](verification.md#fenced-volume-reads--2026-12-18)
the answers and read charges agreed. Mean time fell from 89.71 to
59.25 µs. The writer now has to drain readers, revoke grants and
verify a changed volume. An owner restart must reacquire everything.
This is not a reason to optimise polling or prescribe a group size.

Of 480 ownership prices, 63 passed the **conditional** traffic,
memory and host-limit screens. All were at 2 PB. None passed with
a second scan at growth, a group scan on every change, or the
measured durable decision. Even perfect group selection cannot
fix those failures. The five-role grouping model is not a measured
deployment, and the local owner cannot assume a remote writer obeys it.

**D056 decision to model · can one paid readback establish custody?**
The [placement ledger](research/mount-order.md#price-a-complete-placement)
already pays to verify new cold bytes and read back cold repairs.
Compare D055 full-volume renewal with independent immutable holders
as in [D049](architecture.md#d049--mount-a-selected-archive-using-live-custody).
Give both the same existing verification pass. Test whether the
reader can take over the **live, checked file** from that pass,
instead of reopening it or trusting a serialized digest. Require
complete coverage of the original ordered roots. Account separately
for every still-live holder and every changed, missing or retired one.

For scattered Effective at 2 PB, after push and the extra 900 s
recovery reservation, the first sampled fits leave **113,817,866 B/s**
at 128 sites and **58,504,902 B/s** at 24. With 153 changes/s a
uniform charge can cover at most 178 or 91 whole 4,160 B transfers
per change, respectively. A second read of one pack for each of 138 repairs/s
costs **509,783,040 B/s**. Price staging, private copies, authentication,
revocation, rechecks and failed handoffs against those margins before
building. Grouping must not make a single repair rewrite a whole group.

The distinguishing case is a verified replacement that loses its
binding between readback and selection while another reader asks for
an absence. Challenge an unchanged sibling, a revoked grant and an
interrupted switch too. Stop on a stale answer, a gap in coverage,
unpaid readback or no feasible margin. If the control can retain
the same proof for the same cost, keep it. Never carry live credit
across owner loss, wait on cold work to fill a commit window, or
substitute physical verification for audit. The 646,641 ns durable
step still needs a different dependency or protected device evidence
against 75,520 ns.

**D055 admission: move the check, not the authority.** Reuse the
two D054 histories, exact directories and paid key-table control.
A checked owner already assumes exclusive management of immutable
files. Compare visiting every live holder twice per request with
an owner that synchronously withdraws readers before any managed
change. Give that owner a local alarm for unexpected file changes;
an empty notification queue alone proves neither ownership nor
permission. Refuse interrupted switches, stale grants, missing
observation and unsafe re-entry. Revalidate an entire changed
volume against its original binding, and everything on restart.
Leave the original reader and its stronger per-file checks intact.

For scattered Effective at 2 PB, the 128-site margin is only
145 B/request. Even 64 B per site per query would cost 6.647 GB/s.
Instead model a 128 B round trip per site per ownership change,
including growth, churn and repair. If verification of new bytes
cannot supply the initial binding, 12 new volumes/s times 18.71 MB
already exceeds the margin. Test this cost separately. A global
recheck at the remaining bandwidth would take more than 400 days.

With the observed host limits one observer per volume cannot fit.
Price grouping immutable volumes per proof, including another
check of one whole group in 900 seconds **in addition to** urgent
restoration. At 128 sites, 64 volumes per group might fit the
descriptor and watch counts, not necessarily memory or replacement
work. Test the smallest safety dependency on real files before
building a larger layout. Stop if a nonwinning change silently
authorises absence, or if even ideal batching moves too much work
to the writer. Do not credit unproven remote protection, clock
bounds, independent placement or power safety.

**D054: keep exact column routing as a control, pivot to the
cost of proving that owners are still current.** The [split
reader](architecture.md#d054--index-complete-volumes-and-resolve-the-partial-cut)
resolved both D053 histories with no supplied winning volume.
On scattered effective-time reads, an exact prefix reduced key
lookups from 20,217 to 14,411. A column dictionary removed the
remaining lookups. The 2 PB, 128-site, 512 B model fell from
8.430 to **7.882 GB/s** with the same prefix and full audit.
Both histories passed the traffic and resident map screens at six
of ten placements, but **neither is a scalable implementation**.

The directory costs 824 B per scattered segment because the
observed 72 columns use only four time patterns. Rotating the
columns while retaining their histograms produces 64 patterns
and forces fallback everywhere. At 10 PB the adaptive scattered
map requires 5.236 TB against 2.048 TB; even the paid path fails
with wider incoming links. A 32-tick global span and short IDs are
fixture limits. Do not train on those patterns or repeat this
experiment with more copies of the same histories.

**What could change admission?** [D054](verification.md#cross-volume-temporal-columns--2026-12-18)
checks the live files of *every* volume before and after each
query. At the scattered 2 PB rate, carrying that rule forward
would mean 2.23 quadrillion holder checks/s. Test whether a
protected, generation-bound ownership directory can invalidate
a view without a reader walking every file. Compare with the
same indexed log under checked immutable ownership. Charge the
writer, epoch fencing, proof renewal, stale readers, repair and
recovery. A cached absence after an unnoticed change refutes it.
At 128 sites, another guarded page fits on at most 3.4858% of
effective-time requests, and the optimistic logical map has
4,388 B per volume left before wider links. Model this first.
The hot clock, priced media, wider time distributions and proof
of independent placement remain separate constraints.

**D054 admission: separate finding the volume from finding the slot.**
Reuse D053's two ordered histories. Split each into two four-generation
volumes without changing any record. Check the full ordered root prefix
and global predecessor links, not just the winning file. At the cut,
inspect the partial volume exactly. For earlier complete volumes try
exact key/time presence masks in a 64-way hierarchy. A wide time span
must fall back to exact search, never certify absence. Give the paid
key table the same prefix index as the challenger.

The scattered control needs at most 118,130,617 B/s of routing at the
2 PB, 128-site, 512 B price. Even a single key sector per hit costs
244,067,904 B/s. Independent 19-way times on 36,864 versions would
take about 19,575 B for the times alone versus 17,894 B for two
complete maps. But transposing *observed* 64-cohort columns reveals
four time patterns after subtracting the first time modulo the
observed span, and nine binary key patterns per scattered segment.
A lossless dictionary, offsets, stamps and prefix masks predict
about 4,560 B per four-generation volume against 8,947 B at 2 PB.
At 10 PB the allowance drops to 1,783 B; price the paid alternative
there too. Do not use the generating formula or grant audit credit.

Compare all D053 cuts and refusals, both read widths, missing roles,
reopening and prefix damage. Retain the sparse control where smaller.
Stop on any changed answer or uncharged fallback. A local fit only
admits a new assumption to test: charge the full prefix at scale,
its replacement and any larger identifiers separately. Reprice
urgent repair, audit and growth. Do not replace the measured hot
decision with a hypothetical clock.

**Transfer control.** The initial D054 comparison removed all
key reads in both profiles. Test whether the saving depends on
hidden synchrony: rotate each visible ordinal's times by its column
number within the 64-cohort segment. Preserve every key, width and
per-column time histogram. Count exact patterns, exceptions and
descriptor bytes, using the same caps. This is a representation
test only: never substitute altered times for the selected history
or claim its measured query rates.

**Keep grouped ownership and exact exceptions, not a general
one-read claim.** [D053](architecture.md#d053--select-across-eight-generations-in-one-verified-volume)
found the right version across eight consecutive generations without
a supplied generation ID. The sparse correction history needed
6,274 instead of 27,592 read calls for the same effective-time
requests. The high-variation history correctly fell back in every
generation. One owner per eight generations cut the sparse map
estimate at 10 PB from 4.902 to **1.807 TB**, below 2.048 TB.
It also made reacquisition and isolated renewal much larger.

At 2 PB the sparse 512 B case fits six of ten modeled placements
for all three alternative access patterns. The scattered case
fits **none**. [Results](verification.md#cross-generation-directories--2026-12-18)
at 128 assumed sites put effective-time demand at 7.867 versus
8.651 GB/s. Even the sparse case can afford an additional 4 KiB
directory read on at most **3.8528%** of those requests. A
supplied volume is still not a global authorization or index.

**Test what must be resident for the scattered history.** The
strong control is a perfect generation selector, not eight paid
lookups. Even giving away all misses, one route sector per hit
would cost 8.126 GB/s there. At most 0.4841 extra sectors per
hit fit including *all* routing. Compare a resident key/time
directory that directly locates the last eligible slot with a
bounded fallback on exceptions. Check whether the necessary
information can fit before building. Do not use the generator
as an index. Charge the global prefix, partial final generation,
restart and independent placement. A different non-point budget
is necessary if even exact routing cannot cross the gate. The
measured durable decision and the priced media boundary remain
independent blockers.

**D053 admission: who chooses the generation?** In Guarded 3+2
at 24 independent sites, D052 leaves only 86.33 MB/s at 2 PB
even with every route resident. Another 512 B + 64 B read for
every hit would cost 244 MB/s. At 10 PB more bandwidth is assumed,
but only **445 B per 64-cohort generation** are available for
the map. Owner stamps and the outer address alone take 770 B.
Grouping eight closed generations reduces that to 96.25 B each.
An exact template with eight key/time exceptions, presence bits,
slot widths and offsets is estimated below 300 B before ownership.
So test the grouped layout, not a different price for the handle.

Use two new continuing Guarded histories, eight generations each.
Vary key membership and time independently, including late
corrections, moves, gaps, equal times and a high-variation control.
Require a query by key and cut, with or without effective time,
not a supplied generation. Compare exact resident exceptions with
the original paid key table on the same protected files. Fall back
if the description is too large. Keep absolute slots, predecessor
links, per-generation checks, a full audit and all urgent restoration
charges. Charge the larger restart and isolated renewal, test losses,
and never block an ACK to fill a file. Show the cost of crossing
another ownership boundary separately. A local eight-generation
answer does not pay for a global directory. Stop if the full map
or traffic already fails or a missed generation can certify absence.

**Keep the exact route projection; stop trying to pay for
arbitrary effective-time lookups with foreground verification
alone.** [D052](architecture.md#d052--factor-temporal-routes-without-changing-the-history)
checked the same 606,208 selections on the original files.
Even a free perfect record of checked values and the entire
selected key copy leaves Guarded at **8.009 GB/s** in expectation
under the specified dispersion. Rotating all three key copies
is a different, unmeasured schedule, not a saving we can claim.

On these repeating histories, storing the verified key order once
and the exact times separately removed the lookup read. At 2 PB,
Guarded 3+2 over 128 assumed sites, projected effective-time
demand fell from 8.171 to **7.866 GB/s with no audit credit**.
At least 55.961% of this shape's traffic and inventory must accept
the smaller route in the proportional mix. Across all four shapes
at that placement, the threshold is **81.1975%** because short
histories need more resident maps. The [intersection](verification.md#factored-temporal-routes--2026-12-18)
is conditional on 512 B service and free access to a selected
resident history. The 4 KiB and 10 PB screens still reject it.

**What would change admission?** Determine what an *arbitrary*
key, cut and effective time must read to choose the generation.
One extra guarded page per request already raises that Guarded
case to **10.143 GB/s**. Compare exact summaries across generations
with independent key and time variation, migrations, ties and late
corrections. Include fallback and the directory itself. Do not
infer recurrence from the generator, pool evidence across domains
or train a predictor to certify absence. At 10 PB the shortest
history has only **198 B per generation** for the whole map,
less than even its 148 B projection plus 66 B address before
stamps. Test larger units of live ownership, not a smaller handle
on the same unit, only if the full budget can close.

The separate [ordering comparison](research/route-order.md#durable-ordering)
keeps the one-step indexed outcome log. A 64 B mark is cheap
only after protecting the referenced history. At 10 Gbit/s with
an illustrative 32 µs per serial durable step, staging the record
then marking it already exceeds the Guarded window. The single
step leaves 27.136 µs for everything else. Require evidence for
the actual record, independently powered survivors and majority
application, not a published small-object latency.

**D052 admission: count distinct physical checks before choosing
a bitmap.** Keep the D051 indexed log, all files, repair deadlines,
two omissions, 20% reserve and decision clock. Cycle the same
effective-time trace, independently assigning each hit to a uniform
generation. In Guarded, 3,567 hits land on only 1,717 coordinates.
At 2 PB the planning estimate is 822 distinct slots per generation
per month. Give a perfect incremental verifier all of them, with
no memory limit, no lost holders and no gap charges: about 149 MB/s.
Even adding the entire one selected key copy gives only 162 MB/s,
short of the 171 MB/s needed. Check this bound with directed rounding;
compare dense, hierarchical and sparse exact records. Do not build
an audit tracker that fails even with free perfect evidence. Show
rotating all three key copies separately, not as work performed.

**Alternative: remove the paid route, not the audit.** Test a
lossless factorization of the already verified temporal coordinates
at acquisition. If the ordered visibility, write widths and keys
repeat, and each repetition has one common effective time, store
the pattern once plus exact times. Otherwise use the original index.
Never infer an absent key or time from a sample. Give this facility
to the same indexed log, with no cross-organisation sharing. Charge
all original copies and their full audit; never credit a smaller
resident index against stored inventory.

The 128-site Guarded 3+2 model predicts that avoiding at least
55.961% of effective-time route traffic suffices for the pool;
eliminating it would cost 7.866 GB/s. Compare on the **existing**
selected files. Check every answer, gap, degraded read, fallback
and restart; price irregular traffic, resident and paged selections
and both transfer sizes. Reject on any changed answer or hidden
cost. Stop tuning if even the favorable case cannot fit. Keep the
separate power-protected decision dependency visible throughout.

**Pivot: retain the sector reader, reject dispersed audit sharing
with whole values in memory.** [D051](architecture.md#d051--measure-the-read-boundary-and-the-lifetime-of-verification)
read the same files in 512 B and 4 KiB units. At 2 PB, Guarded
3+2 and 128 sites, even the favorable sector model needs 8.110 GB/s
for latest-at-cut lookups. Reusing values while closing one generation
at a time brings it to 7.900, below 8 usable. But for independent
uniform generation arrivals even an oracle scheduling those closes
leaves at least **8.082 GB/s** in expectation. Effective-time reads
miss even with the measured generation-local sharing. A caller
already holding a version ID needs only one read; retain that path
without treating it as an arbitrary key lookup.

**What could change the decision?** Change what must stay live
between a point check and an audit, not the order of the same
reads. A byte of a verified sector in this design still costs a
byte of memory until the pack digest closes. Compare independently
checkable physical subunits and a bounded, fail-closed record of
which ones were checked. Give the indexed log the same facility.
Even one bit per cold committed value would take **527 GB** on
this Guarded placement against **368 GB** left after optimistic
selection and stamp charges. Missing evidence may force an extra
read, never a skipped check. Price the record, authentication,
surviving checks, gaps and restart from zero. No learned policy
can beat the [whole-value bound](research/sector-order.md#dispersed-arrivals).

Before a new implementation, require a credible path to saving
at least **171 MB/s** on effective-time traffic including the
cost of finishing the audit, or change the underlying placement
and non-point costs. A 4 KiB service needs 9.232 GB/s for the
same latest-at-cut arm even *giving away the entire audit*.
Establish the priced media boundary and the independent, protected
decision service separately. Neither a 512 B Linux completion nor
the assumed 32 µs decision supplies that evidence.

**Admission: which layer pays for a small read?** Reuse the
checked D050 64-cohort histories and 2+2 and 3+2 placements. At
200 MB/s of 472 B hits, a single 512 B request costs 217 MB/s
before loss. At 16 sites, the Guarded 3+2 cost after two cold
omissions is already 640 B per answer against the old 525 B
margin. At 128 sites a second 512 B lookup plus 528 B for data
still exceeds 1,036 B. A preliminary repack estimate with cold
metadata and index storage puts Guarded at about 8.06 GB/s for
two reads versus 7.86 if disjoint verified values can also pay
for their physical checks. These are planning estimates, not credit.

Give the indexed log and the value reader the same compact slots,
direct coordinates and verification schedule. Keep every control
and rejected value. Bind each small slot to its original history,
generation, position and ordinal. Compare a previously identified
version with a temporal key and cut that have to find their own
version. Charge the resident selection, the on-disk route and the
cost of retrieving it. Compare sector and whole-page transfers on
the **same** protected files. Separate requested bytes, Linux task
charges, lower block-device traffic and unknown flash work. Count
neither a cache hit nor a returned byte count as physical proof.

Reject any altered selection, false absence, stale evidence or
unrecoverable transcript. Charge damaged and withheld holders,
full verification after restart, renewal, the first 450 GB in
900 seconds and the D048 hot clock. Stop if route plus payload
already exceeds the 2 PB peak budget. Treat a missing measurement
as unknown and a successful host-side test as a prerequisite only.

**Check the lifetime of shared reads before admitting a fit.**
The preliminary sector ledger fits Guarded latest-at-cut reads
at 128 sites only with more than 109 MB/s of verification savings.
The reader retains each 512 B contribution until closing a pack
audit. Compare the favorable full sweeps with hits dispersed
independently over generations. Bound the latter even if an oracle
picks when to finish each generation. If even this average cannot
pay, reject ordinary sparse traffic on this path. Do not re-run
the local measurement or use the order of its sweeps as evidence
of real arrival locality.

**Pivot: keep a verified bulk export, not a sparse-service claim.**
[D050](architecture.md#d050--separate-value-access-from-the-verification-unit)
returned every committed version while freshly verifying an immutable
generation, without a second body read. On Guarded at 2 PB, 3+2
over 16 independent sites and 64 cohorts per generation, the
modeled pool fell from 8.197 GB/s to **7.839** by sharing eligible
physical checks. Fetching the values again in groups of eight
cost 8.386. The first passing density was 1,288 of the generation's
4,608 values requested together. It is not an option to delay a
single request until 1,287 others arrive.

Even with free lookup and the checked sweep's sharing, no independent
point workload fit at 2 PB. The [comparison](verification.md#compact-value-generations--2026-12-18)
also shows why not to tune handle counts: a larger unit amortized
installation, but replacing one damaged 4 KiB page in a 3+2 Open
pack raised the recheck from 16 KiB to 1 MiB. No measured decision
service fit and no entire resident routing set fit. Keep dense
and eight-per-page layouts as controls. Do not train a selector
to infer demand that is not present.

**Distinguish a value address from a funded physical read.** At
423,729 hits/s, Guarded's cheapest non-point work leaves at most
**1,036 B per hit** even with 128 sites. At 16 sites it leaves
525 B. Those bytes must cover routing, integrity, degraded reads
and data, before any proven sharing. Test whether the storage
boundary can actually serve small authenticated slices, including
the cost of obtaining the coordinate. Give the indexed log the
same layout. Charge the full lower-level page if a finer request
only hides the rest of a read. Stop if a protected route plus
the surviving payload already exceeds the margin. Treat a separate
point service as additional provision with its own audit, growth,
repair and erasure costs. The hot decision dependency and the
independent failure map still need their own evidence.

**Admission: can value reads pay for part of verification?** D049
already rules out installing a larger handle over the same bytes.
Keep its hot charges, 500 MB/s urgent restoration, helper losses,
30-day audit and 20% reserve. Test a *cold representation* on 64
successive cohorts in one history per shape, not 64 copies of a
fixture. A 472 B value can occupy one of eight slots on a 4 KiB
page. Keep the full successful and rejected inputs, previous versions,
observations and controls. Give the complete log the same direct
offsets and checked pages. Compare dense values with aligned slots,
and with placing the reversible metadata in the 320 B page tails.
Compare equivalent complete-input and direct-value reads separately.

An initial optimistic 128-site calculation with compact metadata,
no point routing and one body page still needs about 8.66 GB/s for
Open and 9.34 for Guarded. Uniform hits over a month might cover
about 0.73 GB/s of unique value pages at that density. That changes
the Open decision near the limit but does not pay for Guarded.
Test actual page footprints and the break-even for already grouped
hits. Count a physical page once **only** after checking that exact
holder and generation. Never credit an unvisited parity page,
an omitted source, an old epoch or a repeated read. Pay for all
uncovered pages. Compare concentrated and dispersed traffic, and
give the log the same verification credit.

Charge the larger unit on a damaged page, holder restart and
isolated erasure. Distinguish a supplied checked coordinate from
locating an arbitrary cold key. Reject on any changed result,
omitted input or false coverage. Stop if even ideal routes and
eligible sharing leave the 2 PB peak out of reach. The D048
decision clock remains a separate failed gate. No new authority,
unverified deployment or learned selection is admitted here.

**Separate control: when is a whole scan cheaper?** The initial
compact comparison put Guarded's eight-at-a-time routed demand
at 8.648 GB/s. A reader that already needs **every committed
version of a sealed generation** may be better off returning them
while checking all the files. For 64 cohorts, 3+2 and 128 sites,
before guard rounding the old capture suggests about 417 MB/s to
open and verify the full set at 200 MB/s of answers. Against
7.581 GB/s before point work, that is close enough for the price
of verification to change admission. Reprice the actual acquisition,
including guards, routing and unavailable holders, with zero credit
and then with only fresh, generation-bound physical checks. Compare
returning the decoded results with fetching them again. Determine
how much of the generation must be requested. Never bill a scan as
uniform sparse service, grant credit to unvisited archives, or wait
for later callers to fill one.

**Pivot: keep the protected reader, not per-archive custody at scale.**
[D049](architecture.md#d049--mount-a-selected-archive-using-live-custody)
opened an already checked archive from a 4 KiB root without replay.
All 136 two-loss cases returned the exact selected history. When
the owners restarted, the same root was insufficient. For three
data roles, even a deliberately cheap 88 B per live handle would
need 11.65 TB at 2 PB on the Open input. The usable map allowance
is 2.048 TB. No credit survives the loss of the checked owner.

The [cost check](verification.md#protected-archive-mounts--2026-12-17)
found **0/344** resource fits at 2 PB. Reserving the first 450 GB
in 900 s eliminated all 14 weekly-only fits. Giving away every
point read still leaves a minimum 8.082 GB/s against 8 usable.
An assumed 32 µs decision cannot fix this. At 10 PB, where the
model adds provision, 156 resource rows fit but **none** pays
the measured decision step. No more sites, cache tuning or learned
selection among these arms can qualify the measured path.

**What would reopen the question?** Distinguish a cheap verification
unit from cheap access to a small value. Compare a protected, larger
immutable generation with direct per-value reads against the indexed
log given the same roots and verification schedule. Charge the
extra rewrite and reacquisition after a small loss or erasure.
For Guarded 472 B hits, even free routing **and** free whole-inventory
audit leave at least 8.466 GB/s with the measured page footprint.
With a single body page and both gifts the minimum falls to 7.502.
Those gifts are not available: require a funded way to reduce
**both** the point footprint and competing maintenance, without
dropping the urgent restore reservation. Model this before any new
storage rollout. Require separate evidence for the hot decision
dependency. Do not assume a new authority merely from a mount.

**Admission: what does a surviving owner buy a returning voter?**
For D048 Open, a full installed copy costs 73,728 B per member.
Give both the indexed log and the shared reader a 4 KiB root with
exact routes and authenticated page and holder identities. Duplicating
that root per bounded archive implies about 181 TB per copy at 2 PB;
do not assume it all fits the 2.048 TB map allowance. The earlier
4 KiB marker already missed every budget. No alternative authority or
new timing schedule is admitted. This is an offline comparison of
the *other* prerequisite: accessible, verified history after loss.

Compare full local copies, shared triples and systematic `k+2` packs
for `k=2,3,4`. Lose one site and withhold one more cold source.
Predict one root read per returning reader with at least `k` live
owners, not after their evidence is lost. Test every surviving set,
wrong generations, a damaged earlier run and replacement under an
open reader. Charge the full owner checks, no grants from a file
name, no warm credit after owner restart and no ninth replay.

At 2 PB distinguish distribution across more independent sites
from more slots in four domains. A rough two-data estimate for
Open at 32 sites is 7.67 GB/s against 8 GB/s usable **before**
the new root space, cold map probes, actual page rounding and
repair checks. Reprice the entire service including these costs,
the slow link, growth and renewal. Preserve the older 4 KiB demand
and separately ask for the same useful rate in 472 B hits. Compare
with free routing and an assumed 32 µs decision as ceilings, not as
measured resources. Stop on false coverage, divergent reads, an
unfunded owner rebuild or a joint failure even with perfect selection.

**Restore the peak reservation before judging placement.** The
seven-day calculation alone left 14 apparent 2 PB resource fits.
All restored just 113–201 MB/s per target. Frontier's observation
that every site already exceeded 500 MB/s no longer holds after
spreading the work over up to 128 sites. Keep those weekly rates
as a diagnostic. Apply the [Topology rule](research/topology-protocol.md):
reserve 450 GB in 900 seconds. Raise cold restoration proportionally
across data and roots if hot plus cold is below that rate, including
all helper reads, writes and readback. No smaller loss-unit credit.

**Equivalent representation, failed device screen.**
[D048](architecture.md#d048--read-an-indexed-outcome-log-without-reinstalling-it)
served the generated cuts from the same bytes a complete indexed
outcome log can store. Calling it a fused vote run did not save
another write. Keep the log. For three open windows the two files
totaled 147,456 B, versus 634,427 B of ledger and serving frame
growth for the full D047 control. This is a storage prerequisite,
not a replacement transaction service. A 472 B point hit now fetches
about 2,340 B of transcript.

None of the [640 measured windows](verification.md#indexed-outcome-files--2026-12-17)
fit even if the split body barrier was free. The quickest paired
4 KiB step cost 646,641 ns against 120,832 ns. Do not tune dispatch,
page alignment or a learned device selector on this path. Reopen
the device question with independent, power-protected measurements
or a different irreversible dependency, not a published raw SSD
latency. The [two-survivor bound](research/origin-015.md#what-if-the-log-is-fully-pipelined)
still applies to proposals that pipeline the same events.

**Distinguish fast access from full recovery.** A returning voter
missing an earlier eight positions cannot pay even one more uncertain
position. A protected shared history could change *which positions
are missing*, not what counts as a position. Test whether two
survivors can directly open already verified, independently placed
runs at the selected generation without reading every earlier
directory. Give the indexed log the same external roots. Compare
with paying for a full local prefix on every eligible voter. Charge
root publication, cold lookup, repair while growing, renewal, and
loss of the fastest source. Require a concrete failure map and
capacity at **2 PB** before implementing an alternative authority.
Stop if an earlier hole is only hidden by a pointer, if recovery
requires rebuilding the prefix, or if even the best placement fails
the cold-service and decision budgets. Do not count moving the
same required durable step to another owner as removing it.

**Admission: is a separate install actually necessary?** Before
another service schedule, test one physical prerequisite and one
failure boundary. Give the strongest complete outcome log the same
covering directory as a fused vote run. If their bytes and dependency
edges coincide, measure them **once**. Compare that single write with
staging the identical bodies first, then persisting the directory.
Neither storage operation alone grants permission to serve.

Reuse [D047's](research/wave-order.md) checked inline histories.
Their largest window has 18,822 B of input transcripts. One 4 KiB
page of routes and one aligned copy of those bytes need 24 KiB,
or 203.4 MB/s per voter at 15,104 useful B per 120,832 ns. Even
[Frontier's](research/frontier-029.md#what-would-the-device-have-to-do)
best buffered marker exceeded that period by 4.95×. Test prewritten
XFS extents with direct synchronized I/O against buffered write and
data sync, on both active files together. Give away preparation,
network and consensus; bill the separate body barrier and also show
the optimistic result with that barrier free. Stop local scheduling
work if even the necessary device service fails. No new hardware or
power-loss claim follows from a host timing.

Challenge an earlier gap before a reply-dependent guarded update.
Check every cut, receipt and payload against the old evidence.
Distinguish an authenticated directory from surviving coverage;
charge missing decided positions plus the uncertain suffix, never
more than eight. Reject false absence, stale retries, a ninth missing
position or credit based only on a pointer. Price how much must
already be present on a returning voter. This is a bounded storage
and takeover test, not a replacement for the quorum protocol.

**Pivot: do not move the same installation earlier.**
[D047](architecture.md#d047--preinstall-private-catalogs-and-release-one-window-at-a-time)
overlapped private successor work with release in all 160 eligible
voter intervals. For three open windows that cut median time through
drain from 154.52 to 124.68 ms against serial preinstallation.
Witnessed inline publication took **76.50 ms**. None of the 160
matched alternatives beat it on first ACK, last ACK or drain.
Keep `InlineSeal` as the local control. Retain the private path for
dependency and recovery experiments, not as a production policy.

The [absolute screen](verification.md#preinstalled-waves--2026-12-17)
failed even after giving away all decision time, cloning, validation,
retirement and client work. Installation alone exceeded the budget
by **at least 127×**. Free installation would not suffice either:
the minimum sum of slower-voter acceptance calls for three open
windows was 11.78 ms against 0.362496 ms. Do not tune the lookahead
depth, add more retired handles or train an arm selector.

**What could change the decision?** A different authority would have
to avoid both serial services. Compare a complete outcome log with a
bounded, directly readable index against an indexed run that is
itself the durable vote body **and** the serving data. Give the log
the same input reuse, direct reads and independent preparation.
Ask which bytes must be written again before another eight positions
can be admitted. Charge the displaced work to lookup, index renewal,
failed installs, erasure, repair and takeover; a queue that grows
with uptime is not a saving. If both have the same surviving bytes
and dependencies, keep the log.

Require a credible path to one durable and applied majority per
120,832 ns on the open input, including service when one member is
down. Test the device and failure assumptions before another engine
schedule. A first falsifier is a missing earlier run followed by a
reply-dependent guarded update: the two survivors must recover the
exact visible prefix and retries with no more than eight positions
to resolve. Reject a design that needs an unissued choice, a ninth
replayed position or a serial rebuild before serving. Independent
site latency, cold reads and whole-site repair are still unqualified.

**Admission: can private installation run ahead of ordered release?**
In D046 InlineSeal the blind window spent a median 22,884,859 ns
after ACK through drain. Even its cheapest acceptance ledger call
on the slower voter took 1,881,338 ns against 120,832 ns. Overlapping
calls on that same writer is not a route to the target. Test a
different dependency: preinstall complete, directly addressable
serving catalogs for already invoked windows, then select one at a
time. Allow a successor to build during the earlier vote. Fold the
previous proof and its installed catalog identity into the next
acceptance. No second window can vote before the first is learned.

Like [Mako](https://www.usenix.org/conference/osdi25/presentation/shen-weihai),
distinguish private execution from a reply. Like [Minerva](https://arxiv.org/html/2602.21566v2),
separate available batches from the chosen cut. Neither supplies a
client's unissued input, our durability assumptions or an exemption
from the [two-survivor bound](research/origin-015.md#what-if-the-log-is-fully-pipelined).
Compare InlineSeal and a one-window preinstall control with bounded
lookahead. Charge cloning, owner writes, verification, idle workers,
every durable decision, abandoned work and final closure. Predict
later preparation overlaps release only for already supplied inputs,
without more than eight unresolved or replayed positions. Kill the
process around a second vote, lose a member, and check the exact
visible prefix and retries. Reject on divergence; stop tuning this
schedule if even free decision service leaves installation over the
useful-byte budget. A local clone is not another failure domain.

**Charge retirement separately.** An initial three-window pass
included destruction of the previous catalog handle in activation.
On open inputs the median of within-run application medians was
14.74 ms with lookahead versus 0.10 ms inline. Closing the retired
handle is not the decision. Cross immediate retirement with a
bounded queue of three old handles in both preinstalled schedules.
Include closing every one at drain; keep the catalog files themselves
in the storage bill. Distinguish a quicker reply from a smaller bill.

**Pivot: keep witnessed inline activation, not a second durable
deposit.** [D046](architecture.md#d046--publish-a-checked-cut-over-bound-frames)
verified a common serving cut without decoding the accepted commands
again. Both layouts won all 50 matched application rounds with
witnesses. But on large blind writes the reference vote's 30,629 B
saving required 33,807 B of earlier storage plus another sync. It
lost all 50 start-to-ACK comparisons against witnessed inline.
The inline control also kept final traffic flat at 6,322 B for both
32 and 472 B per value. Do not attribute that saving to the extra
deposit or train a chooser to close the ingest gap.

The [new bounds](verification.md#verified-cut-publication--2026-12-17)
reject another local change to the same serialized schedule. Even
removing both entire final rounds leaves at least 157,903 ns against
120,832 ns for 15,104 blind-write bytes. This counts orchestration and
instrumentation, not an intrinsic agreement lower bound. Distinguish
what must wait for a **previous reply** from work that can proceed
on independently issued inputs. A competing schedule must account for
the eight-position ambiguity limit, exact cut availability, sustained
installation capacity and loss of its fastest resource. Price it
against a log with the same frame checks. Faster call dispatch alone
cannot pay the ledger, draft and drain costs. Cold service and whole
site recovery remain independent failures.

**Admission: can the majority publish a checked serving cut by
reference?** Replaying D045 Delta with both entire vote and learn
rounds free still leaves a minimum 217,317 ns before, between and
after them on the blind input, against 120,832 ns. The wide race
leaves 314,247 ns against 60,416 ns. The leader still sends complete
inputs and reconstructs the chain from their bytes. Changing only
the way a voter reads its ledger cannot cross the gate.

Use [Narwhal's separation of stored content and ordered digests](https://arxiv.org/html/2105.11827v4)
without importing its Byzantine or network assumptions. Compare an
inline log and a log referencing a prior durable deposit. Give both
the same local precheck, term-bound handle, short final dispatch,
parent plus input-digest plus verdict chain and private draft. Cross
each with full command resolution versus a single-use witness over
the actual durable frames and current indexes. The latter must not
skip content integrity, authorize missing inputs or survive an election.
Expect no payload-dependent final messages, smaller reference votes
and no command decoding on witnessed activation. Charge early writes,
every frame verification, changed-parent work, installation and
recovery. Exercise cold misses, damaged content and voter loss.
Reject on any changed cut or retry, and stop refining this schedule
if even free exclusive commit time still misses the useful-byte bound.

**Pivot: retain incremental checks; change how the serving cut is
published.** [D045](architecture.md#d045--reuse-observations-not-transaction-decisions)
confirmed the two-touched, one-changed prediction. In the wide race,
median final validation fell from 2,487,653 ns with a full check to
34,564 ns with intervening effects. The latter fits 60,416 ns, but
its *fastest* path through preparing the durable vote took 194,882 ns.
Across all 200 samples, even removing the entire vote did not yield
one fit. The application round alone missed every budget. Keep
single-use validation evidence as a control. Stop tuning predicate
lookups or choosing between these five arms for the absolute gate.

The [measurements](verification.md#incremental-certification--2026-12-17)
separate two dependencies: binding a complete command to its ordered
predecessor, and resolving the accepted run before activating its
serving cut. An alternative must change both. Compare the direct log
with a design that prepares immutable, position-independent changes
and applies a short ordering record over already verified local
content. The log gets the same content reuse. Check whether the
serving cut, per-position retries, range and ranking answers and
feed can switch together without a second pass over all payloads.
Charge invalidation, misses, installation and recovery after losing
one voter. A token without surviving content, an unbounded overlay
or permission to serve before majority application is not a solution.

**Admission: what can be checked before the final parent is known?**
Repricing D044 with the *entire vote* removed still leaves a minimum
554,749 ns for 15,104 B against 120,832 ns. A quicker validator alone
cannot rescue that schedule. Test the dependency of an outcomes-first
log on its final parent, not another sync or message format. Compare
the two D044 drafts, single-use local evidence for private application,
and two versions of the log with identical early work. In one, reread
only affected branch keys. In the other, update observations directly
from the complete ordered effects of intervening decisions.

[FoundationDB Algorithm 1](https://www.foundationdb.org/files/fdb-paper.pdf)
motivates the recent-write control. Count a key overlap as a reason
to recheck, **not** an automatic refusal. [Block-STM §3.1.2](https://arxiv.org/html/2203.06871v2)
compares read descriptors in a fixed order. Here an interactive
observation cannot be re-executed on the caller's behalf. Like the
private versions in [RCC](https://arxiv.org/abs/2607.19697v2), provisional
work is disposable; neither external choices nor votes are inferred.

Predict one update in a 16-key range with two time selectors will
touch two of 32 distinct probes but change only one. The effect path
should need no storage reprobes at the final cut. Invalidate on a
policy change, request collision, missing coverage or a new term.
Test changed order, branches, stale input, majority loss and retries.
Charge preparation, changed-parent validation, majority application
and drain. Stop on any differing receipt or cut. Even if the proof
survives, reject this publication schedule if the final path still
misses the useful-byte budget with exclusive ledger time removed.

**Pivot: faster ACKs did not buy a faster installation path.** In
[D044](architecture.md#d044--validate-the-order-at-the-voters),
combining validation with voting cut eight ordering exchanges to five.
Building the serving suffix during the vote also helped the direct
control. On 15,104 useful bytes the combined draft beat direct Carry
on ACK **12/12**, but only **6/12** through installation. Against
direct with the same private build it won 9/12 and 6/12 respectively.
Keep both draft paths for comparison, not as defaults.

The [replay](verification.md#voter-side-ordering--2026-12-17) rules
out buying a faster sync or selecting among these four schedules as
an ingest solution. Even with the ledger commit removed the best
large order took 2,563,477 ns against 120,832 ns. The fastest required
voter validation alone exceeded that budget. The learning round alone
also exceeded it, even with a draft. Do not tune the RPC encoding,
ledger format or draft builder in isolation.

An alternative must change **which work depends on the final parent**.
Compare a directly applied ordered log with a design that checks actual
read witnesses and builds immutable changes independently, leaving a
bounded check of intervening changes and a common serving cut. Give
the log the same precomputation. First count which checks genuinely
survive an intervening update, a policy change and a failed voter.
Charge the final prefix, cross-branch effects and installation backlog;
reject if it still needs a full serial validation or publication per
window. No predictions about unissued client choices, extra unresolved
positions, separate histories or weaker read barriers. The cold
service and recovery constraints below still apply.

**Admission: can the voters check the order directly?** D043's large
Carry samples spent a median 421,522 ns before the first voting call,
including 233,246 ns in a separate planner call. Giving that entire
prefix and the voting and application calls away would leave only
7/10 potential fits at 120,832 ns and none with the intervening writer.
Test the missing architectural assumption, not another deposit size.
Like the [deterministic order control](research/architecture-frontier.md#what-changed-on-one-integrated-history),
let replicas independently validate an identical, already invoked
input order. No client choice or predicate is predicted. Require the
same authenticated parent and term at each accepting voter. Require
matching outcomes, full acceptance and majority application as before.

Cross direct Carry versus voter-side planning with building the private
serving suffix during the durable vote versus after majority acceptance.
Give both paths the same overlapping work. Predict eight ordering
exchanges become five with one voter unavailable, but bill even the
unanswered input. Time validation and predecessor construction **inside**
the vote, the actual ledger call, any overlapping draft, learning,
acknowledgement and drain. Test delay across a competing write, a
stalled feed, uncertain outcomes and election after loss. Stop on any
changed cut or if even eliminating the ledger commit while keeping
the required validation and application cannot reach the byte budget.
No hardware, clock or weaker durability assumption is admitted.

**Pivot: keep direct eight with carried proof as the local control.**
[Late ordering](verification.md#late-ordering-and-recovery-reserves--2026-12-17)
kept large inputs out of the ordering packets and allowed new work
to commit between deposit and selection. It lost all 30 matched
start-to-ACK timings against direct Carry. In the large uncontended
case the cheapest observed order, even subtracting both entire vote
and application RPC intervals, still exceeded the planning budget
by 4.17×. Do not tune the deposit format or buy a faster sync on
that assumption. A new design has to overlap or remove work **before**
voting too. Price the current-head check, predecessor and actual
predicate validation, then force a delayed interactive caller and a
stalled feed through the same history. An order reservation is not
evidence that the missing decision exists.

**Keep selective parity as a conditional control, not an installation.**
The [range-level check](cell-benchmark.md#whole-range-reserves) met
the predicted 32-range floor on the long input. Adding 6.254% to
coded bytes would let its slow helper fit, but not the shared pool.
Both rules fit links on 14/15 histories and combined byte costs on
only 3/15. Even allowing one binding per 32 samples, just two fit
with degraded cold reads. The policies admitted the same cases;
even perfect selection between them buys no new fit. Do not train
a selector on these results. A competing design must serve cold
reads **and** reduce shared recovery work, not just redirect traffic.
Compare any new independent resource with buying direct provision,
and include loss of that resource.

**Discriminator: can a partial fifth share cover the actual paths?**
Keep the four original placements and [Okapi's](https://www.usenix.org/conference/osdi25/presentation/athlur)
distinction between read layout and redundancy. Compare uniform
fractional relief, buying faster links and adding a fifth row only for
selected **whole ranges**. On the long history the even-path estimate
needs 22.06% of one helper, but each of four paths can hold at most
24 of the 128 near-equal ranges. Predict at least 32 selected ranges.
Reconstruct each selected range with each possible original companion.
Charge growth, audit and the new sender's busiest path; keep the
original repair volume and the missing-reserve counterexample. Stop
before a physical rollout if another path or the shared schedule
still fails. No additional site or authority is assumed to exist.

**Admission: separate durable input from its place in history.**
[K2](https://arxiv.org/html/2504.01460v1) moves ordering work towards
transaction start. [K2+](https://www.vldb.org/pvldb/vol19/p3860-song.pdf)
separates provisional writes, status and finalization. [Borges](https://www.cs.utexas.edu/users/witchel/pubs/chen26sosp-borges.pdf)
publishes a matching cut and replay index. Do not assume their clocks,
hardware or cross-site guarantees. Try the opposite of allocating an
early slot: persist finished interactive inputs in parallel without a
position or a verdict. Order references only after a real caller turn.
Check predicates, uniqueness, policy and exact retries at the new cut.
Keep durable majority acceptance, majority application, every feed
position and the **eight-position** takeover bound.

Compare direct Eight with the same carried-proof option as the challenger,
and Span's prepared Log where its parent still matches. Challenge a
paused caller, another writer winning an absence race and loss of a
voter before installation. Predict no payload-dependent traffic on the
order path after deposit; charge staging, orphan bytes, reads, recovery
and final installation separately and together. Reject on any visible
unselected work, wrong decision or lost ACK. The measured local sync
floor already rules out 120,832 ns for eight 1,888 B positions. Test
whether the rest of the ordered path could fit **even with a free
decision device** before proposing new persistence hardware. A smaller
packet alone does not admit tuning or changing the ordinary service.

**Independent scale check.** Preserve D042's per-sample screen. Split
the cost of opening and binding from repeated history work and vary
how many samples one binding could cover. Recompute both repair and
return windows, including quiet work and ongoing growth. Also test the
strongest possible savings from a separate repair source. In the short
alternating case two opens correspond to about 4.107 GB/s at sample
density; even free points and donors still leave about 11.411 GB/s.
Reject a service-only change if the slow-site cut still fails. Neither
fewer binds nor independently available redundancy is established by
scaling a generated history.

**A read-only serving copy alone is ruled out.** The
[service bounds](cell-benchmark.md#cold-pages-and-separate-service)
confirm the one-page prediction: the long case misses by 27,950,841 B/s
before building or maintaining the copy. Moving data to an independent
path would require at least 5.125 GB/s provision there. Even granting
all point work for free, the four-lane full-site schedule exceeds the
shared budget on 10/15 inputs and the slow helper cannot send its
required bytes on **any** of the 15. On the long case that helper
alone is short by 254,662,861 B/s across its four paths.

Keep the authenticated packed layout as a control. A design worth
testing must change how much a surviving site owes or where the
required information already survives, **as well as** covering cold
reads. Compare with buying direct capacity and charge any pre-positioned
data through growth, loss and return. Reopen the service-only route
only if actual fault boundaries or provision change. The authoritative
decision latency and joint representative gates still apply.

**Pivot: stop tuning packing.** In the
[matched container trial](verification.md#packed-device-containers--2026-12-17),
four-lane contiguous reads took 17,730 file calls instead of 47,280
with equally packed stripes. They required 26% more donor calls for
the same recovery bytes. On the 128-range high-point case, even giving
each cold query just one 4 KiB page in each of two roles and free
addresses needs **13.728 GB/s** against 9.6 usable. No packed layout
covers the full slow-helper site loss. Keep the implementation for
comparison, not as a default. Neither smarter boundaries nor a learned
selector can remove those two constraints.

**Discriminator: is a separate point service enough?** Retain the best
packed control, its recovery schedule, verification, proof and visit
costs. Compare buying capacity on the shared path with a read-only
serving copy granted a single decoded page per cold query. Give that
copy free construction, placement, address lookup and upkeep as an
optimistic test only. Even this should need about 9.628 GB/s on the
high-point input. Then give it independent bandwidth and check what
remains on the original service. A helper still owes H across at most
four directed paths when a group is lost and another withheld. Test
even perfect balancing over the **whole** history. Stop if that cut
fails even with all point traffic removed. A real alternative must
also pay for the serving copy, growth, authorization, erasure, fallback
and recovery; never grant it independent authority or infer hardware
from an extra directory.

**Admission: separate packing from point fan-out.** Like
[Haystack](https://www.usenix.org/legacy/event/osdi10/tech/full_papers/Beaver.pdf),
seek inside larger immutable files. Keep the D041 control equally
packed. Compare interleaving every symbol with assigning each lane
the same count of **consecutive** symbols per range. Cap a container
at 32 complete extents, 128 ranges (one wider extent stands alone)
and 8 MiB per group. Do not wait for more input. Keep every original
file commitment; pay for an authenticated address lookup, the larger
replacement unit, temporary space and extra donor reads at boundaries.

At four lanes the 128-range high-point input predicts 1,560 → 64
files and 8,388,608 → 4,521,984 allocated B at 4 KiB rounding.
Six roughly equal frames should touch about 1.5 lanes per role rather
than four; the perfect lower bound is one. Even ignoring page rounding
the extra 312 B address per lookup costs about 312 MB/s on this input.
Reject a new default if savings are consumed by lookup and repair
costs, whole-site loss still misses, or acceptance needs speculative
future traffic. No change to authorization, the history, or durability.

**Keep the device layout experimental. Stop adding lanes.** The
[physical trials](verification.md#bounded-device-recovery--2026-12-17)
matched every predicted four-lane single-device link peak. Four and
eight lanes both cleared 14/15 single-device screens at the illustrative
1.5× price with a quarter-rate helper. For two lost devices that became
3/15 and 14/15 respectively. At full-group loss **neither** reduced the
replacement volume; no layout passed the slow-group screen. Alternate
routes remain conditional on independent paths. Keep the ordinary
layout and the fleet's actual failure scope as controls.

**Do not price a known target as automatic discovery.** The first-extent
check prioritized every empty-device case tested. One completed extent
can erase the signal. With a surviving incident hint and quiet verification
paid in the handback window, four lanes still fit 14/15; two indiscriminate
passes fit only 1/15. Neither a clean sample nor a prior pass is verification.
When there is no signal, retain the full discovery cost. The seven-range
counterexample remains. No new production policy is admitted.

**Change the physical read unit, not the number of lanes.** At 4.1 GB/s
of requested payload the four-lane long history projects 8.008 million
point read calls/s and nearly a trillion physical files at constant sample
density. Test whether a packed device-local container can retain the same
repair bound while avoiding per-extent file allocation and excessive
point fan-out. Give the control equal packing and account for the bytes
of a damaged container, offline devices and a complete site. If even the
perfect packing bound misses the declared service profile, change the
failure or service architecture instead. A physical fault map, prices,
representative history and durable decision evidence remain mandatory.

**Discriminator: discovering the failed device.** With a known target,
four lanes clear the single-device byte screens at 1.5× including a
slow helper on 14/15 histories. Walking every attached group twice in
the same window would leave only one. Check first-extent file presence
and lengths against a single authenticated row. Prioritize flagged
groups; retain the incident mask outside the worker as a scheduling
hint for an interrupted retry. Charge two probes and every recheck.
Do not count the sample as verification or ignore quiet groups: price
their scans and the returned group in the later window. Same-length
damage, a lost hint or a fault outside the sample must retain the full
discovery cost. Reject promotion without an observed fault boundary
and a service budget for both windows.

**Admission: test how much actually fails.** Compare the same original
4/2 slot files on one, four and eight paired devices per group. Model
whole-file assignment, contiguous quarters, 1 KiB round-robin blocks
and interleaved symbols. This is a variant of [declustered recovery](https://www.pdl.cmu.edu/PDL-FTP/Declustering/Thesis.pdf),
not a new code. A failed device removes one lane of both slots; retain
a whole other group offline. Include a second lost device, a lost
group and an interruption after replacement. Never divide the domain
or budget by the number of devices. Give the ordinary single-device
control the same automatic detector and target commitments.

On the width-32 history a quarter-speed directed link at 1.5×
provision allows 13,377 sample B. Predicted worst single-device
traffic is 30,322 B for whole files assigned by extent hash, 16,514
for contiguous windows, 13,633 at 1 KiB and **10,147** for four
symbol lanes. The last fits the link on 14/15 inputs before shared
work. Measure the price in fan-out, file allocation, separate units,
scrub and foreground contention. Reconstruct only affected symbols
but authenticate each complete target against the enrolled witness
before publishing. Do not claim donor, logical audit or absent-group
credit. Reject a new default on a site-sized miss, unbounded work,
or an assumed independent device. Keep routing as a counterfactual
until the failure boundary and channel prices are approved.

**Keep direct verification as the local control. Pivot from placement
to the failure boundary.** The [target-reader trial](verification.md#target-reader--2026-12-17)
reduced bytes across a real process boundary in all 348 matched cases.
Returning digests was slower than direct verification in **all 48**
isolated timing comparisons. The large high-point case moved from
10.415 to 9.268 GB/s shared including enrollment, but only under the
independence assumption. With the same bottleneck it needs 10.423.
Neither the 16-range high-point nor the short alternating case fits
even with separate verification. Do not enable a worker by default.

**Distinguish a bad route from a bad site.** No case covers a
quarter-speed helper group by placement alone. For **one** slow
directed path, byte splitting over both sibling alternatives with
one extra hop projects 13/15 fits at 1.5× with target hashing, versus
11/15 for the direct control given the same alternatives. A single
bypass gives only 3/15 with hashing. This is not a hardware result.
Before building a relay, require an approved fault boundary and prices
for independent channels. If paths share a bottleneck, reject the
bypass. Compare instead against the strongest no-relay control on an
architecture that bounds the amount due for replacement **per fault**
while retaining the whole domain, including simultaneous faults and
the cost of the additional units. Do not shrink the required history,
assume failures are independent, or count future writes as protection.

**Admission: one impaired path versus a slow group.** On the same
verified 4/2 link matrices, a surviving group must send H across four
slot pairs. Even ideal placement has a busiest path of at least H/4.
Compare buying more direct capacity against routing one slow edge
through the other live slot on either end, as a transport alternative
to [pipelined repair](https://www.usenix.org/system/files/conference/atc17/atc17-li_runhui.pdf).
No recoding or new durable pieces. Keep the complete read, handback
and enrollment bills. Charge every relayed byte twice across its two
hops. At 1.5× provision the 64-range example predicts a 27,206 B
diversion, too much for a single receiving sibling. Both adjacent
paths together may fit. Reject on an overloaded adjacent path,
exhausted shared margin or correlated loss of the apparent bypass.
Test this as a transport bound, not a hardware or service claim.

**Admission: measure the verification boundary.** Like [storage-node
deep scrubbing](https://docs.ceph.com/en/tentacle/architecture/)
and [local object auditing](https://docs.openstack.org/swift/latest/overview_architecture.html),
read the whole object where it lives. The difference under test is
whether a trusted reader returning a fresh file digest can change the
cost of interrupted 4/2 renewal, not whether a checksum can replace
authority. Compare D039 directly, a matched reader shipping every
byte, the ordinary one-helper recheck and buying more capacity.
Charge both directions, all target reads, writes and read-back,
enrollment, foreground and handback. Require the same fresh file
and generation checks. No new live service, external worker, or
transferable certificate is authorized by the experiment.

For the 128-range high-point terminal case, a fixed 112 B plus 77 B
per file predicts at most 8,120 B crossing the verification channel
instead of 1,098,394 target B. That is 9.123 GB/s shared, or 9.268
with enrollment, below 9.6 usable, **only** if the target has separate
capacity. Target write, read-back and recheck alone require 3.464 GB/s.
The smaller high-point and alternating cases should still miss. Reject
on a divergent answer, stale credit, shared bottleneck, or failure to
beat the provisioned control after paying for both resources. A local
process boundary can check traffic, not physical independence.

**Keep the bounded recovery path experimental. Stop varying catalog
size.** [Verified continuation](verification.md#bounded-recovery--2026-12-16)
removed full route replay and avoided repeated donor reads for verified
target files. It did not make the shared service budget viable. The
strongest simple control rechecks an intact target with one helper.
Charging its second open and the actual repeated helper links changes
the 1.5× four-group result from 13/13 uninterrupted fits to **7/13**
interrupted fits. Bounded 4/2 at that price fit **12/13**. Bounded
6/4 at the original price fit only **3/13**. Neither covered the
additional short alternating history. Keep four groups in production.

For 64 period-eight ranges the predicted 6/4 recovery demand without
the original routing walk was 6.230 GB/s before new costs. Only
18,901 sample bytes remained; the first width-32 target alone was
38,478 B. The measured byte counts put this restart at **6.680 GB/s**.
Width eight also missed at **6.424 GB/s** against 6.4 usable. Smaller
rechecks did not make the extra sparse lookups free.

**Discriminator: catalog size versus interruption position.** Increase
the high-point case from 16 to 128 churn ranges with the same 4 KiB
payloads, two-range extents, eight lanes and service rates. Amortizing
fixed opens predicted about 9.08 GB/s for early 4/2 renewal but
10.25 GB/s for a whole-target check. The new charges give **9.096**
and **10.269** respectively. Even removing both opens and every
recovery metadata byte leaves 10.058 GB/s against 9.6 usable. A
smaller directory, a learned placement or a more optimistic cursor
cannot erase that deficit.

**Change where the bytes flow.** Compare the same targeted and
commitment-checked 4/2 schedules on one shared path versus genuinely
independent target-local verification. On the larger high-point case
the target recheck alone costs 1.155 GB/s. Moving it off the shared
path predicts 9.114 GB/s there, but still requires that much additional
target read and hash capacity. Charge the existing target write and
read-back, contention with foreground work, enrollment, site loss,
revocation and return. Reject independence if those bytes traverse
the same bottleneck, or if the combined price and slow-helper bounds
cannot beat provisioning the control. No verification credit travels
with a cursor. The cross-site durable decision gate remains independent.

**Keep four groups in the ordinary engine. Pivot away from full-map
restart, not toward another stripe width.** The
[physical trial](verification.md#physical-failure-domains--2026-12-16)
matched the predicted six-group file bytes and link load exactly.
With cold replay and actual sparse traffic, the width-32 shared
projection rose from 5.955 to **6.193 GB/s**. A single additional
open alone takes it to **6.699 GB/s**, beyond the 6.4 GB/s screen
even with perfect continuation. Rechecking completed repair work
raised it to **8.542 GB/s**. A durable cursor alone cannot solve it.

The six-group prototype met the ordinary byte screens on 12 of the
13 original cases. The existing code with 50% more bandwidth met
them on **13 of 13** at the illustrative linear price. Neither
alternative covered the new short alternating case. Doubling shard
reads made sparse points slower; the smaller code did not make
group recovery consistently faster. Do not select a new topology
or train a placement selector on this evidence.

**Reopen wider coding only on a different whole-service budget.**
Require actual prices for independent storage groups versus provisioned
channels and a declared slow-helper profile. With the current prices,
test whether the control can bound renewal while serving and growing
without whole-history work on restart. Compare a verified continuation
against fresh verification on the same failure timeline. Charge the
trusted root, bounded proof reads, crash windows, revoked access and
return work. Reject stale or unverified credit. If renewal alone is
infeasible, change the channel architecture before refining the
directory. Cross-site durable decisions remain a separate gate.

**Retain ordered admission for the serial control.** The previously
missed nine-pair diagnostic now improved point p95 in all nine
pairs without changing the lock or ACK contract. Concurrent modes
passed the original gates; the experimental binding stays excluded
from ordinary builds.

**Serial admission.** The isolated build passed both original
concurrent gates. The nine-pair diagnostic still missed the serial
point p95 (5.769 → 7.238 ms); the median durable publication count
was 117 → 124. One extra writer turn of roughly 3–4 ms can explain
the difference, though a noisy timing sample cannot prove it. Under
`--serial` only, order snapshot readers and the grouped publisher at
the writer mutex. Test a waiting reader ahead of a second publication.
Bound the queue by the existing clients and one publisher. Pay one
handoff per acquisition. Preserve exclusive serial access, commit
order and all flushes; never delay for a hypothetical job. Reject on
lost progress, head-of-line cost beyond the original gates or a
changed default concurrency contract.

**Isolation rule.** A first build linking the experimental route into
the ordinary operator missed the unchanged eight-client throughput
screen (1,253 → 1,145 commits/s, 8% tolerance). The median number
of publications moved from 59 to 62 even though no tier was bound.
This does not isolate a cause. Exclude the trial feature and its
reader dispatch from default binaries. Test the ordinary build on
the same gate and compare a longer paired sample before attributing
any change to the code. No changes to scheduling or thresholds.

**Admission: build the wider code as a separate physical prototype.**
Use closed, generated `bench-extent` histories with the same catalog,
packed objects, proofs and group-loss schedule. Rebuild the placement
map from the catalog at open and charge that replay. Keep the four
existing slot bits; assign the extra groups online as in `extent-domains`.
Use ordinary systematic byte striping with two Reed–Solomon parity
rows, not a new coding claim. Do not publish wider routes to production
stores or give a prototype file authority over a transaction.

For 64 period-eight ranges the 6/4 prediction is 462,198 coded B and
21,555 B on the busiest link. At unchanged channel prices only 49,579
extra sample bytes fit in the repair window. A full cold proof replay
alone costs 26,112 B. Charge sparse and helper reads, restart, interrupted
replacement, live writes, CPU, space, staging and handback, not just
the encoded length. Require byte-identical 4/2 media and logical reads
on every surviving basis. Stop on ambiguous contents, exposure of
partial repairs or an unpriced extra copy.

Also compare a 4/2 system granted the same additional budget as the
wider layouts. As a **sensitivity**, assume equal group prices and
linear purchasable channel capacity: 25% or 50% more capacity rather
than one or two more groups. Test a busy helper at quarter rate and
the same groups collapsed onto four physical sites. A result that
needs six independent groups or a different bandwidth price is
conditional; do not relax a failure or headroom limit. No training,
deployment or production promotion follows from this experiment.

**Keep private clone repair optional. Pivot from rewriting files to
testing the failure topology.** The [physical check](verification.md#copy-on-write-extent-repair--2026-12-16)
confirmed a reduction from twelve newly mapped blocks to one on
the 45,597 B fault. The number of assigned files, read-back bytes,
cold proof, repair link and logical history did not change. There
was no consistent command latency gain. At width 32 a shared directory
would save 3,680 B of retained references but add 3,840 B per sweep
and one cold page per point. Keep direct proofs. Don't spend a catalog format
change on this fault or tune patch granularity to meet a group-loss
deadline.

The [fixed-cost comparison](extent-benchmark.md#compare-failure-domains)
reproduced all thirteen measured four-group matrices. Keeping the same
four choices and assigning two additional independent groups online
predicts 193 MB/s peak and 5.955 GB/s shared for the 64-range case.
That leaves **445 MB/s** shared for displaced work, not six-site
qualification. Five groups miss shared by 15.5 MB/s; even six miss
on the high-point profile. No arm fits the quarter-link sensitivity.
Collapsing six nominal groups into four sites can leave two of the
four required pieces after the same loss and withholding.

Before changing the production code, compare a wider code against
the same-cost option of provisioning faster independent channels
for the existing code. Require an explicit failure-domain and
slow-helper assumption; test the extra point reads, restart work
and partial recovery costs against the measured margin. Stop on a
forced four-site collapse, insufficient price or a helper bottleneck.
Neither option establishes cross-site durable decision latency or
the joint G01–G09 contract.

**Topology admission, model only.** A private clone cannot change
lost-group traffic. Before proposing another format, hold the 64
object lengths, two unavailable groups, foreground and rescheduled
non-body bill fixed. Compare the actual 4/2 code with a systematic
5/3 and 6/4 code, each requiring genuinely independent groups with
two slots apiece. Charge all surviving pieces, one target write and
one read-back per range. The added groups change placement, proof
fan-out, rounding and handback work, not the history. Even the
perfect split at 5/3 would still have a 6.416 GB/s shared bill at
those prices. At 6/4 it would be 5.955 GB/s before extra costs.
Test a concrete online split against 320 MB/s and price the extra
work the 6.4 GB/s ceiling would permit. Reject an infeasible split,
or a topology that simply relabels slots inside four failure groups.
This tests a necessary condition, not deployability.

**Admission: replace pieces without another directory format.** In the
two-survivor case every surviving group supplies 154,036 B on the
64-range history. Four direct slot pairs divide that work. Even a
perfect balance needs 38,509 B on one link, or 345.444 MB/s at 2 PB
over seven days. Neither free metadata nor splitting files reaches
320 MB/s. The observed 40,583 B peak and rescheduled traffic require
at least 455.062 MB/s direct and 9.171 GB/s shared provisioned at
80% utilization. Churn and revisions already fit both byte screens;
none of these numbers establishes service capacity. Do not build
another directory format on the strength of a corruption saving.

Instead, compare the current whole-file replacement and individual
files with an anonymous copy-on-write clone of the rejected file.
Keep the direct proof, immutable name, original digest, old reader
and publication protocol. Regenerate and authenticate every range.
On a capable filesystem the width-32 fault predicts 1,523 rather
than 45,597 B submitted for writing, still 45,597 B read back and
16 assigned files. Charge dirty blocks, both inodes during repair,
clone and sync work, full validation and whole-file fallback. Compare
the direct proof to a shared-directory model including cold reads.
Stop if a partial replacement can become visible, unverified bytes
can survive, the file count returns to the individual control or
there is no actual write saving. This is an ordinary-store repair
option, not an attempt to pass the link gate by changing the fault.

**Keep grouped extents and parallel maintenance opt-in.** The
[measured comparison](verification.md#coded-extents-and-parallel-repair--2026-12-16)
matched the width-32 file prediction: 256 → 16 files, 64 → 4
replacements and 1,310,720 → 647,168 allocated bytes. Even against
the same two workers with the **same one wake-up**, repair busy
time fell in both execution orders. This changes physical work.
Point reads kept exactly the same shard bytes.

It is not a general win. With one range available, grouping saved
no files. The tested damage cost grew from 1,523 B to 45,597 B.
The extra reference and marker charges put the full-backlog combined
projection at 8.038 GB/s. Rescheduling fits the raw screen, not the
20% reserve on both channels. One execution order missed the 5 s
protection screen in both layouts. Do not hold new writes or delay
protection to manufacture a larger extent.

**Pivot to a different repair and directory unit.** Before another
width or worker sweep, compare these immutable files with independently
replaceable, authenticated subextents and one shared directory per
extent. Keep the current direct proof as the cold-read control. On
the 64-range case, even a free directory cannot put the unchanged
364 MB/s peak below the 320 MB/s headroom limit. A viable whole
design must also change repair traffic, topology or provisioning.
Test that bound before implementing a second format. Include the
cost of retaining old data until replacement, sparse proof reads,
extra indirection, recovery after interrupted rewrites and erasure.
Stop if lower damage cost just reintroduces the original file count
or the joint budget has no credible path. Cross-site commit latency
and representative joint qualification remain independent gates.

**Admission: aggregate files, not logical ranges.** Hold the coded
range, frame proof, placement mask, role order and transaction
boundary fixed. Compare individual files, a batch of those files
per wake-up, and immutable per-slot concatenation of contiguous
already sealed ranges. Give both batched cases the same option for
bounded parallel work. Never wait for future writes, change an ACK,
or use a directory listing to decide what a range contains.

For the checked 64-range period-eight inventory, 32 ranges per
turn at 2 ms predict 36 timer-only lanes (45 at 80% utilization)
**for either** batching scheme. But grouping into two physical
extents predicts 16 rather than 256 files, 647,168 rather than
1,310,720 B at 4 KiB rounding and four instead of 64 file
replacements for a lost group. At width 64 the predictions are
eight files, 626,688 B and two replacements. Pay for 76 additional
catalog bytes per range, a 64-byte marker, staging, damaged-file
amplification and cold recovery. Short backlogs may buy nothing.

Reject a new default if there is no end-to-end path through both
bandwidth and service limits. Reject the mechanism outright if it
only changes timer counts, widens a proven point into a whole extent,
depends on unbounded memory, changes the verified layout, or cannot
recover an interrupted prefix. Test variable lengths, incomplete
groups, concurrent traffic and a single damaged piece as well as
whole-group failure.

**Keep live scrubbing opt-in; pivot from one file per tiny range.**
The [paired experiment](verification.md#automatic-coded-scrubbing--2026-12-16)
rebuilt a missing group while serving, held coverage open for the
absent group and verified the return. For the 64-range period-eight
history the physical bill fell 25%. With explicit catalog and restart
charges the equal-rate screen was 8.388 → 7.975 GB/s. Even one
previously paid large range lost the crossing. A restart before
return cost 9.056 GB/s. Do not assign a standing audit credit.

At seven-day handback, simply rescheduling the separate scrub also
fits the bandwidth screen. With four days left, an independent
three-group check followed by targeted return still fits, just like
the combined pass. With three days left neither fits. The advantage
of sharing is less repeated work, **not** a general deadline win.
The live path also contended with foreground writes. Keep independent
audits and no sharing assumptions in qualification.

**Change the physical unit of work before tuning the timer.** Scaling
this sample's 5,760 B of logical payload per range to 2 PB means
347 billion ranges. Seven-day recovery needs about 574,111 ranges/s.
Even at the minimum 1 ms interval a single lane cannot do more than
about 1,000 steps/s before doing any I/O. At 2 ms the zero-service-time
floor is 1,149 lanes. Extrapolation is for rejection and planning,
not qualification.

The [extent trial](extent-benchmark.md) compared a larger immutable
unit with both individual files and a batch under one wake-up.
One 1 ms lane needs at least 3.31 MB logical payload per operation
even ignoring execution time. Model multiple independent lanes and
explicit headroom. Keep the original range and frame as authentication
and sparse-read units. Price directory and proof bytes, read and
repair amplification, extra buffering, time at local risk, rewrite
and restart work and foreground tails. Reject a bundle that needs
unbounded staging, exposes an unverified offset or only reduces
timer counts without reducing physical work. This cannot by itself
solve cross-site durable decision latency or qualify a domain.

**Regression admission: keep the service frame, remove the split send.**
The initial scrub-capable binary, with maintenance off, missed the
unchanged width-eight concurrent 8×32 throughput gate by 0.04 percentage
points. Two of three individual pairs were faster, but nine more pairs
showed 59 → 63 median publications and a 5.1% median paired fall.
The 256-commit series also served 512 pins, 760 points, 256 feeds and
32 info calls. The current sender sets a timeout and writes twice
per small response, making a partial header visible before the body.
Send both slices together under the original absolute deadline. A
single avoided kernel transition pair per response need only save
0.06 µs each to close the observed narrow gap, not the entire fall.
Reject changed framing, deadline or grouping semantics, or a new
gate miss. Keep the initial result; timing is not a diagnosis of
storage or a reason to weaken the threshold.

**Admission: combine physical checks, not logical authority.** Test a
one-range maintenance step on the immutable prefix of a coded tier.
Use `repair-code --group G --withhold W` then a four-piece scrub as
the control. If all slots are available, the existing single scrub
already checks and heals: automatic scheduling alone saves no reads.
Also compare shifting the separate scrub when the deadline permits.

With a missing group W and an empty replacement G, authenticate the
two donors, check their *canonical* encodings and verify the rebuilt
piece on read-back. Park with W explicitly unverified. Only on an
operator-confirmed return in this binding can a targeted pass verify W
with one helper. Count that repeat and every rejected read. No token,
persisted health or credit after interruption. Do not change foreground
membership, placement, ACKs or the independent logical audit.

The 64-range inventory has 154,036 B per group. Separate passes
read six group equivalents plus one write and one read-back.
With a healthy return the split check reads four plus the same write
and read-back. Ideal credit is 645 MB/s; half-overlap leaves only
about 2 MB/s above the 321 MB/s gap. Reading a 440 B route afresh on
each step instead of per page would cost around 304 MB/s extra.
Pin a fixed route per sweep, not a snapshot or per-object receipts.
Measure both the byte screen and actual time intervals. Reject
credit on incompatible cuts, incomplete coverage or missed deadlines.
No advantage over rescheduling is assumed. A seven-day outage can
leave 23 days to scrub; a late or prolonged outage can leave none.

**Keep sixteen-pattern placement opt-in. Stop increasing visibility.**
The [measured result](verification.md#sealed-window-placement--2026-12-16)
on the same 19 unequal objects was **568 → 451 → 392 MB/s** for
`balanced`, `online`, `window`. It took a full local backlog of
19 for the nine-visible policy to cross 400 MB/s. Nine-at-a-time
staging took 421 MB/s. With one ready it was just the immediate rule.
That is not a reason to wait. On two uniform histories both new
choices made the peak worse than balancing. Digest stays the default.

The forward verifier replaced repeated previews and exposed a paged
catalog check. On 255 ranges, the rolling plan's shared projection
fell from **8.196 to 7.951 GB/s** even after pricing the extra pass.
Holding all 255 locally still missed the protection screen. Draining
64 at a time fit, as did all three policies with one ready. The
checker passed 209/209 on both generated plans. These are local
capabilities, not representative multi-PB evidence.

**Original bound on verification shared during replacement.**
Use separate, fully checked audit and repair as the control. On the
64-range period-eight inventory `window` fits the link but misses
shared by 321 MB/s. The **upper bound** from counting both verified
donor pieces once toward a coincident 30-day physical scrub is
645 MB/s. Roughly half that overlap must be real, after proof and
tracking costs. This is not a credit in the current budget.

Before changing storage, test coverage of the exact required bytes
at a common cut and failure schedule. Charge proof retention, lost
overlap, interruptions and rechecks. A reconstruction alone does not
verify the absent pieces, all logical indexes or application history.
Reject overlap that extends either deadline, weakens the audit,
assumes a conveniently timed failure or cannot cover the gap. If
the schedule rules it out, change renewal volume or the provisioned
channels, not placement. Independent decision latency is still open.

**Admission: audit a window once, not once per earlier decision.**
The first real placement run reproduced the unequal-history prediction.
It also exposed a different constraint. With 255 ranges the rolling
schedule fits the link but costs 8.196 GB/s shared; repeated audit
previews alone charge 665,328 B per sample walk (283 MB/s). A fixed
queue of at most nine lengths and route codes can defer *the audit
check*, never a publication, until the same forward walk reaches
the end of the recorded horizon. At a cut, finish outstanding checks
with at most eight additional records. Keep all hashes, choices and
whole reads. Count any look-ahead across page boundaries.

Predict 7.913 GB/s for one uninterrupted walk on that sample, but
the 5.96 s protection observation already misses the 5 s screen.
Measure smaller staged backlogs of 64 as well (about 7.93 GB/s
with boundary and restart charges). Reject a second walk, lost
checks at short cuts, or changes to routing, bytes or recovery.
Do not tune this against the 64-range period-eight sample: the
same ceiling is still 8.267 GB/s there.

**Admission: exploit a sealed backlog, never wait for one.** Hold
the four roles, shard sizes, verification, one-range publication
boundary and ACK path fixed. Compare eight-row `balanced`, all
sixteen patterns chosen immediately (`online`) and a rolling nine
already sealed ranges (`window`). This is receding-horizon scheduling
using the existing [offline model](placement-benchmark.md#price-and-bounds),
not a learned policy. Freeze only the first choice. Never move a
published piece. A one-range view must reproduce the online control.

On the earlier 19-range unequal inventory, the sample-equivalent
ceiling is 20,623 B. With the entire backlog available, nonoverlapping
windows of nine predict 21,719 B. Replanning after every transfer
predicts **20,194 B** with nine visible, versus 23,243 B online,
21,219 B with eight and 20,224 B with ten. Nine is the first
crossing in the modeled sweep. This choice is informed by this
particular sample; require other traces and shorter backlogs too.
The 172-byte marker and even rereading the full preview per step
would put the estimate near 7.93 GB/s shared. Charge all new
preview reads, cold restart, CPU and writer time. Count both
the sealed backlog and time without the coded prefix.

Use a **5,000 ms illustrative protection screen**, not a production
SLO. Include intentional staging and service restart in the elapsed
time, and compare identical schedules with and without visibility.
Reject changed contents, unstable masks on a fixed view, unbounded
history scans at restart, lost protection or any timing claim based
only on waiting for future requests. Do not promote on the basis
of a batch-only crossing. No slot schedule fixes the 64-range
shared renewal miss or establishes distributed commit latency.

**Keep byte balancing opt-in. Pivot from tuning the eight rows.**
The [matched comparison](verification.md#coded-slot-placement--2026-12-16)
reproduced the original churn miss on exactly the same range bytes:
432 → 288 MB/s for both mapped layouts. With the same ten histories
in both execution orders, digest / cycle / balanced fit the 8 GB/s
shared and 400 MB/s link screens on 2 / 6 / 8 histories. The cycle
can amplify periodic skew. All 119,016 degraded reads and 720 ordered
rebuilds agreed; the v20 checker passed 198/198 on both local plans.
The new marker requires a verified backup. Neither total donor work
nor the need for an independent decision device has fallen.

**Separate two different misses.** For 64 ranges alternating one
large and seven small bodies, even digest placement requires 8.121
GB/s shared. Stop changing the slot order to address that workload.
For the 19-range unequal history, shared traffic fits but **no**
choice among the eight parity rows can put the link below 411 MB/s.
Allowing sixteen combinations changes the constraint. The simple
online rule still needs 451 MB/s. A verified full-hindsight assignment
needs 392 MB/s, leaving only about 8 MB/s. This is an existence result
for a link schedule, not an online implementation or a deployment
recommendation.

The [sealed-backlog trial](window-benchmark.md) above tested that
existence result. The longest observed histories and the absolute
gate still require representative inputs and an approved topology.

**Admission: change which slots must communicate, not helper order.**
Keep the digest rotation of the four code roles and one authenticated
piece in each group. Compare the digest control, an eight-row
pairwise-balanced cycle and online list scheduling by actual half-shard
bytes across the same eight rows. These are ordinary binary orthogonal
arrays and greedy load balancing, not a new erasure code. Give all
three identical transaction, packing, proof and failure boundaries.

In the 16-range inventory the largest link carried 51,406 B. With
four pieces on each link it could carry at most 34,308 B. But a
64-range planning trace repeating one 8,559 B piece then seven
800 B pieces puts the fixed cycle at 264% of the even-split floor.
Least-loaded rows give 128%, versus 123% for a greedy rule allowed
all sixteen slot combinations. On the same profile with 3,910 B
small pieces the three ratios are 139%, 103% and 105%. Retain the
sixteen-way rule as a modeled control. For least-loaded rows the
largest and smallest row totals differ by at most one largest piece;
each directed link sees exactly two row totals. This is a bound on
skew, not a claim of optimality.

Charge the additional durable marker, its updates, and verification
on restart and replacement. Keep all slot choices in the catalog,
not directory listings. Reject lost cuts, changed bytes, routing by
an unverified sibling, changed fragment counts or recovery dependence
on unbounded replay. Test actual uneven, periodic and incomplete
histories and every ordered replacement. Stop tuning placement where
the even-split floor or the shared budget still rules it out.

**Keep proof sharing optional; retain bounded staging admission.**
The [matched comparison](verification.md#shared-proof-lookups-and-publication--2026-12-16)
removed 19,808 directory lookups with identical verified frame and
shard work. Both planners fit all six high-point planning screens with
sharing. Aggregate replay time was effectively unchanged, so stop
tuning directory visits as a general latency improvement. Do not
promote a learned packing policy. The grouped writer passed both
unchanged concurrent gates. A separate nine-pair control also showed
fewer durable publications under contention without a collection
delay. The v19 checker passed 188/188 on both plans. No joint gate
or cross-site durability result changed.

**Test placement skew only where the information floor fits.**
The 16-range churn trial missed a 400 MB/s repair link at 432 MB/s
even though equal splitting needs 288 MB/s. Each verified half-shard
was 8,559–8,577 B. Compare the existing digest-selected slots with
a deterministic eight-range cycle: three binary ordinal bits and
their parity select one slot within each of four groups. Every pair
of groups sees each slot combination twice per cycle. For these 16
ranges any one link would carry at most four pieces, at most 289 MB/s
in the same 2 PB projection. This is a bound, not a measured placement.
An ordinal cycle may alias periodic large objects. Compare a
byte-balanced control too, and charge any durable route metadata,
state recovery, movement and failure exposure. Hold coding, authorized
reads, all two-group losses and the catalog fixed. Reject a policy
that only works on equal-size, complete cycles or needs an untrusted
route. A balanced link cannot cure a shared renewal deficit or provide
a low-latency decision service.

**Local publication gate: test a later group boundary, not a longer
wait.** With tiering off the eight-client paired gate missed on commit
p95 (7,826 → 10,288 µs; 2,000 µs noise band). Both binaries made 64
durable publications for 256 puts in each run. Average elapsed time
per publication was 3.36–4.01 ms. The existing writer closes the group
before validation and staging. Instead, admit additional **already
queued** main commits while staging, using the same bounded width,
writer and rollback boundary. No delay to collect a batch, no
acknowledgement before durable commit and no retry on uncertainty.
One avoided barrier could cover the 462 µs miss; the cost is extra
writer occupancy for early arrivals and possibly a larger rollback
on a late refusal. Require a distinguishing arrival test, crash and
replay checks, and the original paired gate. Do not change any floor
or infer a production decision latency from the local comparison.

**Admission: compare one proof against two on the same bytes.**
Keep `planned` and `adaptive` fixed at sealing. Run both read paths on
identical restored histories, including external transfers while the
tail grows, then replay on the exact closed placement under two lost
groups. This is reuse of an immutable range directory in one snapshot,
not a new cache or new authority. The control keeps both its existing
cache and its own independent proof resolution for each frame.
At width six a dependent read should charge 332 rather than 664
verified proof bytes and exactly the same two physical spans. At
4.1 GB/s of offered 4 KiB reads that could free 332 MB/s, exceeding
the largest observed 271 MB/s shared-channel deficit. Hold repair and
verification fixed. Do not count a projection as device capacity or
make sharing the default on the strength of the projection. Test the
failure and stopping conditions below.

**Keep both range planners optional. Do not train a policy from these
runs.** The [five-policy test](verification.md#demand-aware-packing--2026-12-16)
found a real choice: the maximum-saving planner beat greedy storage
on uneven edits; adaptive eliminated all 384 extra reads in both
steady trials but added 384 in both reversals. At 4.1 GB/s of offered
point payload the preferred policy crossed the illustrative shared
limit in **opposite directions** in three fresh placements of each
workload. No rule observing only the identical pre-seal requests can
know which future will follow. The v18 checker passed 177/177 on
both plans; the 49 representative joint checks have not changed.

**Test one trusted lookup per dependent point before tuning demand.**
The ten standard trials saved 191,184 modeled point bytes against
the size optimum but **read 48 more bytes from shards** in aggregate.
The gain was almost entirely the charge for visiting a proof record
twice. A stronger control uses the same verified same-range record
for both spans in a single snapshot. Keep both frame reads, every
digest, the anchor decode, and all existing whole-object checks.
Retaining the proof for one lookup costs a longer-lived catalog
guard. Do not assume a saved record visit means a saved device read.

At that modeled price the steady crossover moves from 0.60 to
2.19 GB/s. All six high-point trials fit either planner, and the
mixed-demand preference reverses. Count actual record lookups and
frame verification separately; compare a shared lookup for **both**
planners against the current two-lookups path with cold reads,
concurrent maintenance and damaged anchors. Reject any change in
answers, proof coverage, hot-path isolation or error handling. Stop
if a lookup cannot be eliminated or its measured cost does not matter
at the declared service budget. This cannot solve a renewal-only
miss, a missing durable decision device or an unproved site map.

**Test which versions should remain independent.** Keep the authority,
range cuts, four-group coding, verified predecessors, publication
boundary and all old readers of the packed format. Compare compact-only,
independently compressed, greedy one-hop, maximum-saving one-hop and
demand-weighted one-hop layouts. This is the storage versus retrieval
problem of [Bhattacherjee et al.](https://doi.org/10.14778/2824032.2824035)
restricted to verified, disjoint paths. No training or cross-store state.

The previous 4 KiB revision run saved 256,218 single-copy bytes for
96 references but added 41,600 point and proof bytes per pass. About
six repeat reads can consume a reference's saving. Three revisions
create a choice: keep the middle independent for repeated reads, or
make it depend on the first and block the next link. At representative
**modeled** savings of 2,669 and 2,510 bytes, a 2,840-byte base and
332-byte proof record, two middle hits still favor the first link,
eight favor the second. A large enough storage gap must override demand.

Score each legal link saving g by `8g − min(g, hits × extra)`. Extra
is the positive increase in stored spans plus one more proof record.
Eight is the idealized coded byte multiplier for local seal and
transfer, external writes, verification and one audit. It is not a
device price. Maximize this score without chains. The cap must keep
at least 7/8 of the best possible single-copy saving. Use only recent
successful main point hits at preparation. Never change a sealed
decision because demand changes later.

Test with actual simultaneous reads and growth, unseen demand after
sealing, skew, drift, all two-group outages and ordered replacement.
Reject any changed answer or charge, unbounded state, lost retry,
dependency chain or failure of the bound. If the held-out reads do
not improve over the size-only optimum where the signal persists, do
not train or promote this rule. Report CPU, tail latency, repair and
link sensitivity separately. No prior miss is waived by the score.

**Refine only the workloads that separated.** Keep the
[one-hop representation](operator.md#version-packing) optional. It
reduced the information crossing the repair cut, not merely the
ordering of reads. The [comparison](verification.md#version-packing--2026-12-15)
put four of ten generated profiles inside both illustrative 2 PB
limits, versus one independently packed profile. For 4 KiB revisions
and the shift from revisions to churn, all three fresh placements each
fit with references and none fit without. The 4 KiB revision case
paid 7% more point traffic including proofs than independent packing.
For complete rewrites there was no incremental saving. Do not select
a universal policy from this or assume representative compressibility.

Use [explicit budgets](packing-benchmark.md#try-a-different-budget)
to separate an information floor, placement skew and contention with
foreground service. The next discriminating question is whether
record locality remains useful under **real temporal demand and
concurrent growth**, including tail queries, skew, repair and CPU
limits. Compare the two independent controls before learning a policy.
Require scoped representative inputs and measured topology before
promoting a design. The v17 checker passed 169/169 on both local
plans; the 49 joint checks are unchanged.

**Pivot to bounded version references before redundancy.** Preserve
the hot authority, logical positions and original seal cuts. Compare
the verified compact representation with independent Zstandard records,
then with one earlier version used as a dictionary. The prior
[RStore study](https://arxiv.org/abs/1802.07693) highlights storage
versus reconstruction work. Do not chain deltas or borrow dictionaries
from another key, range, branch, organisation or model. Allow a single
previous independent put of the same entity in the same sealed range.
Charge its proof, read and decode. Every reconstructed version must
match the canonical input and all ordinary read and repair checks.

An independently surviving fifth half-share would replace one remote
read with a local read, not remove a read. At the previous 4 KiB
distribution even free placement balance would leave extra retention,
publication and audit. With one more half-copy, the shared estimate
rises from 9.59 to 10.09 GB/s. Extra channels alone already admitted
five profiles on full links; they do not fix the reduced-link floor.
In contrast, shrinking encoded bytes changes **both** constraints.
To fit the illustrative 2 PB shared and reduced-link ceilings at the
old 4 KiB fractions, need respectively 83% and 66% of the old bytes.
On those exact objects, independent compression predicts 810,200 →
548,873 B, 6.59 GB/s shared but 409 MB/s on the old busiest link.
Pairing those bodies with near-copies changing 64 bytes suggests
roughly 36% before charging references and observing new placement.

Test the difference on interleaved updates, shifting and unrelated
payloads, not just a repeated string. Require identical transactions,
cuts, retries, erasure boundaries and repair, no increase over the
best independent representation, a single authenticated extra frame
at most, and exact physical charges through two group losses.
Reject reference use if read amplification eliminates the modeled
advantage. Report headroom and the required provision separately from
any assumed budget. Generated comparisons cannot establish a production
failure profile or a transaction-decision device.

**Keep [coded storage](coded-tier.md) optional; pivot from balancing
the same eight repair links.** The [matched trials](verification.md#coded-tier-and-replacement-channels--2026-12-15)
saved one third of encoded bytes but only 7.06% of allocated space.
Allocation increased for three histories. Every outage and rebuild
was exact; donor reads rose by a third. Neither layout fit the 8 GB/s
shared screen. Five coded histories fit with a further 4 GB/s target
channel and full links, as they also did with a fungible 12 GB/s.
The extra provision, not isolation by itself, explains the change.
Do not infer independent capacity from directory names.
The v16 local checker passed 160/160 on both plans, including nine
new coded storage checks. No representative multi-PB gate changed.

Four surviving slots and two target slots permit at most eight direct
flows. At one stored byte per payload byte, the (4,2) code needs a
full history of donor reads. Even perfect placement needs **413.36
MB/s** on the busiest flow at 2 PB in seven days, above 400 MB/s.
Stop changing the order of these flows. A different architecture must
change the information crossing the cut, the stored expansion, or
the verified channel map. Compare a repair design with surviving
information at the replacement boundary against the same bytes spent
on additional independent channels. Charge its creation, refresh,
audit, authorization, lost-helper case and worst degraded query. No
credit for a cache or backup assumed to have survived the same loss.

**Pivot to four coded groups and explicit replacement channels.**
Keep the single catalog and hot writer, compact frames, old pins, exact
retry and erasure boundaries, whole-object digests, proof costs, and
two-pair loss requirement. The strongest existing serving control is
the verified rotated triple, not three fixed complete histories. Test
the systematic (4,2) control from [Topology 019](research/topology-019.md)
on actual sealed bytes. [Khan et al., FAST 2012](https://www.usenix.org/conference/fast12/rethinking-erasure-codes-cloud-file-systems-minimizing-io-recovery-and-degraded)
distinguish degraded reads from rebuild I/O. This is ordinary dual
parity, not a new code or an optimal-repair claim. Two surviving
groups must supply a full history; no digest can supply missing data.

For B range bytes and H = sum of ceil(range length / 2), four groups
keep 4H instead of 3B. Every group pays H. Rebuilding a lost group
with another withheld reads 2H from survivors, writes H and verifies H.
The verified triple can read just the lost length. Both pay their
30-day audit, 7-day recovery, foreground traffic and catalog proofs.
All six preceding inventories miss the shared 2 PB rate before foreground
work even with coding. At 4 KiB the projection is 2,430,600 → 1,620,400
stored bytes, 8.40 GB/s for audit plus recovery and a 603 MB/s worst
slot link. A dedicated replacement channel carrying writes and read-back
would move 3.41 GB/s off the shared path. Compare 8 GB/s shared alone
with that same path plus an explicit 4 GB/s replacement channel; price
both arrangements and full and reduced links for **both** layouts.
Independence is a hypothesis, not an allowance in the shared gate.

Reject any mismatch on a surviving pair, misplaced or unverified
source, publication before four verified shards, incomplete charge,
lost cursor or changed history through recovery. Compare allocation,
proof traffic, degraded point cost and per-link load. Do not tune a
shared-channel miss as a whole-domain design. No scheduling or learned
policy has authority to select a different digest, history or permission.

**Keep compact sealing and balanced donors optional. Do not choose
the rotated layout for the joint gate.** The [matched comparison](verification.md#compact-sealing-and-balanced-repair--2026-12-15)
saved 8.19% of encoded object bytes but only 1.15% of allocated
space. All 11,796 degraded points and 192 member walks passed.
Two of six compact histories fit both 2 PB single-member screens
without foreground traffic. None fit with it. Rehashing the 4 KiB
history raised the modeled balanced link from 355 MB/s at fixed
routes to 426 MB/s, over 400 MB/s. Even the best measured compact
pair required 11.115 GB/s before foreground work. The v15 checker
passed 151/151 on both plans, distinct from the 49 joint checks.

Stop tuning helper order or this codec as the solution. At one
stored byte per logical byte, even perfect triple balance puts
three quarters of a copy in the average pair. Audit plus seven-day
pair replacement already costs 9.76 GB/s. Test a different constraint:
independent repair channels versus a layout that stores fewer bytes
per lost pair. Require an explicit failure domain map and count
survivor reads, read-back, degraded points, proof metadata and growth
on the channels that carry them. Reject a design that needs eight
independent sites when only four pairs are available, or treats
background and serving capacity as independent without evidence.

**Separate occupied catalog pages from file growth.** The unchanged
four-client local gate caught 647,168 → 1,056,768 bytes with compact
sealing **off**. The same length occurs in controls. Test reclaiming
free pages at clean close, not changing transactions or hiding file
bytes. On private copies of all 24 catalogs, physical packing plus
close took 32–83 ms; the four-client candidates shrank to 446,464
or 552,960 bytes. Charge the extra close time and syncs. Admit a
space check only on small, exclusive scan-mode catalogs, skip those
without material slack and keep an opt-out. Reject any effect on
history, recovery mode or the unchanged concurrent gates. This is
a local space regression, not a route across a PB gate. **Result:**
both unchanged concurrent gates passed. On matched catalog copies,
reclaiming slack reduced total length by 46% and added 63 ms to
median stop-to-exit time. Keep the size bound and `--no-trim` control.

**Test a different sealed representation and a choice of donor
together.** Keep the original transaction envelope, canonical logical
byte limits, placement rule and range boundaries. Compare the current
JSON or compressed frame with one using binary identities, implicit
event ordinals, explicit lengths and optional fields. Retain the
original whenever it is no larger. Pay for decoding, exact round-trip
verification and one physical header and route switch. Compare
first-available repair with the less-loaded of the same two helpers;
carry observed donor bytes across pages. Neither selector can authorize
a read or suppress verification.

On the prior 192 × 4 KiB inventory, holding assignments fixed predicts
852,620 → 810,404 B and 448 → 373 MB/s busiest link from donor choice
alone. On the 256 × 1 KiB case the joint projection is 7.904 GB/s
and 305 MB/s, but the 128 B case cannot fit even the optimistic
link bound. Actual digests and therefore placement change. Check
both representations on the same restored history and both repair
policies on the same objects. Reject any changed answer, charge
evasion, unsafe downgrade, larger selected frame or unverified
donor. Report repair skew, paired loss and foreground costs even
when bytes fall. This tests two necessary conditions, not the
multi-site decision or the full 49-check qualification.

**Pivot from a full-copy loss to the share on one failed member.**
Give the [rotated triple control](research/topology-019.md) the same
whole-range validation, shared donor read and replacement read-back.
Compare against three complete copies and the unpaired eight-member
placement. Keep three copies but route each immutable object to one
slot in each of three distinct pairs. Any two pairs can disappear
without removing every copy. The price moves to three synced writes
before switching the route, skew, probing surviving slots, and walking
the catalog for selective repair. A two-copy mirror cannot provide
the same two-loss guarantee.

With loss share x, the raw pool needs
`3 × 2 PB / 30 days + 3 × x × 2 PB / 7 days` including read-back
and no audit credit. Ideal x=3/8 costs 6.04 GB/s against 8 GB/s;
x must be below 0.5731 before foreground work. On four prior immutable
inventories, digest rotation predicts largest members of 50.0%,
46.9%, 47.1% and **62.5%**. A balanced pair loss already costs
9.76 GB/s. Distinguish recoverability from bandwidth. Require exact
answers for all six paired losses, no unchecked or uncharged fallback,
no under-replicated publication and no body I/O for unrelated objects
on selective rebuild. Report per-member load and correlated failures;
neither this model nor directories on one host establish a topology.

**Keep the [pool](pool.md) as an opt-in recovery control.** It served
all six paired losses on each of six histories and rebuilt only the
assigned bodies. It did not make a site loss cheap by definition.
The [measured distributions](verification.md#rotated-tier-pools--2026-12-15)
put 44–100% of one copy on the busiest member. Five missed the
2 PB pooled bandwidth screen at their actual object expansion.
The sixth required 7.89 GB/s but exceeded the reduced link budget
(448 versus 400 MB/s), as did the other five. The v14 local checker
passed 142/142 on both plans; this is not joint qualification.
Do not promote this as the multi-PB layout or train on the sample.
Require an alternative to account for encoded bytes, whole-pair loss,
constrained donors, catalog traversal and foreground service together.

**Pivot to verified renewal, not a larger cache.** A missing external
object currently fences the store. Compare independent verification
followed by a second donor read for repair with a single sweep that
uses the just-verified donor bytes for the exact same object. Both
pay for a second, explicitly bound cold copy, destination sync and
read-back. For two copies of length B and one missing primary the
separate path reads 3B; the shared path should read 2B and write B.
Neither removes the second copy or verifies another generation. Bound
live work to one immutable range at a time outside the publication
lock, cap the protected prefix, and keep normal reads fail-closed.
Reject repair from an unchecked donor, a changed route, lost retry or
branch history, a second write of a valid copy after interruption or
unbounded work per step. Two directories are not proof of independent
failure domains. This tests a recovery mechanism, not the three-copy
2 PB bandwidth gate or cross-site publication.

**Keep [range mirroring](operator.md#protect-and-repair-external-ranges)
opt-in.** [The comparison](verification.md#tier-renewal--2026-12-15)
saved one donor pass, not one copy. Rebuilding an empty primary
charged 2B instead of 3B read and still wrote B. Live repair returned
the right history, but a short foreground run left 12 of 14 missing
files outstanding. A fast repeating sweep can spend more on checks
than on serving. Do not tune the interval toward a multi-PB claim.
Even crediting a full donor pass against the three-copy 30-day audit
reduces the [modeled raw floor](research/frontier-029.md#the-cold-service-can-fail-before-publication-matters)
from 8.93 to **8.16 GB/s** against 8 GB/s usable, before charging
destination read-back or foreground work. Challenge placement, repair
channels and degraded service together instead. This mechanism is
useful independently of that architecture decision.
The v13 checker passed 136/136 on both plans (G01 62/62); the
49 representative qualification checks remain separate.

**Product work is not gated on finding a winning layout.** Compare a
bounded, per-store cache of verification records, never shared payloads.
The controls are whole reads and a persistent verified prefix. Instead
of indexing all earlier ranges, use an already paid whole read to
derive just that range's record. On the prior 2 KiB workload this
costs 692 encoded bytes per 16-position range. The first sparse access
still costs about 38,106 bytes; each reuse could save about 35,733.
An unlimited cache cannot avoid the first fetch. A one-touch sweep
cannot save bytes and one-row objects get no admission. Compare a
two-segment recency rule to plain LRU and that optimistic bound under
repetition, churn and a change of hot set. Reject unverified answers,
cache hits that mask object loss, hidden writes, budget overshoot or
cross-store learning. This changes sparse-read costs, not the
cross-site authority or cold-capacity gates. No model training is
justified by this planning bound.

**Pivot on changing demand, not on the authority path.** With space
for two records, protecting a reused range through a scan also pinned
it indefinitely when the next two ranges alternated. The first policy
hit 1/34 and fetched 1,258,440 B; matched plain LRU would hit 31/34
and fetch 187,620 B. Test an eviction-history rule: remember at most
one recently evicted probation endpoint per protected entry. On a
return that needs space, yield one protected slot only if it has not
been touched since that eviction. Pay for bounded metadata and a full
verified miss, never a guessed hit. The model predicts 30/34 hits,
10/26 on the original shift and unchanged one-touch reads. Require
turnover beyond the two-slot example, unchanged scan protection and
no new authority, proof or byte-budget exception. Compare with both
plain LRU and the first policy; this is a local replacement decision,
not a learned policy or refinement of a failed multi-site design.

**Keep the [adaptive cache](operator.md#automatic-tier-reads) opt-in.**
The [measured result](verification.md#automatic-tier-reads--2026-12-15)
matched all three predictions and removed the persistent turnover
failure at larger widths. LRU still won on alternation, but lost on
the shifting hot set. Repeated 2 KiB lookups saved 92.3% of external
bytes; a cold sweep saved nothing. Some p95s increased. Keep `whole`
as the default and durable proofs for cold access. The v12 checker
rejected the first policy and verified the replacement on both plans
(125/125, G01 51/51). These are generated local checks, not the 49
joint qualification checks or a reason to train a predictor.

Test sparse tier reads against the same immutable objects with whole-object SHA-256.
An index of frame boundaries and digests in the trusted catalog costs
`36 × positions + 40 × ranges` bytes plus a 76-byte coverage record
and tree overhead. Unlike a warm object cache it should remove sibling
fetches even for the first point after restart. Unlike a Merkle path
stored on the tier, it needs no additional external proof reads. It
cannot reduce a cold lookup below its full compressed transaction in
this representation. Require exactly the selected frame's bytes for
a covered point, charge legacy backfill and any uncovered whole reads,
and reject changed frames, undetected audit damage, lost ACKs or
excess metadata. This addresses read amplification, not publication
latency or the still-open multi-PB placement and qualification gates.

**Retain verified frame reads as opt-in.** On [matched histories](verification.md#verified-frame-reads--2026-12-15)
they removed 85.7–98.5% of external point bytes across three shapes
and each pass still saved bytes after charging one backfill. This is
not universal: with one transaction per object the first pass plus
backfill read more than the control. Catalog allocation grew, and the
2 KiB case had worse point p99 despite better median latency. Keep
whole reads for scans and full audit, and account for proof cost before
enabling the alternative.

Compare
explicit external placement with the same sealed ranges kept in the
catalog. A separate filesystem can take the original bytes of an old
range without moving the publication owner. Pay for file and directory
sync before publication, locators, extra read I/O and portable backup
materialization. Require exact answers and retries, no lookup by an
untrusted stored path, fail closed on missing or damaged objects, and
reuse a durable but unreferenced object after process loss. Stop on
any torn route, conflicting bytes or dependence on the original tier
after restore. Do not infer a capacity win from catalog length alone.
This is a G01 placement test, not a change to the cross-site decision
gate or permission to trade durability for cost.

**Retain external placement as an explicit option, not a default.**
In [three local workloads](verification.md#external-placement--2026-12-15),
the catalog got smaller but the combined median file length and
allocated bytes grew. A separate point lookup fetched a whole verified
object, reading roughly 7–230 times the returned payload across the
three workloads. Do not tune the movement interval as a solution to
that cost. A different read design would need to verify a smaller
unit without trusting an offset or returning unverified content. Keep
the full-object hash and complete audit as controls.

Test local
range partitioning against the same warm server with a single tree of
frames. Unlike the [handoff experiment](research/handoff-007.md), this
keeps one failure boundary and all ordinary operations. Move complete
older transactions into immutable ranges without retaining two live
payloads. For head `N`, protected tail `H` and trigger width `R`, a
drained worker must leave fewer than `H + R` individual frame rows,
even when a byte limit shortens a range. Charge rewriting, directory
bytes, copy-on-write slack, foreground stalls and old point reads.
Reject holes, changed answers, extra business decisions, lost ACKs or
repeated movement after recovery. Even perfect packing cannot fix
cross-site decision latency; this tests G01 functionality, not a new
multi-PB candidate. **Retain as opt-in functionality.** The
[matched comparisons](verification.md#online-partitioning--2026-12-15)
left 32 individual rows out of 256 at the default benchmark settings.
The 2 KiB workload used more file bytes; with 8 KiB payloads the file
was smaller but commits slowed. Do not select a universal width on
this evidence. Local ranges are not independent failure domains.

Keep
[online index maintenance](architecture.md#d019--prepare-an-index-prefix-online-publish-under-the-existing-owner)
opt-in. Against exact scans and prebuilt postings, it eliminates the
need to stop the service for a new text index. It adds a worker and
bounded preparation memory, then competes for durable commits. Require
the same pinned answers, no duplicate work on the verified prefix and
accounting for the unfinished suffix. Stop on a coverage mismatch or
lost write. In the [local comparison](verification.md#online-maintenance--2026-12-15)
the first indexed read saved only as many decoded frame bytes as the
backfill consumed. The build also raised commit p95. Keep the fixed
controls; do not train on this short history or present the trigger as
an optimal policy. The joint architecture decision is unchanged.

The ordinary
[service](server.md) keeps one open store and one publication owner.
Use the same warm service with `--serial` as the control, not a fresh
process per operation. Moving reads off the writer lock should let
a pinned read finish while that lock is held. It costs per-client memory,
workers and retained snapshots during execution. Reject inconsistent
cuts, different outcomes, lost ACKs or unbounded pending client work.
In five [local comparisons](verification.md#concurrent-local-service--2026-12-15),
the median point-read p95 fell but commit p95 rose. Retain both modes
and report both effects. The benchmark is not evidence of faster
publication or a solution to the cross-site ordering constraint.

**Keep grouped publication opt-in.** Compare [the bounded group
writer](architecture.md#d018--share-publication-without-merging-application-transactions)
with the same warm scalar writer, not one invocation per transaction.
At most eight ordinary requests can share a physical commit without
merging logical positions. The cost moves into a bounded channel, one
publisher thread, staging memory and rollback of incompatible groups.
Require fewer publications under backlog, unchanged ACKs, every
intermediate cut and exact recovery. Do not add a fill delay to chase
a grouping ratio. [Repeated comparisons](verification.md#grouped-commits-and-performance-checks--2026-12-15)
showed higher useful rates and lower commit p95 in both snapshot
workloads, with a point-read tail regression in one serialized control.
Retain both choices. The local result does not reopen the filesystem
writer as a multi-site ordering architecture.

The ordinary
[temporal range reader](operator.md#enhanced-range-reads) uses the
recorded and effective-time indexes rather than replaying each key's
entire history. Keep independent replay as the answer control. A
verified count of timed versions costs metadata on each main commit;
older mixed histories need a verification pass. A page keeps one
decoded transaction, not a second durable representation. It should
decode one frame for adjacent co-written winners and less than full
history for a single effective winner. Reject different answers, lost
continuations or uncounted fallback. The [local checker](goal-framework.md#local-store-regression-check-store)
now tests both predictions. This does not change the joint capacity decision.

The ordinary
[store supports writable forks](operator.md#named-branches). Compare them
with replaying an independent copy of the parent prefix. The fork should
add no ancestor frames and a local change should affect neither main nor
a sibling. The cost moves to merging indexed version histories and
scanning the exact visible corpus for ranked queries. Reject changes
to pinned results, origin identities, request outcomes or main delivery.
The [build checker](goal-framework.md#local-store-regression-check-store)
exercises this on the same history as the other local checks. There is
no branch reclamation or multi-site qualification here.

The ordinary
[store now persists subscriber checkpoints](operator.md#durable-subscriptions).
Keep the checked transaction feed as the control. Compared with an
external cursor, one stored outstanding interval costs two metadata
commits per page and another verification read on ACK. The test is
whether a consumer can disappear, see the identical outstanding page
after a new write or restore, and catch up without skipping a position
or blocking another consumer. Refuse a stale token or insufficient
budget rather than split a transaction. The
[progress dashboard](goal-framework.md#persistent-local-dashboard-progress)
tracks these local checks separately from product qualification.

The ordinary
[store now accepts guarded transactions](operator.md#guarded-transactions-and-outcomes).
An exact head comparison is safe for a result that can change with
any write. For bounded key and range reads, use the actual read set:
an unrelated update should commit, but neither a missing-key insert
nor an insert followed by a delete may escape validation. The price is
index work at validation and a durable decision even for a refusal.
Refuse an incomplete predicate instead of accepting a partial check.
Keep the head guard on ranked results. The [build comparison](goal-framework.md#local-store-regression-check-store)
now checks the public commands and recovered outcomes on the same history.

The ordinary [store also serves ranked text](operator.md#text-index-and-full-text-search).
Compare its exact frame scan with the optional transactional index on the
same cut. Postings move work from reads to commits, backfill and audit.
For a rare word, fewer frames should be decoded without changing a single
hit or score. Reject stale coverage or a changed answer, and refuse work
over budget. Keep both paths; this does not reopen the local writer as a
multi-PB architecture.

**No architecture has earned refinement.** The [updated comparison](research/architecture-frontier.md)
keeps state-first, ordered outcomes, ordered programs or transcripts and
reconstruction from retained views in contention. It records recent
primary work, the stronger controls it implies and missing evidence
for every goal. The local store is a reference, not the architecture
chosen for multiple PB.

[Frontier 029](research/frontier-029.md) compared **49 physical
designs** on the same demand and failure profiles. No all-cold
2 PB case fit, even with free choice of design. Separate raw audit
and whole-site replacement alone cost 8.93 GB/s on three full
copies against 8 GB/s usable. Some 10 and 50 PB cases fit because
the budgets scale with inventory, not because growth makes service
easier. Eight cold endpoints paired into four actual domains failed
all six paired-loss tests. Do not assume an eight-site deployment.

**Keep a single canonical body with directly addressed versions as
the cost control.** A conditional log gets the same representation.
Keep exact scans and independently built, verified postings as
competing ways of serving it. Reject a second full payload copy in
the studied grid. Even two empty marker paths on this filesystem
could not meet the required serial cadence. Don't build another
local encoding on the assumption that it will solve that.

[Domain 026](research/domain-026.md) now runs the [integrated
reference](reference.md) with one history per deployment, an
independent oracle, three serving configurations and real local
failure boundaries. **Keep Native as the comparison point.** New
work must preserve its historical cuts, verified restore, subscriber,
retry and current-policy checks. No rewrite of the local authority
is required to run an alternative.

[Capacity 027](research/capacity-027.md) kept the same authority
and moved two physical barriers. **Give new designs grouped learner
installation and the checked voter suffix as controls**, alongside
synchronous Native. At 80 ms spacing the combination met all 192
ACK deadlines with reserve in all six short runs. At 60 ms it still
met all 192 deadlines but only four runs had reserve. At 50 ms even
free choice among all four arms passed none. Do not select the best
latency and cheapest repair from different executions.

**Pivot from local timing to the amount of useful work behind one
protected order.** At 100 MB/s the exact 7,552-byte fixture has
60,416 ns of serial work per group after reserve. Even the lowest
observed mean start-to-ACK across the comparison exceeded 12 ms.
Keeping the same work but scheduling it differently is not enough.
The [fleet stress test](research/capacity-economics.md) also puts
Native's three-replica frames near twenty times retained payload in
these small histories. A storage topology cannot make that an
observed fleet price, nor does a faster vote remove it.

[Span 028](research/span-028.md) now shares one guarded decision
across eight actual positions on the integrated service. Keep
**direct Eight and the prepared Log** as controls. Both gave six
reserved fits in ten runs. The durable serving image helped a
specific failure: after learning, two surviving voters installed
eight positions each instead of executing the commands again.
But it added 21% to long-history frame bytes versus Log and missed
that service test. Do not make the additional image the default.
None of the 768 decision intervals fit 120,832 ns, even with all
preparation, reads and later installation priced at zero. This
rules out that serial implementation, not ordered transactions.

[Architecture 006](research/basis-006.md) combined a real local reopen
test over 261 histories with a finite search over possible surviving
records. Two of eleven minimal combinations under one modeled loss
did not use a standalone outcome list. Neither removed the information
obligation. A map from a different publication of the same length could
reconstruct a plausible but wrong order. Keep protected batched
outcomes as the control, not a winner.

**Keep batched outcomes as the implementation control.** [Handoff 007](research/handoff-007.md)
exercised two owners and an exclusive publisher as real processes.
All eight cells recovered exact outcomes and served old and current
reads with the retired owner offline. Moving decision tickets to the
owners cut publisher payload by 9–12%, but raised total stored frame
bytes by about 4% and copy bytes by about 59%. Keep the bounded copy
cursor and the failure controls; do not tune this encoding.

The files survived. This did not test independent media loss,
replicated publication, adversarial partitions or loss of P's store.
The one-host catalog is still a potential serial bottleneck. It is
not a selected multi-PB topology. Keep an independent durability and
quorum-failure test mandatory, not implied by process recovery.

**Keep both fixed search layouts.** [Branches 008](research/branches-008.md)
added writable forks, labelled temporal selection and ranked text to
the Batch path. All three layouts agreed with independent replay under
private divergence, movement, policy change, projection withdrawal and
restart. Full blocks favored frequent searches. Sparse overrides could
save writes. The adaptive rule never beat the better fixed layout at
either price; don't tune its threshold or train on this fixture.

**Keep a complete command log as the replication control.**
[Quorum 009](research/quorum-009.md) removed one voting or payload
directory, not just its process. All 24 release cells recovered the
interrupted operation and committed new work before and after
replacement. Participant tickets reduced voting bytes but added
about 30% to total stored frames for the applied joint write. These
were small, compressible requests on one filesystem, not independent
machine failures. No assumption of production throughput follows.

**Keep command replay from a protected base as the repair control.**
[Live 010](research/live-010.md) moved bulk reconstruction out of the
exclusive switch. All 12 release cells served through a learner kill,
policy change and lost responses, then wrote with the donor offline.
The switch still paused service for 30–36 ms. Reusing sparse materialized
pieces avoided three block constructions but not consistent installation
time. Do not tune the cache or train a selector on that fixture.

**Keep periodic replay as the protection cost control, continuous
refresh for tighter exposure limits.** [Protection 011](research/protection-011.md)
separated the offer and repair clocks. In nine four-second release
cases all 576 admitted transactions completed and were copied before
the deadline. Overload admitted only 16 of 64 offers/s. Continuous
refresh roughly halved maximum exposure. Splitting the commands across
parallel stores increased total learner frame growth by about 13%.
Debug missed all nine operating screens despite low final copy debt.
Always count unserved foreground demand as well as protection lag.

**Keep exact ordered validation as the interactive control.**
[Interactive 012](research/interactive-012.md) grouped up to four
individually positioned outcomes. The same-branch stale-head rule
rejected an independent writer. Exact observations allowed disjoint
work while detecting an empty-range insert, write skew, uniqueness
violations and late corrections. Three validators agreed on all
324 release decisions. Sharing reduced first-pass probes from 25
to 16 in the matched groups, but the planner accounted for only
0.92–1.27% of aggregate close time. Do not tune those workers.

**Share the physical serving commit, not the logical cut.**
[Serving 013](research/serving-013.md) retained every intermediate
version, fork and receipt while reducing serving catalog commits by
75%. Keep Grouped as the lower-occupation control. A checked suffix
shortened foreground waits but increased total work on the busiest
voter. Only three of 12 release cells passed the operating screens.
Even removing serving work at unchanged vote and learned-ledger
times would have left 44.56 ms per group in the failed suffix cell,
above the 40 ms screen. Do not tune the suffix or train a scheduler.

**Keep a complete acceptance with one carried proof as a control.**
[Closure 014](research/closure-014.md) moved the second durable write
off the normal reply path without removing majority application.
The next vote recorded the last decision, or a drain sealed it.
After a crash, the surviving majority recovered four certified and
four ambiguous positions instead of replaying eight certificates.
All 16 release cells passed the local screens, including both
two-write controls; none of the debug cells did. Carry cut total
group-close time 34–40% against the faster matched control but did
not consistently reduce occupation of the busiest voter. Keep
Recorded for comparison; neither is a production selection.

**Separate prepared history from uncertain decisions.** [Origin
015](research/origin-015.md) removed the serial writer from the
model. With every cut preinstalled, nine independent witnesses
could guarantee 32 positions per wave under one omission. Group
them into three zones and lose a zone: only eight. A stable ordered
feed cannot cross an unexplained hole just because later operations
are independent. Ordered inputs without installed state also left
8,622 of 49,668 modeled takeover readings above the replay cap.
No free predictor can beat the [exact release rule](research/release-space.md)
on the same evidence.

**Test the dependency, not another voter variation.** At 100 MB/s
of 1,000 useful bytes per position with 20% reserve, a shared worker
gets 8 µs per position. With one of three zones silent and the
original eight-position recovery limit, even a pipeline needs a
new layer of cross-zone durable evidence every 64 µs on average,
32 µs at half useful bytes. This conditional bound is on prerequisite
durability, **not** RPC latency. The prior 1,380 µs of acceptance
occupation measured the old blocking implementation, not that layer.

**A prepared index can be useful without determining the outcome.**
[Roots 016](research/roots-016.md) reopened real files after process
and directory loss. All 32 release histories recovered. Full required
no command replay; Tail saved 6.6–9.0% of pack bytes at width 32
by reserving eight positions of replay. Even a valid hash of an
incomplete posting list was not enough to earn a vote. Reconstruct
and verify coverage before publication; verify the selected path
again before trusting a negative.

**Do not tune the local authority.** Twenty-four cells met the 40 ms
reply screen but none met the separate capacity screen. Grants cut
32-position reply time 60–63% versus Ordered at the cost of requiring
eight surviving witnesses. That gain disappeared with zone loss.
Even the single, indispensable selector needed at least 14.7 times
the budget counting only its backend commit. Neither a free layout
choice nor removing index construction can fix that dependency.

**Keep useful bytes, decisions and dependent reads separate.**
[Mix 017](research/mix-017.md) held useful ingest at 100 MB/s
and varied the decision rate from 20,900 to 180,100/s. At a
hypothetical 32 µs irreversible step, averages admitted 112 of
192 traces, fixed tickets actually fit 54 and the best legal merge
fit 87. One expensive body per wave closed six scheduling gaps but
lost four cases at a different price on fresh mixes. No blanket
priority rule, learned scheduler or device selection follows.
In the hardest direct-state burst, 45 sequential updates and a
bulk prerequisite left only 3.705 µs per step. We have no verified
power-fail-durable cross-zone evidence for that price. Preserve the
eight-position screen and the [time and memory test](research/envelope.md).

**Account for the whole missing zone.** In the four-history model,
restoring just one 450 GB unit would leave all 87 timing fits inside the scaled
directional bandwidth budgets. Requiring the missing zone back in
seven days leaves 56 at 2 PB and 80 at 10 PB. If reads and writes
share the same bandwidth pool, none fit. A faster publisher alone
does not solve this.

**Keep three rotated copies as the replication control.**
[Repair 018](research/repair-018.md) recovered all 240 local cold
replacements through a repair worker kill, a live tail, a private fork
and a withdrawal. With three helpers, selective coded reads admitted
84 of 192 joint cases at 10 PB against 48 for three copies, with
an empty spare and no audit credit. Remove the third repair link:
the code fits **zero**, rotating three copies still fits 48. Each
remaining link has to move half a history for the tested codes.
Even full coverage on the [packet test](research/repair-space.md)
does not ensure affordable small reads.

**Change the topology or the physical work, not the helper priority.**
At 2 PB with a quarter-speed or absent third repair link, no balanced
four-zone code in the [relaxed bound](research/repair-cut.md) fits
even one shared-pool case without audit sharing. A scheduled scan can
help the pool, not the links. A free predictor cannot reverse that
bound. Keep the separate hot publication problem open.

**A cold code can clear the timing-eligible cases without making
more transactions feasible.** [Topology 019](research/topology-019.md)
showed that retrieving one absent Array8 packet requires six raw
reads even though repairing a whole zone reads only half of each
helper. With uncompressed uniform point demand, 176 of 192 storage
cases fit at 2 PB, 168 with a throttled helper. Both still covered
all **87** cases meeting the hypothetical timing test. Another
guard page per miss can break even that coverage. Keep the
[read-space](research/read-space.md) and rotated replication controls.

No eight-site assumption for production. Pair the eight endpoints
into four actual failure domains and lose access to two domains:
the file isn't determined. With four balanced domains and the
same metadata, at least 50.23% of raw payload must disappear to
cover the hardest 2 PB case even at idealized prices. Independent
packing achieved that on synthetic logs but not the mixed or opaque
pages. No organization-specific savings or learned placement follows.

**A private prefix cannot provide a missing client choice.**
[Prefix 020](research/prefix-020.md) admitted 142 of 192 original
calendars at a hypothetical 32 µs with known commands, versus 87
under the original rule. Requiring the preceding public result and
a client turn left 100. In the tightest hot burst the client delays
alone exceeded the deadline. Do not convert that workload to stored
commands by assumption. Keep the [release clocks](research/prefix-space.md)
and the comparison of a single surviving vote with an indistinguishable
former majority. All 45 local cases recovered through two takeovers.

**Change how evidence reaches the decision, not just how fast a
worker runs.** Eight parallel paths per live owner and a causal
packing rule fit all 48 server-owned State calendars in the byte
model. One extra µs of bulk readiness broke that result. Two bursts
leave **13,896 ns** of bulk service before reserve. None of 124
measured in-memory dispatches fit; even the fastest four-path
dispatch was 22,044 ns. This excludes that central check, not the
possibility of another architecture. The cold screen still excludes
some of the newly feasible calendars.

**Keep a conditional ordered log as the control.** [Ingress 021](research/ingress-021.md)
let both owners and the issuer check each piece as it arrived.
The [release graph](research/gate-space.md) gave the log and local
comparison the same 442 ns one-way allowance at eight stripes and
25 pieces, versus 147 ns for returning the roots. All 30 local
histories survived two takeovers. But **none of 124** live CPU
assemblies fit 13,896 ns. Even making all small-job work free would
leave 105 above the resulting necessary bound. Do not tune this
dispatch or count a known digest as a protected version.

**Test origin, not prediction.** For already verified immutable
material, preparing the first bulk object matched a free choice
of any one in all 13,888 calendar/price pairs. That says nothing
about whether the object exists early. No learned selector here.

**Reuse a protected base only for a real edit.** [Splice 022](research/splice-022.md)
opened 1,696 of 100,000 old bytes after an insertion shifted nearly
every offset. At 1,024-byte leaves the optimistic resident CPU price
fit 31/31 times. A conditional log gets the same proof as a persistent
tree. All 24 local histories survived two takeovers. Eight distant
overwrites and an independently supplied value each fit **0/124**.
Reused bytes are not new useful ingest. Keep the log and the
independent image as controls.

**A known field can change the bound; a late layout choice cannot.**
All 99,999 supported uniform widths missed the scattered edit in
the model. One prior 64-byte header per record fit its particular
column. But even the [optimal common partition](research/splice-space.md)
could cover only 904 of 12,500 possible columns at zero propagation.
No evidence of the required stable schema or permitted predictors.

**Price a read of the moved suffix.** At 2 PB raw, eight children
per base and 1,024-byte leaves, covering a shifted window required two
data packets and a separate metadata packet. Even with favorable
steady sharing, that left **32/48** State cases versus **48/48**
for a one-packet oracle. Detaching every surviving child left 20.
The timing result did not solve retained-history cost.

**One data record is possible after temporal selection.** [Edge
023](research/edge-023.md) packed the base and eight one-byte
shifts into 4,516 B per full-size group at peak, **not** a 4 KiB
record. The Log and Tree can share this projection. At 2 PB raw,
512 B allocation, one sealing pass and a throttled helper, direct
4,608 B records admitted 48/48 server calendars with the entry in
hand but only 36 fully cold. A free choice of placement never beat
the best fixed coverage in 960 comparisons. Keep [edge-space](research/edge-space.md)
as a bound, not a reason to train.

**A root per run moves the cost.** One 64 B root and a trusted
ordinal sufficed for each of 14,400 reads from a sealed 64-star
run, one 5,120 B record each. The estimated full root set for
this layout is 2.22 GB for a 2 PB all-large history, excluding
the temporal service. The binding raw case has just 55,266,433 B/s
left. Another ordinary cold record per query cannot fit. Nor did
rewriting the whole projection per append. Keep the prior log
until replacement is complete and independently protected.

**One run is not an indefinite history.** [Select 024](research/select-024.md)
selected a historical window in one sealed run, including ties,
private cuts and late corrections. A [minimum switching table](research/select-space.md)
was not always smaller than the actual clocks. For corrections,
four-byte deltas in a resident Log map covered 48/48 State calendars
at the binding 2 PB price but left only **274,100 B/s**, about
5.6 B/request. Eight-byte deltas covered 44. Making the fence and
route cold left 32. No free per-case choice beat the simple seal-time
rules in 6,400 comparisons. Keep the verified Log map, not a predictor.

**Keep a complete ordered time index across runs.** [Weave
025](research/weave-025.md) showed that a late correction can
make an old coordinate necessary again. At most two new
[routing marks](research/weave-space.md) suffice per append, but
the map alone cannot find the second. At 128 interleaved runs
every coordinate was necessary. An ordered tree on Corrections
covered 48/48 at the optimistic logical price, 44 at one line
per node, 32 with the map cold. Two actual search paths require
five 64 B lines in at least one request against a budget of four,
even with arbitrary single-copy placement and no inter-query reuse.
Do not tune that permutation or infer a predictor from these clocks.

**Do not pay twice for serving on the request loop.** In three
generated histories all arms agreed on 80 positions, including
conflicts, private cuts, physical movement, two publisher kills and
voter replacement. Native met 36/36 **local** deadlines; the two
extra-index paths each met 3/36. Refresh and reads alone used
1.746–1.776 s per 1.5 s offer window. The learned policy skipped
307 useful attempts and no wasted attempts. Keep the rule. The
60,416 B/s offer was not a test of the 100 MB/s planning rate.

- **First falsifier:** price the actual causal edge on a named
  persistence and failure topology, not a network completion or a
  volatile write. With one voting site unavailable, recover from
  a lost response and a single surviving acceptance. A full layer
  every 120,832 ns is necessary for the 1,888 B workload; the
  tight mixed server calendar permits only 32,003 ns at the
  favorable preparation price. In a two-round design with 5 µs
  per flight, that leaves **5,001 ns per persistence barrier**.
  If a design overlaps steps, supply its actual cross-site dependency
  graph and prove the eight-position bound at every crash cut.
- Independently challenge repair/read co-scheduling or another
  placement at **2 PB**, without counting a remote materialization
  twice or ignoring helpers. Price verification, erasure and
  skewed search; the favorable cached case has room for only 78
  additional random pages per query over 128 runs. Free per-case
  indexing gained only on known concentration. Not one modeled
  daily change of the indexed population paid for itself in time.
  No predictive training on that gap.
- Price cold random reads, rank statistics, late external choices,
  abandonment and erasure of unselected material. Force a failure
  between preparation and publication, including a majority with
  only one surviving acceptance. Retain the missing-site test.
- Require strict-current reads to use authorized, complete coverage
  or explicitly pay the fallback. Keep the old generation and the
  source for omitted successors until replacement is verified. Test
  the actual mixed history, not a separate fast component. Charge
  refused load, subscriber lag and accumulated retirement debt.
- Stop on stale answers, a necessary service miss or unbounded debt.
  Keep the cross-run visit bound, fresh bodies, client turns, eight
  uncertain positions, all three PB sizes and correlated failures. Do
  not use a synthetic integration result as a qualification.

Actual independent storage loss, partitions, repeated reconfiguration
and multi-host testing are still mandatory before deployment claims.

The [other integration obligations](research/architecture-frontier.md#conditions-for-calling-a-design-workable)
remain binding. No single integration test can qualify an architecture.

## Why these controls

**Pivot from the local writer to the whole architecture.** The
[scale model](scale-model.md#what-the-floor-rules-out) puts one pass over
2 PB at 55.6 hours even at 10 GB/s. It also exposes the cost of apparently
small per-version metadata. A faster checkpoint on a single writer would
not decide how one history can support strict transactions, old branches,
fresh search, ordered replay and automatic placement together.

The [architecture comparison](domain-history.md) contrasts eager state,
independent projections and transferring earlier observations to a new
cut using a shared interval. The [first falsifier](domain-history.md#observed-result)
ruled out checking only matching terms: a nonmatching insert can reverse
a ranking. A restricted validity interval agreed with full ranking in
108,000 finite cases. A range can be empty again without erasing an intervening
conflict or feed event. This is a useful distinction, **not evidence of
novelty or an architecture win**.

**Equivalent for coordination.** [Discovery 001](research/architecture-discovery-001.md)
compared four whole-system designs. With the same directory and batching,
the incremental control matched the shared interval's exchange depth in
all 57 split-owner cases. It retained 128 versus 168 logical records
across 18 separately prepared lagged reads. No further encoding work.
Perfect placement foresight only had headroom at both prices for sustained
phase changes. Do not train on that synthetic pattern.

**Keep batched publication as the reference.** [Publication 002](research/publication-002.md)
found that expiry fences a previous publisher but says nothing about its
last ACK. Two incompatible winners left identical surviving information
when decisions were private. A participant mirror enabled safe progress
with the old owner missing, but moved rather than eliminated the witness.
All 140 modeled restarts on the three progressing paths recovered the
exact prefix. No conclusion about a real distributed deployment follows.

**Keep incremental references and keyed physical guards as the control.**
[Renewal 003](research/renewal-003.md) replaced one extent without a
descendant walk in both designs across 576 modeled schedules. Extra
branches cost work when registered and released, not at the switch.
The compact frontier saved mutations but could retain one completion
per finished reader behind one stalled ticket. A restored copy needed
independent current erasure evidence. This is not authorization to
delete old packs in the implementation.

**Do not train a destination predictor on this evidence.** In
[Dependency 004](research/dependency-004.md) searching every four-state
table passed the same 55 of 64 cells as the simple controls. Only
remote bursts saved work at both traffic prices when prediction was free.
The tighter margin was less than 0.157 modeled tick per offer. No table
beat the controls after one extra tick. Near the data, exact server
continuation already matched the permitted future oracle.

**Keep transactional indexes and co-location as controls.**
[Locality 005](research/locality-005.md) found that the compact range
summary was an ordinary unsplit index. Choosing how to share counters
added eight index passes, six where co-location also failed. All eight
required zero extra coordination ticks. Of 128 scenarios with
relevant writes, an index was cheapest in 40, physical co-location in
32 and **nothing passed in 56**. Do not tune the summary or treat
locality as free.

**Treat conditional execution as a control, not the next architecture.**
An ordinary stored procedure can already avoid returning a value the
caller does not need. Even a free four-tick saving in the serial model
needs 20–55% eligible requests, depending on the mix. A real pipeline
may overlap those waits. Include both eligible and interactive requests
in the comparison and check the actual bottleneck.

Consult the [design decisions](goal-framework.md#architecture-decision-memory)
before reopening an idea. The [cost scenarios](research/discovery-controls.md)
show why a fixed audit budget cannot cover perpetual growth, even if
prediction and admission are perfect.

Representative qualification needs an authorized read-only source, an
independent inventory, approved placement and failure profile, and explicit
load, cost and operating limits. Their absence does not block modeling.

## Evidence to reuse, not a queue of experiments

There is no owner export available. The authorized generated rehearsal passed
with **576 transactions, 618 events, 32.1 MB retained**, and a verified restore.
The [size ladder](scale-model.md#observed-holdout) checked the same generated
shape up to 514 MB. It supports a planning model for that shape, not multi-PB
qualification or a reason to keep increasing data volume now.

The [two-unit proof](two-unit-proof.md#observed-result) passed all three crash
windows in both recovery modes. Relocation preserved pinned reads, and cold
fragment count did not increase payload opens on clean startup or a fixed
lookup. This supports the local publication protocol, not the file-per-fragment
layout or the cost of catalog recovery.

The [catalog contrast](catalog-recovery.md#observed-work) kept payload fixed
at 19 bytes. Clean opens and dirty opens with a valid allocator snapshot
stayed under the work budget. Dirty Scan and both forced repairs did not:
catalog reads grew from roughly 82–86 KB to about 700 KB.

The [checkpoint fallback](checkpoint-replay.md#observed-fallback) preserved
the same ACK, retry, pack and read contract after losing the newest
checkpoint. Release read 8 KiB from the older checkpoint at all three
tested cold sizes, plus five bounded journal records. Debug's additional
catalog checks still walked cold metadata. The [packed-unit proof](packed-unit.md)
reduces referenced payload files, not catalog repair.

The [write-pressure contrast](checkpoint-write-pressure.md#observed-result)
kept the older-generation recovery bound and verified every receipt. It
missed the latency screen in both comparable pairs. Journal bytes exceeded
the budget in all three; checkpoint rotation passed its component screen.
The [lossless record](redo-compaction.md#timed-result) then met the byte
screen in all three pairs, but the queue still grew.
[ACK phase timing](durable-phase-attribution.md#observed-result) showed
about 7.5 ms in journal and root syncs per ACK in the two comparable pairs.
Root syncs were the larger measured wait; encoding was small.

The [shared-root proof](group-publication.md#observed-result) halved
root sync calls and cut mean commit service by 11–19%. The pair was
atomic across crashes and exact on retry, but the latency screen still
missed. The journal still synced each decision individually.

The [journal-bundle contrast](journal-bundle.md#observed-result) halved
journal sync calls, verified all 780 receipts and cut mean commit service
by 11.6–12.4%. Bundled ACK p99 was still 684–730 ms against the 40 ms
work budget. Payload syncs are now the largest measured wait at about
5.5 ms per ACK, but targeting that phase in isolation is not enough.

The [write-path pivot](write-path-pivot.md#what-local-tuning-can-buy)
ruled out payload-only tuning. A [single durable authority](fused-publication.md#observed-result)
then passed the crash and final-unit loss controls and the paced gate:
13.1–14.3 ms ACK p99 versus 599–614 ms for the matched control. All
780 receipts recovered from the older checkpoint. Keep fusion opt-in;
this is not a reason to tune the same writer further on the same fixture.

The [indexed checkpoint proof](indexed-checkpoints.md#observed-result)
reused unchanged pages and recovered after newest-generation loss.
With the same tail requests, an 8.21× larger catalog increased
generation writes only 1.21–1.32×. Four of six rotations still missed
the 21.4 ms foreground planning envelope. Keep the indexed format
opt-in and do not count bounded bytes as a latency pass.

Checkpoint overlap is no longer the default experiment. Reopen it only
if the chosen architecture needs this writer and its blocking cost is
decisive. At four-decision spacing the older cut may already be eight
decisions behind. An earlier immutable cut, ordered switch, stalled-builder
backpressure and exact fallback after abort remain required; neither
increasing replay nor hiding maintenance debt is an option.

## Record rehearsal evidence

After the [bounded rehearsal](import-rehearsal.md#commands), record its evidence:

```sh
cargo build --release --locked -p qoredb-goals --bin qoredb-goals
target/release/qoredb-goals record-rehearsal \
  --evidence-dir "$work/evidence" --archive "$archive" --json
target/release/qoredb-goals history --archive "$archive" --task import-rehearsal
```

Keep the archive in a private location outside the source. The command reads
only `summary.json`, `checks.json`, `backup.json`, `verify.json` and `restore.json`
in the evidence directory (regular files, at most 4 MiB each). It checks the
required reconciliation and guards, resume counts, and that the separate package
receipts agree with this store and backup. It binds the exact file hashes and
keeps compact reported counts, wall time and space in the existing goal archive,
without storing paths or payloads there. Keep the raw evidence separately.

- **Exit 0 (`checked`):** the packet is consistent. For a reviewed real slice,
  use the reported time and space to plan the next run; don't extrapolate a
  qualification.
- **Exit 3 (`blocked`):** a completed packet is missing or contradicts evidence;
  resolve the named blocker before scaling. The blocked attempt stays archived.
- **Exit 1:** no readable completed rehearsal summary or an I/O/archive error.
  An early launcher refusal has no completed summary; keep its bounded logs.

Identical observations return the existing entry. Observations are not
qualification records, champions, promotion rounds, or research holdouts.
`declared_approved` is only a source declaration, not an approval by the
framework. The receipt checks recorded outputs, not the source, package bytes,
or whether the operator really ran independent commands. Use a current goal CLI
to open archives containing observations; older readers don't know that entry type.

## Measure whether the workflow helps

Keep the existing runbook as the baseline. Compare runbook review with runbook
plus the receipt on up to four matched pairs of fresh operator tasks. Match by
scope and the decision needed; vary the order
and don't let the same reviewer see both copies of an identical packet. Pin the
expected decisions from the raw evidence before review, and score against those
checks without knowing the workflow used. The decision is to repair a packet,
obtain missing owner inputs, or use a verified slice to plan the next size.

Record active operator minutes (including setup and corrections), retries, and
false approvals per task. Do not substitute rehearsal wall time for operator
time. Keep the assisted workflow only if it makes no false approvals, is at
least as correct on the other decisions, and either cuts active time by at least
20% without extra retries or removes retries without increasing active time.
Stop after the four pairs or 45 active operator minutes, whichever comes first.
If real tasks are unavailable or the comparison is inconclusive, keep the
runbook as the default. Do not manufacture failures or open a sealed holdout to
show improvement.

The [first operational review](generated-rehearsal.md#workflow-result)
agreed on the product decision but did not show that the receipt improved the
workflow. Keep it as an optional record, not a required extra step.

## When to refine

Start with the global shape: what must remain true as the domain grows and what actually
grows? Write the simplest model, then attack the assumption whose failure
would change the layout or workflow. Choose the cheapest trustworthy check
and a stopping rule. If useful evidence already exists, reuse it. After the
check, either advance, fix the measured blocker, or identify the external input
needed. Apply the [refine-or-pivot rule](goal-framework.md#experiment-admission-refine-or-pivot)
whenever an absolute gate fails. When a decision changes, update this page
and the [affected roadmap entries](roadmap.md#keeping-the-roadmap-current)
with the evidence in the same change. Keep individual run details in the
[verification record](verification.md).
