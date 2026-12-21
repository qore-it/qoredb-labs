# Active product and investigation contract

**Authority:** the user's clarified intent, consolidated 2026-11-01;
whole-domain scope and scale clarified 2026-12-12; near-term
production releases for a few terabytes requested 2026-12-21.
This file is sufficient without the conversation. It fixes goals, not a winning
algorithm, runtime, library, hardware profile or measured capacity.

## One product, not nine independent benchmarks

QoreDB is to be the **indefinite source of truth for a whole domain**.
All nine goals below must hold together on that history. G01's capacity
requirement is **multiple petabytes** of retained representative logical
application payload in that domain. The [qualification profile](baseline-multipb.md)
interprets this as **at least 2 decimal PB**, not a ceiling, a fleet total
or a reason to stop growing. Neither 10 TB nor 1 PB qualifies this goal.

The [single-node release track](production-releases.md) has a different
decision: whether a specific ordinary build is fit for one bounded
deployment. Its provisional 3 TB target is configurable. It does not
change G01, weaken the guarantees promised for stored data, qualify the
multi-PB profile or automatically authorize deployment.

A domain has one consistent account of what committed, in what order,
on which branch and with which dependencies. Old labelled cuts, versions,
transaction outcomes and replay positions must survive changes of machine,
layout, index, schema and software generation. Growth cannot require an
authority reset, a new history per shard, or ageing out promised facts.
Indefinite authority is not permission to retain forbidden plaintext.
Preserve the [approved deletion and retention semantics](query-semantics.md#8-retention-erasure-and-security)
and record authorized exceptions without manufacturing absence or resurrection.

The intended use spans organisations with different transactional
workloads. Define the authoritative domain, isolation boundary and
transaction scope explicitly for each deployment. Neither a global order
across unrelated organisations nor permission to share their data,
labels or learned state is implied. Test portability across profiles; a
single organisation's result does not qualify the others.

## Nine goals

| ID | Required outcome |
|---|---|
| G01 | Multi-PB whole-domain event store with minimal routine **data** administration: automatic partitioning, indexing/reindexing, clustering, compaction, statistics and tier/layout adaptation as growth/workloads change |
| G02 | Massive useful ingestion bandwidth and throughput with low latency, including realistic transaction/event sizes and background work |
| G03 | Optional strong transactions suitable for OLTP replacement; research target **strict serializability**, interactive/data-dependent read/write and read-only transactions, point/range/absence/uniqueness conditions, atomic recovery and real-time precedence |
| G04 | Writable branches sharing retained history, consistent snapshots, private divergence and safe retention/reclamation |
| G05 | Indexed and temporal point reads with explicit source visibility and exact absence semantics |
| G06 | Indexed and temporal range reads with bounded incremental pagination and correct late-event/time handling |
| G07 | First-class full-text search with correct ranking/filtering/branch visibility and explicit freshness/coverage |
| G08 | Durable replay/live streaming for other products, stable identities/positions, backpressure, recovery and transaction-aware consumption |
| G09 | Minimise whole-system cost while meeting G01–G08; object storage where appropriate and autonomous ML-driven physical optimisation with automatic safe execution |

## Fixed boundaries

- Rust, **Linux only**. CPU ISA, kernel, filesystem/NIC/storage, privileges and
  placement remain explicit benchmark/deployment decisions. No Tokio, `async`,
  work-stealing, thread-per-core, existing runtime or dependency is mandatory.
- New algorithms, protocols, runtimes and ML/AI model families are
  eligible. Existing implementations do not define the design space.
  Target a specific constraint, state the attainable gain and compare
  against the strongest known alternative before specializing.
- Reject the premise that ordering/OLTP inherently implies poor ingestion. Compact
  batched total order, dependency order, fused commit/replication and speculation
  stay eligible. Physical serial execution does not follow from logical order.
- No SI substitution, missed predicates, stale-current result or weaker ACK to win
  a benchmark. Successful external exposure requires complete recoverable payload,
  decision, dependency closure and retry/outcome evidence for its declared profile.
- Internal speculation may be revocable; committed user results and emitted
  history are not. Snapshot closure and strict-current freshness are different.
- Request IDs/intent/expiry/outcomes must have server-verifiable semantics. The old
  lab's trusted tokens and in-memory abort horizon are **not** the product contract.
- Reads include read-only and dynamic footprints, not only predeclared/stored
  procedures. State/constraint changes and emitted events share one atomic outcome.
- Logical identity, versions and streaming positions survive physical movement.
  Index coverage gaps/corruption are not proof of absence. Event time, recorded
  time and source visibility are distinct; time ties/late events need definitions.
- G01 is not code upkeep or merely cluster operations. ML chooses/initiates useful
  physical changes; deterministic protocols enforce safety. Advisory-only/manual
  execution fails the autonomy target. Rules are automatic baselines/fallback.
- Users define data/query meaning, constraints, retention/security and budgets.
  Optimisation cannot rewrite business facts, drop correctness structures or waive
  branch pins, authority fences, eligibility/coverage or deletion policy.

## Parameters P00 must make explicit

SQL wire compatibility, precise native API/schema, transaction/branch/database
boundaries, branch merge/revision policy, historical/current query modes, default
ACK/failure profile, retry horizon, authorized retention exceptions, resource/SLO/cost bands and hardware
envelope, crash/Byzantine/threat model and transport/security profile are not
silently fixed by the historical prototypes. Choose documented
experimental assumptions; ask only for genuinely material ambiguity/approval.

The Mako paper's 3.66M TPC-C transactions/s is **source-published**, not our result,
a ceiling or an unconditional requirement. Define transaction shape, bytes, nodes,
durability and latency before comparing it. No paper's proof transfers to a hybrid.

## Evidence standard

Correctness precedes ranking. Small exhaustive checks and negative controls,
independent large-history checks, real I/O, complete fast/slow/recovery paths and
accurate offered/admitted/committed rates are required. Record unavailable counters
and unknown/timeout verdicts. No microbenchmark, local process model or emulated
RTT proves multi-host/AZ, power-loss, full SQL, production SLO or physical PB claims.
Whole-system cost includes data/index/identity/branch bytes, replication, requests,
compute/energy, transfer, rebuild/migration and telemetry/model costs.
