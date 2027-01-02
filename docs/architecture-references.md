# Architecture references: order, durability and reconfiguration

How can QoreDB add machines, replace storage and change protocols without
asking an application to start a new event history? These are **references,
not selected components**. The [campaign](campaign.md) records decisions.
The [broader comparison](research/discovery-controls.md) covers adjacent designs.

| Question | Where to look |
|---|---|
| Can shards store data in parallel but expose one sequence? | [Scalog](#scalog) |
| Can the protocol behind that sequence change while it is in use? | [Meta Delos](#meta-delos) |
| What should we batch, replicate, move or archive? | [Kafka](#apache-kafka) and [Northguard](#linkedin-northguard) |
| Can clients keep their identity and progress across a migration? | [Xinfra](#linkedin-xinfra) |
| Which transactions may commit, and what has to survive a crash? | [Database baselines](#database-baselines) |

For example, two transactions see an empty range and propose inserts
at different keys inside it. A shared log could order both proposals.
With an unchanged-empty-range guard, only the first can succeed.
QoreDB must also remember the second caller's conflict on retry and
must not emit a business event for it. This is the difference between
**ordering proposals** and **recovering decisions**.

## Apache Kafka

[Kafka's design](https://kafka.apache.org/39/design/design/) batches records
into sequential file appends and serves recent reads from the OS page cache.
Each partition has its own offsets. Kafka transactions can span partitions,
but they do not give all records a single cross-partition order.
`acks=all` waits for the in-sync replicas; `min.insync.replicas` sets a
minimum for accepting such writes. Neither means a physical `fsync` per record.

[Tiered storage](https://kafka.apache.org/39/operations/tiered-storage/)
copies completed segments to remote storage. For QoreDB the attraction is
reusing verified immutable history instead of recopying it on every refresh.
The active tail still needs protection. A sparse index can guide a seek,
but [Eyelet](research/eyelet.md) shows why QoreDB must check the exact
position and contents before returning a result.

## LinkedIn Northguard

[LinkedIn's engineering report](https://www.linkedin.com/blog/engineering/infrastructure/introducing-northguard-and-xinfra)
describes **log striping**: a range is an ordered sequence of segments,
each with its own replica set. New segments can use new brokers without
first moving the whole range. An active segment accepts appends; a sealed
one is immutable. When a range splits, the parent precedes both children.
When they merge, both precede the merged range. Neither rule orders every
record in one child against the other.

Northguard shards metadata across Raft groups, limits outstanding work
with streaming windows and batches writes by time, size or count. The
file-per-segment store writes a write-ahead log (WAL), appends to segment
files and syncs them. LinkedIn reports syncing all replicas before the
producer acknowledgement. Batching is not permission to skip durability.

Labs has [local sealed ranges](architecture.md#d020--move-a-consecutive-prefix-into-immutable-local-ranges)
and [a checked route switch](architecture.md#d021--publish-an-external-range-before-switching-its-route).
Neither demonstrates online range splits or self-balancing replication.
In [Stripes](research/stripes.md), majorities for individual fragments
could still leave zero sites with a complete QoreDB decision.

## LinkedIn Xinfra

[Xinfra](https://www.linkedin.com/blog/engineering/infrastructure/introducing-northguard-and-xinfra)
is LinkedIn's virtual publish/subscribe layer over Kafka and Northguard.
It keeps a stable topic name and manages consumer checkpoints. A topic
can have one epoch on Kafka and another on Northguard. Producers write
to both during migration, then consumers move; retained earlier epochs
remain readable. This is a different job from segment placement.

For QoreDB a stable name alone is insufficient. If the two writes
disagree or only one succeeds, recovery must know which decision won.
Old cuts, exact retries and consumer checkpoints must still identify
the same history. [Handoff 007](research/handoff-007.md) checked a
local move with continuing writes, not a two-backend migration.

## Scalog

**Store the bytes in parallel; order compact descriptions of progress.**
[Ding et al., NSDI 2020](https://www.usenix.org/conference/nsdi20/presentation/ding)
describe a persistence-first shared log. Storage servers replicate
records within their shards before the records have global positions.
The Paxos-backed ordering layer combines progress reports into a
**cut**: the fully replicated prefix length for each primary log segment.
It orders cuts, not the payload of every append.

For example, suppose the counts for two segments advance from `(2, 1)`
to `(3, 3)`. The new records are A3, B2 and B3. With A before B in the
fixed ordering rule, every server can assign those three positions in
that order. The cut alone specifies membership; the deterministic rule
orders the additions. Clients receive the resulting global positions.

Shard finalisation is ordered with the cuts. The last cut before
finalisation identifies the shard's ordered records; clients must
resubmit records outside it elsewhere. Adding shards grows the progress
information the ordering layer has to process and distribute.
See [§§4.1 and 4.4](https://www.usenix.org/system/files/nsdi20-paper-ding.pdf).

**QoreDB gap:** bind the order to atomic outcomes across shards, including
dependencies, conflicts and lost replies. [Convoy](research/convoy.md)
ran guard reads in parallel but retained one local writer. It did not
demonstrate replicated shard cuts or higher multi-machine throughput.

## Meta Delos

**Change how later entries are ordered without renumbering earlier ones.**
In [Virtual Consensus in Delos](https://www.usenix.org/conference/osdi20/presentation/balakrishnan)
(Balakrishnan et al., OSDI 2020), a `VirtualLog` maps consecutive position
ranges to underlying logs called **Loglets**. A new range can use different
membership, code or even a different consensus protocol. Scalog addresses
parallel placement; Delos addresses continuity across a change of protocol.

1. Seal the active Loglet. New appends through the old mapping must fail.
2. Call `checkTail` after sealing to find the **first unwritten position**.
   If the old log ends at 41, the successor starts at 42.
3. Conditionally install the new chain in the versioned `MetaStore`.
   Competing replacements cannot both win against the same old version.

If the coordinator disappears between sealing and installation, another
client can complete the transition. Clients with stale mappings must
refresh them. [§3.2](https://www.usenix.org/system/files/osdi20-balakrishnan.pdf)
describes the switch; [Meta's overview](https://engineering.fb.com/2019/06/06/data-center-engineering/delos/)
explains why strongly consistent reads also need to catch up to the log.

**QoreDB gap:** revoking a writer does not reveal what it acknowledged.
[Publication 002](research/publication-002.md) demonstrates that distinction
with a finite model, not a Delos deployment. A replacement must recover
the exact prefix, reject delayed old writes and preserve historical reads
even after the previous implementation is retired.

## Database baselines

- **[FoundationDB](https://doi.org/10.1145/3448016.3457559): separate roles.**
  Commit proxies, version assignment, conflict-range resolvers, logs and
  storage servers need not scale together. Declaring an empty range as a
  read can catch an intervening insert without locking every missing key.
  Convoy borrowed the range idea. A recent-write conflict window is not
  an indefinitely retained history of business decisions.
- **[Google Spanner](https://www.usenix.org/conference/osdi12/technical-sessions/presentation/corbett):
  preserve real-time precedence.** Replicated groups and cross-group
  commit work with bounded clock uncertainty and commit wait. QoreDB
  needs to account for that infrastructure or another way to establish
  freshness. A timestamp alone does not prove a complete feed prefix.
- **[Calvin](https://doi.org/10.1145/2213836.2213838): order before execution.**
  Replicate ordered batches and schedule independent work concurrently.
  Count how the system discovers read and write sets. An interactive
  caller may need one answer before choosing the next key; the engine
  cannot invent or silently rerun that choice.
- **[Amazon Aurora](https://doi.org/10.1145/3035918.3056101): send changes,
  not whole pages.** Compute sends redo to replicated storage, which can
  reconstruct pages. This moves work rather than removing it. Reads
  still need a complete version at the requested cut, and repair and
  catch-up still compete with foreground work.
- **PostgreSQL: share the flush and archive continuously.**
  [WAL](https://www.postgresql.org/docs/current/wal-intro.html) lets many
  commits share a flush. [Point-in-time recovery](https://www.postgresql.org/docs/current/continuous-archiving.html)
  combines a base backup with a continuous log sequence. QoreDB must
  include guarded outcomes and consumer state, not just successful events.
  [Towline](research/towline.md) shows what event-only replay loses.

## What would have to work together

For one transaction touching two ranges, distinguish three questions:
**which effects are valid, where the transaction sits in the shared order,
and what a successor can prove after the writer disappears.** These need
not require three serial writes. They do require the same answer after a
lost reply, a routing change or replacement of the log implementation.

[Fused publication](fused-publication.md) covered a body and two witnesses
with one local file sync. Those copies shared a failure domain.
[Outrigger](research/outrigger.md) overlapped copying with bounded sync
work on a protected base. It did not establish continuous protection from
an initially unprotected live store. Neither result proves the composition.

**Replication is not an independent backup.** A bad change can propagate
to every live replica. Keep a separately retained, verified recovery path
and demonstrate restore without the writer. Compare the whole cost of
ongoing writes, reads, movement, repair and verification on the
[same growing history](scale-model.md#keep-the-event-source). No published
throughput or failure guarantee above transfers to QoreDB.
