# QoreDB Labs documentation index

QoreDB Labs develops the database engine, operator CLI, verification framework,
research methods and source registry. The separate production project, the
sibling checkout `../qoredb`, owns release builds, qualification, approval,
rollout and operational history.

**Start or resume in Labs.** Read the [campaign](campaign.md) for the
current question and [Choosing work](handoff.md#choosing-work) to decide
whether production also has an independent task. The [master roadmap](roadmap.md)
shows what works and what evidence is still missing.

## Getting oriented

- [Product contract](contract.md) — the nine goals, fixed boundaries and
  evidence standard.
- [Approved query semantics](query-semantics.md) — normative meaning of
  versions, reads, search, time, deletion and retention.
- [Workload and design map](domain-history.md) — the domain, design space and
  trust boundaries.
- [Scale model](scale-model.md) — what grows with history and what each commit
  or read must pay.
- [Architecture and decision record](architecture.md) — why the product and
  design decisions are shaped this way.
- [Architecture references](architecture-references.md) — compare ordering
  in Scalog, log replacement in Meta's Delos, streaming in Kafka, Northguard
  and Xinfra, and database designs with what Labs has actually tested.

## Building or using the product engine and CLI

- [Keel Rust API](keel-engine.md) — first integrated next-generation Labs
  engine, its separate storage format and [replay evidence](research/keel.md).
- [Weft](research/weft.md) — opt-in paired index storage, interruption
  checks, publication syncs and the extra capacity it requires.
- [Darn](research/darn.md) — partial index writes, full verification,
  interrupted repairs and the [bank write API](keel-engine.md#bank-write-policy).
- [One sale across four applications](session.md) — keep one connection
  across reads and writes using JSON lines; verify a conflict, restore
  and recover an unacknowledged warehouse delivery.
- [Runnable product examples](../README.md#try-the-database) — ingest, index,
  search, temporal range, guarded transactions, branches and subscriptions on
  one disposable store.
- [Run the server and Rust client](../README.md#run-the-server-and-rust-client)
  — local service, wire protocol and concurrent ingest.
- [Operator CLI](operator.md) — store creation, service, backups, external
  tiers, partition movement, compact frames, repair and recovery commands.
- [Server limits and wire protocol](server.md) — durability sharing, framing and
  client-visible limits.
- [Interactive Rust API](architecture.md#d013--guarded-transactions-on-the-ordinary-store)
  — guarded transactions and exact outcomes from the library.
- [Resumable import](import.md) and [backup](backup.md) — bounded import and
  portable backup formats.
- [Integrated local reference](reference.md) — one history exercised through
  transactions, forks, reads, search, replay, maintenance and restore.

## Verifying builds, regressions and claims

- [Check a build](../README.md#check-a-build) and
  [catch performance regressions](../README.md#catch-performance-regressions)
  — local regression runs against fresh stores and paired performance plans.
- [Verification record](verification.md) — the chronological record of measured
  results, limits and known gaps; start with the latest dated entries.
- [Goal framework](goal-framework.md) — roles, evidence vocabulary, architecture
  admission, refine-or-pivot rules and local dashboard workflow.
- [Matched storage traces](research/intervals-078.md) — replay a frozen
  workload against raw intervals, including failed work and shared device use.
- [Online text catch-up](research/backfill.md) — distinguish maintenance
  progress, queued arrivals and availability of exact ranked reads.
- [Live text handoff](research/handoff-live.md) — measure one final
  replacement analysis under the writer lock against the existing worker.
- [Exact holdout verifier](replay-verifier.md) and
  [retrieval pilot](retrieval-pilot.md) — independent replay and reusable
  research-loop checks.
- [Performance plan and report format](performance.md) — gated comparisons and
  missing-evidence rules.
- [Multi-PB qualification profile](baseline-multipb.md) — scope, continuity and
  admission requirements for a real qualification run.
- [Import rehearsal](import-rehearsal.md), [source preflight](source-preflight.md)
  and [storage policy](storage-policy.md) — bounded source checks and opt-in
  learned physical choices.
- The `*benchmark.md` guides beside this index document matched measurement
  procedures for maintenance, partitions, frames, packing, placement, coded
  tiers and repair.

## Researching designs and reviewing evidence

- [Seven parallel research tracks](research-tracks.md) — first tests, stopping
  conditions, ownership and integration across a shared budget.
- [Research memory](research-memory.md) — query past outcomes and active
  plans, check prior work and record new evidence without relabelling it.
- [Campaign](campaign.md) — the current decision, admissions, pivots and
  unresolved evidence.
- [Architecture frontier](research/architecture-frontier.md) — competing
  designs, recent work and missing evidence across the whole system.
- [Convergence review](research/convergence-062.md) and
  [finite price comparison](research/finite-063.md) — why no tested design fits
  the shared link through growth.
- [Design distinctions](research/distinctions.md) — the search vocabulary used
  to compare architectures.

## Historical evidence

- [Verification record](verification.md) — chronological measured evidence,
  limits and superseded trials; read the dated entries and scope before reusing
  a result.
- [Measured development studies](studies/recovery-001.md) — R01, P02, A03 and
  later calibrated studies in the `studies/` directory.
- [Earlier experiment summaries](../README.md#architecture-and-research) — deep
  history retained in the README.
- The `research/` directory holds study reports, protocols, replays, models,
  receipts and source lists; old studies are provenance, not current admission.

## Handing off to production

QoreDB Labs registers tested source revisions; it does not publish release
builds. The sibling production project at `../qoredb` owns its own artifacts,
approvals and per-installation history.

- [Working with the production project](handoff.md) — project boundary, paired
  workflow and cross-project change checks.
- [Source registry and production feedback](source-registry.md) — pinned
  entries, verification, journals, exact production transitions and feedback
  actions.
- [Single-node release process](production-releases.md) — reference workflow for
  a production candidate on one Linux node.
- [Registered source P001](../registry/00000001.json) — the first pinned commit
  and inventory.
- Production review materials: [review evidence](releases/REVIEW.md),
  [release candidate](releases/CANDIDATE.md) and
  [field evidence](releases/evidence.md).

At startup and before handoff, run the paired change check from the
`qoredb-labs` root in Nushell or Bash:

```sh
cargo peers
```

This check keeps both projects informed; it does not start work in
production. If the production checkout is absent, report that limitation
and continue independent Labs work without claiming the pair is current.
