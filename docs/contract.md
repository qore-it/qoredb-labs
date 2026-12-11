# Active product and investigation contract

**Authority:** the user's clarified intent, consolidated 2026-11-01.
This file is sufficient without the conversation. It fixes goals, not a winning
algorithm, runtime, library, hardware profile or measured capacity.

## Nine goals

| ID | Required outcome |
|---|---|
| G01 | PB-scale event store with minimal routine **data** administration: automatic partitioning, indexing/reindexing, clustering, compaction, statistics and tier/layout adaptation as growth/workloads change |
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
- From-scratch components and protocols are allowed. Library API/availability is
  not a limit on possible architecture. Reuse must not dictate the goal envelope.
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
ACK/failure profile, retry/retention horizon, resource/SLO/cost bands and hardware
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
