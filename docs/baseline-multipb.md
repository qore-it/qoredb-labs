# Multi-PB qualification: one authoritative history, all nine goals

**One domain must retain at least 2,000,000,000,000,000 logical bytes
of representative application payload** while meeting [G01–G09](contract.md)
together. We use two decimal PB as a measurable minimum for "multiple",
not a growth limit. Qualify the **larger** amount if the approved domain
contains more. Neither the former 10 TB target nor 1 PB qualifies.

Count each retained logical version's payload once at a declared cut.
Do not count shared ancestors again for each branch, retransmissions,
replicas, indexes, backups, sparse length, raw input or unrelated databases.
Legitimate distinct versions count even when physically deduplicated.
Reconcile authorized erasure and retention exceptions explicitly. A
generated workload, declared count or extrapolation cannot qualify.

The [campaign](campaign.md) records the current decision and the smallest run
that can advance it. Use the [scale model](scale-model.md) for planning; this page
defines full qualification, not the pilot. The [executable checklist](goal-framework.md#5-the-joint-product-checklist)
checks evidence for review; it cannot inspect or approve the installation.

## Scope and continuity

Pin a common plan **before** observing results: independent inventory and
expected history, workload including skew and growth, permitted policy
transitions, scenario IDs and case counts, failure matrix, oracles, limits,
cost model and negative controls. Name a single subject per arm: build,
configuration, topology, identity, lineage, starting cut and observed cuts.
Do not stitch results from incompatible configurations, data or guarantees.
Fault, restore and upgrade phases may use isolated copies of that subject;
bind them back to the same history and declared schedule.

For each organisation, declare the domain, access boundary, transaction
scope, workloads and failure assumptions. Where resources are shared,
challenge isolation with overlapping identifiers, asymmetric load, recovery
and maintenance; check both data separation and each service envelope.
Qualify claims per profile. Do not average away a failure or infer that
one domain's permissions extend to another.

Require a **joint history** exercise as well as one report per goal. Hold
an old reader and a lagging subscriber across a branch fork, a multi-unit
transaction, a late correction, delete and restore, online split/move,
index replacement and format upgrade. Keep other writes and checks active.
Interrupt publication, recover a lost ACK, lose a required unit, repair
from independent evidence and verify a restored copy. At each cut compare
logical identities, transactions, outcomes, ordered feed, temporal and
ranked results to the independent inventory and oracle. Check gaps refuse
and deliberate policy exclusions do not silently resurrect on replay.
Reconcile both old and current views **after** replacing the original
physical representation. Check supported rollback and fail closed on
unsupported interpretation or counter exhaustion.

Indefinite means no routine horizon for discarding the domain's facts.
Require multiple lifecycle transitions, evidence of work and backlog
throughout, and a continuing repair, integrity, media and schema renewal
plan. A finite run tests that plan under a declared envelope; it cannot
prove survival forever. Retry-ID expiry and legal erasure are separate
explicit contracts, not maintenance shortcuts.

## What “working well” must cover

- Import/replay a read-only source copy or a representative, approved trace. Specify
  source format, event sizes, transaction shape, key skew, history depth, late events,
  deletions, retention and retry IDs. Count accepted durable work separately from
  attempted, refused, repeated and unacknowledged work.
- Serve current/historical point reads, paginated ranges, ranked text, branches
  and transaction replay through live handoff under sustained ingest **and
  real background work**. Exercise strict interactive and read-only transactions,
  including phantoms, uniqueness and real-time order. Declare freshness/coverage and the
  durability and integrity profile before comparison. Report latency distributions and
  useful throughput, not just setup success or a short warm microbenchmark.
- Exercise healthy open, unclean recovery, lost-ACK retry, corrupt input and verified
  backup/restore. Report coldness and exactly what was checked; fast serving isn't
  verification of unread bytes. Set separate readiness, recovery and audit bounds.
- Cap and observe memory, maintenance backlog, temporary space and I/O. For
  audit debt, record count, oldest unverified age, and gaps in observation;
  ending fully caught up isn't enough on its own. Measure durable logical
  bytes/s as well as useful operations/s. Charge retained and temporary
  storage, branches, retries, requests, copies, compute, transfer, energy,
  maintenance, migration, rebuilds, telemetry and learning. Compare automatic
  administration and autonomous learned actions against safe rule controls;
  include forced refusals, reversals and failed changes. A full sequential
  pass at 1 GB/s alone is about 23 days at the floor.

## Qualification boundary

The single-host Linux engine on sync-honoring storage is a reference,
not the deployment assumption. Specify the intended placement, membership,
failure domains, consistency and durability boundary, network, fencing,
replication and repair policy. Exercise actual failure classes relied upon,
including partitions, stale owners, device or replica loss as applicable.
State exclusions. A process abort is not a power cut or a site failure.
No current experiment qualifies a distributed deployment.

The real data location, permission to read it, hardware/placement, space for verified
copies, sustained load, and acceptable latency/recovery/cost limits have not been
established. Use disposable data for development. Do not point a synthetic runner at
the owner's data, touch old prototype authorities, treat generated data as representative
without review, or mark the multi-PB baseline qualified from a smaller run.

## Admit a real qualification run

1. Pin an authorized read-only source manifest and an import mapping. Declare how
   opaque IDs, deleted state, transactions, event time and oversized or malformed
   records are represented. Give each request a stable identity across interrupted
   imports. Reconcile **retained** payload bytes and record counts against an
   independent source inventory; a larger input file does not prove retention.
   For a normalized NDJSON import, [source preflight](source-preflight.md) gives an
   exact input digest and transaction-shape counts without opening a database.
   Use its payload count for planning only: duplicates and state-dependent
   refusals still need reconciliation against the imported, audited history.
   Preserve the selected file order and per-chunk identity in an [import
   manifest](import-plan.md). A completed, verified chunk should not have to be
   opened again just to resume a later chunk.
   Start with the bounded [import rehearsal](import-rehearsal.md), not the
   full source.
2. Name the writable placements and separately budget the store, allocator/maintenance
   peaks, restore destination and verified backup. Record filesystem, cache,
   sustained read/write bandwidth, CPU, cgroup limits and sync/failure assumptions.
   Keep copies separate from the only good copy of the source.
3. Declare the workload and pass thresholds before running it: useful ingest rate,
   read/write p99, foreground memory and I/O caps, allowed time to become writable
   after a crash, and backup/restore windows. Test both ordinary and skewed or
   version-heavy regimes under mixed traffic; retain refused and censored runs.
4. For the local control compare `Scan` and `AllocatorSnapshot` with equal
   ACK and validation guarantees. For every architecture measure cold open,
   sustained mixed work, background work, recovery, lost-ACK retry, corrupt
   input and verified backup/restore. Reject weaker ACKs, stale-current
   substitution, unbounded debt or presenting resume as full verification.

Until placement, source authorization and thresholds are supplied, these are
qualification inputs, not selected SLOs. The local screen cannot set them.
