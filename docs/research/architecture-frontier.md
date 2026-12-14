# Which architecture is worth building?

**No complete design is demonstrated yet.** We have a local reference,
useful physical prototypes and candidate ways of combining them. We do not
have evidence that any combination keeps [all nine promises](../contract.md)
under growth and failures. This is a decision about what to **compare**,
not an implementation endorsement. See the [campaign](../campaign.md).

## Start with the whole system, not the last failed test

After [the first comparison](architecture-discovery-001.md), tests of
publication, renewal, prediction and locality did not close the gap
between a working local store and a distributed authority. In particular
[Locality 005](locality-005.md) priced a **serial
lane**. Its 56 misses are not 56 impossibility results for a pipelined
system. A network wait can increase one caller's latency without occupying
a shared resource the entire time. An ordinary stored procedure can also
forward a condition without exposing its intermediate answer. Neither
observation warrants building a special conditional API.

Require a fixed domain contract, independently checkable histories and
the same allowed failures in every arm. Vary **what becomes durable
first, when the order becomes irreversible and how old cuts are served**.
These choices can be recombined; they are not product names.

| Whole system | Best reason to keep it | Where it could fail |
|---|---|---|
| **State first**: replicated transactional partitions update versioned state and critical indexes together. A certified frontier merges them into one stable feed. Persistent roots share forks; cold versions live in movable units. | Fast current reads and local constraints. Give it overlapping replication and checked range leases. | One slow owner can stop a closed prefix even for unrelated work. Synchronous index fan-out, clock assumptions and closing gaps under reconfiguration must be priced. |
| **Outcomes first**: stage immutable bodies in parallel, validate actual reads, seal an ordered batch of decisions and retry evidence. Independently maintained temporal, text and branch views catch up through exact suffixes. | The strongest reference so far. A compact decision need not route all payload or await an unrelated index. | A hot validator, uncertain batch or lagging projection can dominate. New reads need exact coverage, not a per-shard latest vector. Recovery must not scan historical metadata. |
| **Program or transcript first**: durably schedule closed commands or interactive transcripts, then deterministically adjudicate their consequences. Serve from versioned state with a replayable suffix. | A result forced by surviving inputs need not be independently chosen again. Replicas can overlap useful work with ordering. | Who records external choices, predicate observations, policy versions and nondeterminism? Price failed attempts, upgrade-compatible replay and the fallback for transactions that cannot be predeclared. A scheduled request is not a commit. |
| **Reconstruct from retained views**: close the same transaction, but derive which parts of its order need another representation from what surviving owner histories and query indexes already distinguish. | Could make an index already required for serving useful for recovery, reducing extra durable writes. | Couples index replacement to authority. A missing, stale, forbidden or reinterpreted view may erase the only distinction. A global position or proof of completeness is not free. |

For every row compare eager versus reconstructible views, shared roots
versus record-level divergence, and separately scheduled versus shared
verification I/O. Give each an automatic rules-based allocator and
an equally privileged learned challenger. Do not take the best phase
from each design and describe the combination as measured.

## What changed after checking primary work

Targeted review on 2026-12-12, not continuous monitoring, an exhaustive
novelty search or reproduction of the authors' results. For evolving
systems the claim is about the linked paper, not today's service contract.

| Primary work checked | Change to the comparison | What does not transfer |
|---|---|---|
| [Tiga, SOSP 2025 technical report](https://arxiv.org/html/2509.05759v1), especially appendix F; [Quirinus, Nov 2026 preprint](https://arxiv.org/html/2611.05882v1) | Include clock-assisted one-shot execution and deterministic batch ordering with speculative execution and reordering. Test both known footprints and a value the caller must see before choosing. | Decomposing a transaction or replicating procedure parameters does not remove an external choice. Include extra reads, revalidation, fallback and batch formation. |
| [Aurora DSQL, July 2026 preprint, §2.4](https://arxiv.org/html/2607.13276v2) | Allow disaggregated adjudication, many ordered journals and downstream consumers. Keep the large payload off the conflict resolver. | The paper chooses strong snapshot isolation. Write-write checking alone can admit two writers relying on the same empty range. Require strict mode and a stable domain feed. |
| [LogDrive / Conflux, OSDI 2026](https://www.usenix.org/conference/osdi26/presentation/vickers) and [Belfast, OSDI 2025](https://www.usenix.org/conference/osdi25/presentation/bhat) | Vary durability placement separately from sequencing. Allow provisional work before agreement on the final order. | A log does not by itself validate interactive predicates; provisional order cannot become an ACK, retry receipt or permanent feed position. |
| [Bodega](https://www.usenix.org/conference/osdi26/presentation/hu-guanzhou) and [WriteGuards](https://www.usenix.org/conference/osdi26/presentation/mao-ziming-writeguards), OSDI 2026 | Include responder-covering quorums and range-level rejection of writes delayed across ownership change. Test a delayed write at the storage boundary, not just a new owner in the directory. | A linearizable key read is not a fresh multi-owner snapshot or proof of range absence. |
| [Lakebase, PVLDB 2026](https://www.vldb.org/pvldb/vol19/p4385-pandis.pdf) and [Chronos, Sept 2026 preprint](https://arxiv.org/abs/2609.14889) | Give fast forks both timeline-plus-delta and per-record interval controls. Charge deep ancestry, sparse divergence, hot siblings and detachment. | A recovery window does not provide indefinite branchability. Filtering for visibility is not proof of correct cross-branch constraints or erasure. |
| [Fast Indexing for Temporal IR, PACMMOD 2025](https://doi.org/10.1145/3749164) | Compare time-first partitioned postings as well as term-first lookup. Vary the number of siblings changing the same term. | Matching an interval and terms is not ranking over the exact selected corpus. A nonmatch can reverse the winner. |
| [Declarative IO / DINGO, OSDI 2026](https://www.usenix.org/conference/osdi26/presentation/athlur) | Allow scheduling several maintenance obligations against one read when their objects, generations and deadlines actually overlap. | Verifying a source does not verify its replacement or a second independent copy. Don't apply someone else's I/O savings percentage. |
| [Declarative Data Services, May 2026 preprint](https://arxiv.org/abs/2605.20690) and [GenDB-V, Dec 2026 revision](https://arxiv.org/abs/2611.02779) | Separate bounded mechanism generation from a fixed semantic target. Attack controls and generated designs with valid counterexamples, including performance cliffs. | A deployed smoke test or verified analytical query does not prove a transactional, crash-recoverable history. We have not formally verified this engine. |

## What can already be ruled out?

[Origin 015](origin-015.md) reopened all four starting points.
Ordered lanes need evidence for a common cut. Deterministic programs
must retain external choices and keep replay bounded. Prebuilt state
can move work before publication, but it cannot manufacture independent
failure domains. A flexible outcome log gets the same release rules.
The [search](release-space.md) separates the largest prefix that
could be final from the amount still uncertain under a declared loss.
Use the actual correlations, including failure of a shared store,
power domain or administrator. Do not equate nine logical endpoints
with nine independent witnesses.

[Mix 017](mix-017.md) found two independent constraints. At the
same useful byte rate, prioritizing small requests can delay the
bulk transaction one of them must observe. At the same foreground
price, a bound for repairing one unit can miss the budget for
restoring a lost zone. Keep a complete log with sliced, independently
placed bodies as a control. A label such as persistent memory does
not establish how fast the next irrevocable cross-zone action is.

[Repair 018](repair-018.md) found a reversal even when every layout
recovers the same bytes. Selective coded reads beat three rotated
copies with all helpers at 10 PB, but lost every endpoint fit when
the third repair path disappeared. Model the cuts induced by actual
power, network and administration boundaries, not just minimum
fragment counts. [Packet access](repair-space.md), the pooled byte
floor and the last surviving link are separate checks.

[Topology 019](topology-019.md) narrowed the eight-domain hypothesis.
The array layout covers all 87 timing-eligible cases in its balanced
uniform-read model. Its [per-packet cost](read-space.md) still
breaks the storage budget on other calendars. Two inaccessible
pairs of endpoints also leave ambiguous data, not just more expensive
reads. No amount of scheduling can choose between indistinguishable
histories. Keep the actual failure sets explicit on both cold and
hot paths.

[Prefix 020](prefix-020.md) separates results that may stay private
from inputs which **cannot exist** until an earlier reply. The log
and prepared-state path can share the former opportunity. Neither
can issue the latter on the client's behalf. Eight parallel data
paths made a conditional timing model fit but did not make the
coordinator's actual content check meet the necessary budget. Count
the entire dependency, not just the slowest isolated stripe.

[Ingress 021](ingress-021.md) let the issuer and both owners check
the same arrivals independently. Comparing at the owners rather
than returning both roots saves two modeled flights. A conditional
log gets the same saving. No measured live assembly cleared the
binding service limit, even without propagation. Earlier verified
content changes that test; a known digest by itself does not.
Keep [release evidence](gate-space.md) separate from retention,
current authorization, publication and a client's next choice.

[Splice 022](splice-022.md) changes the origin contract **only**
for edits of a protected base. A relative subtree moves without
rehashing the suffix. A conditional log can keep the same index.
A shared representation can save cold bytes yet need another page
and separate proof to read across the shifted boundary. Compare
with a standalone image on both failed reads and parent retirement.
An earlier schema split helped a specific column, not every edit;
use the [coverage bound](splice-space.md) before proposing a selector.

[Edge 023](edge-023.md) puts the source intervals, ordered recipes
and proof in one [cohort-compatible group](edge-space.md). Both the
log and the tree can build the same projection. A run of many groups
can share a trusted root if the authorized temporal result supplies
a stable ordinal. The cost moves to larger records, earlier grouping,
time spent waiting for the run and the service that maps a logical
request to its ordinal. Keep the fully cold and per-rewrite cases.

[Select 024](select-024.md) resolves the ordinal **within one sealed
run**. A time vector can beat an optimal band-switch count on
corrections. Neither the vector nor the switch table selects among
overlapping runs for one key. Keep the exact time vector and the
ordinary log that can regenerate it. A directory of nonoverlapping key
ranges is a workload assumption, not a solution for a growing hot key.
Test the cost of keeping that property through new commits, private
forks, deletion and renewal against an ordered multiversion index.

[Weave 025](weave-025.md) replaces the independent run probes with
one augmented time order. A late insert needs at most two new
[routing marks](weave-space.md) per affected path, but finding the
second one needs information that may have been omitted. An
interleaving can force the entire sequence. Even when the index
fits on logical comparisons, coarse memory reads, cold pages and
updating an ordered array can break the budget. Compare maintenance
with a persistent ordered index allowed the same packing, not just
with complete resealing per append.

## What changed on one integrated history

[Domain 026](domain-026.md) forced the serving alternatives to
pay for fresh checks on the same service. [Capacity 027](capacity-027.md)
separated occupancy and replies. [Span 028](span-028.md) added
independently durable preparation and an eight-position conditional
decision to that service, rather than testing an isolated selector.
Direct publication and a conditional log both remain strong. An
additional durable serving image displaced command execution on a
learned crash but did not displace its own steady catalog costs.

The 2026-12-14 primary-source refresh changed the comparison, not
the contract. Allow the log speculative positions before confirmation
([Belfast §§3.2, 4.8](https://www.usenix.org/system/files/osdi25-bhat.pdf))
and separate candidacy from the durable append
([DSQL §5.1.1](https://arxiv.org/html/2607.13276v2)). Give it
deterministic intra-batch order
([Quirinus §4](https://arxiv.org/html/2611.05882v1)) without
assuming the next external choice exists
([Tiga Appendix F](https://arxiv.org/html/2509.05759v1)).
These are not proofs about our quorum, multi-PB workload or loss
bound. In particular revocable private speculation is not itself
uncertain irreversible progress.

## What changed when pricing the whole system

[Frontier 029](frontier-029.md) inverts grouped durability, search
and movement rather than crediting a single-write slogan. In the
2026-12-14 primary-source refresh, the following changed the controls.
These are claims about the cited publications, not reproductions or
statements about current hosted services.

| Source | Admission consequence |
|---|---|
| [Aurora, SIGMOD 2017 §3.2](https://doi.org/10.1145/3035918.3056101) and [2018 §§2–3](https://doi.org/10.1145/3183713.3196937) | Shipping redo instead of pages is compatible with storage-side materialization. Count its work and require a complete, fenced read point. An allocation limit is not the same as our uncertainty bound. |
| [Socrates §4](https://www.microsoft.com/en-us/research/uploads/prod/2019/05/socrates.pdf) | Include a shared derived tier that waits for the requested log position, pays for catch-up and cannot indefinitely absorb a blocked archive. No old-page substitution. |
| [Wu et al. §6](https://db.cs.cmu.edu/papers/2017/p781-wu.pdf), [WiscKey](https://www.usenix.org/system/files/conference/fast16/fast16-papers-lu.pdf) | Compare logical versus direct version references and charge the additional fetches, candidate verification and movement. Only complete coverage can rule out a match. |
| [Optane measurements](https://arxiv.org/html/1903.05714v2), [FaRM](https://www.usenix.org/conference/nsdi14/technical-sessions/presentation/dragojevic), [SafarDB preprint](https://arxiv.org/html/2603.08003v3) | Distinguish a local persistence domain, remote memory access and volatile replication from a recoverable order across failure domains. No sub-microsecond quorum price inferred. |
| [NOPaxos](https://www.usenix.org/conference/osdi16/technical-sessions/presentation/li), [Spanner](https://www.usenix.org/conference/osdi12/technical-sessions/presentation/corbett) | Separate order, flight latency, forced persistence dependencies and failover. A measured request latency or recovery delay is not automatically the service time of a serial layer. |

None supplies a measured, power-loss-safe decision step under the
site outage and read/repair conditions used here.

## New hypothesis: let the obligations determine the redundant copies

Instead of choosing a log and adding indexes afterwards, ask what two
valid histories a successor, a reader or a subscriber **must tell apart**.
Find combinations of existing representations that make those distinctions
possible after the allowed losses. This reverses the usual direction of
design: start with failures and observable consequences, then propose
where authority could live. It does not assign authority to an arbitrary
cache. A required projection would have to become a protected part of
the commit and recovery contract.

An example: two complete per-owner streams can have ambiguous relative
order. One stream's global position map can disambiguate both. Could
that map, already used for feed seeks, replace a second ordered list?
The [reconstruction experiment](basis-006.md) tests the information
requirement and one loss. Compete against a batch witness allowed the
same representation, not against an uncompressed duplicate payload.
This is a combination to test, not a priority claim.

The larger proposal is to let a physical planner **exchange** one
representation for another only when old and new are both verified at
the same cut and all outstanding users retain their distinctions
through the switch. During reconstruction, corruption or policy change,
withdraw that path from the planner. Keep the original until every
promised failure case has a replacement; otherwise refuse the move.
Charge temporary double occupancy, synchronization, lookup and repair.
If the strongest ordinary replicated index permits the same moves at
the same cost, keep it. A finite set search can suggest a swap but
cannot certify the protocol, grant access or authorize deletion.

## Conditions for calling a design workable

Do not add up the rows. Each has to hold for the **same** candidate.

[Domain 026](domain-026.md) is the first common reference for these
obligations. It exercises the same schedule on Native and on a
rebuildable, actor-scoped secondary using either the deterministic
or learned storage policy. The [goal-by-goal gaps](domain-026.md#joint-gate-not-nine-separate-success-claims)
are part of the result. Compete with that working service, not only
with an idealized lookup. Keep the native projection's cost unless
the challenger actually removes it.

| Obligation | First integration evidence needed |
|---|---|
| G01 Administration | Automatically move a busy range and rebuild an index with an old pin, a late old-owner write and bounded retirement debt. No operator routing. |
| G02 Ingest | Measure useful durable bytes/s, conflicts, ACK tails and actual occupation of the bottleneck under concurrent reads, backfill, verification and repair. |
| G03 Transactions | Compare a dynamic two-owner transaction, an empty-range race and a read-only client against a real-time serial oracle. Retry the exact intent when the publisher dies. |
| G04 Branches | Keep a private fork writable across movement. Prove old parent and sibling cuts, including a private delete, stay distinct. |
| G05 Points | Compare latest, historical, deleted and missing-coverage outcomes before and after loss and repair. |
| G06 Ranges | Page a pinned interval across a split, late correction and time tie. Check the whole page sequence including empty pages. |
| G07 Search | Rerank independently at each labelled cut. Include a nonmatching insertion, changed branch statistics, deletion, denied data and missing postings. |
| G08 Streaming | Hold an old subscriber through the switch and catch up to live under backpressure. Match positions, identities and every whole transaction. |
| G09 Cost and automation | Compare all read, write, copy, energy, transition and policy costs at equal guarantees. Measure a permitted learned action against an automatic rule including bad moves, rollback and drift. |

Keep growth, workload and isolation explicit. At the [illustrative rates](discovery-controls.md#coupled-scale-scenarios)
of 100 MB/s and 1,000 bytes per decision, 20% reserve leaves **8 µs
of exclusive work per decision** on a single shared resource, not an
8 µs response deadline. Batching can amortize fixed work but cannot
remove a per-decision bottleneck. At 10 PB just checking two physical
copies every 30 days needs 8.21 GB/s under the same assumptions, more
than the 8 GB/s usable. Even perfect co-scheduling cannot fix that.
Require capacity that grows with retained history and separate hot-path
and renewal budgets. These are planning constraints, not owner limits.

An integration demonstration is still not [qualification](../baseline-multipb.md).
That requires authorized representative history of at least 2 PB in
one domain, an independent inventory and predeclared placement, failure,
operating and cost limits. Do not pool unrelated organisations.
