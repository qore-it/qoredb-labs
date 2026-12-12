# Query semantics — approved interpretation (2026-11-19)

**Status:** normative interpretation of goals G01–G09 in the original `CONTRACT.md`
(now [contract.md](contract.md)), approved by the owner on 2026-11-19.
The original record is retained by Prototype 1 in
`evidence/receipts/semantics/20261119-r01/DECISION.md`. The later multi-PB
clarification changes the capacity requirement, not these semantics.
This document fixes meaning, not engine, index, policy or performance acceptance.

## 1. Identity and versions

- A logical entity (message) has a stable opaque `entityId`; an existing opaque message key
  may serve as it. It names the logical thing across time and needs no new key format here.
- Each version of an entity has a stable, immutable `versionId`, distinct from the `entityId`
  and from transaction, commit, feed-position and physical-location IDs. Identity does not
  change with physical movement.
- Per-entity version numbering (v1, v2, …) and API encoding are **not chosen here**.
- A committed mutation that changes an entity appends a version. Aborted and read-only
  transactions create no entity versions. All versions and index/feed consequences of one
  transaction become visible atomically; no reader sees half a transaction.
- Existing serialized formats and ID values do not change automatically; any change needs
  its own explicit profile.

## 2. Read context and version selectors

- Visibility is a labelled read context: branch, snapshot/source coverage cut, and the
  applicable authorization/retention policy. Point, range, temporal and full-text reads share
  that context.
- Selectors are `latest`, `oldest`, `exact(versionId)`, `all` and `asOf`, applied consistently
  to point, range, temporal and FTS reads; **default is `latest` over visible logical state**
  — the current live view.
- `exact` returns that version or an explicit absence; it never falls back to a predecessor.
- `all` returns retained visible versions in bounded incremental pages, stable for a pinned
  context.
- `oldest` returns the oldest *retained* version: a retention/truncation boundary, not a claim
  of original creation.
- Every result carries the selected version identity and its read context (branch/cut,
  selector, coverage/retention markers where applicable).
- `latest` is chosen among visible versions *including* delete markers. It must not skip a
  deleted latest version to resurrect an older live one (no latest-non-deleted fallback).

## 3. Selection precedes content matching

- The version set is selected **before** payload, filter or text predicates are evaluated.
- Entity with v1 `red`, v2 `blue`: a default current search for `red` returns **no hit**,
  because the latest version is blue; an `all`/history search for `red` returns v1. Matching
  v1's text and then reporting it in the current view is incorrect.
- Payload predicates apply to the selected version only. Absence is explicit: never-existed,
  out-of-coverage, not-retained, deleted and unauthorized are distinct where policy permits
  disclosure (§6); no fabricated absence.

## 4. Full-text search

- The version view is explicit: default current/latest; `all`/history enumerates versions. The
  ranking corpus is exactly the selected version set; entity collapse (at most one hit per
  entity in a latest view) follows from the view, not from post-filtering a mixed corpus.
- A hit identifies the **matched version**: a current hit's content is that version's content,
  and a history hit is the matched historical version, never current content with an old
  score.
- Ranking and filters stay inside the same branch/cut coverage, and incomplete or truncated
  coverage is stated with the answer. Branch visibility comes from the labelled view, not from
  filtering afterwards.

## 5. Time

- Effective event time (when the fact happened) and as-known/recorded time (when the system
  durably learned or committed it) are distinct axes; `asOf(T)` states which axis it uses.
- `stateAt(T)` (the version whose effective interval covers T) and `changesIn(T1,T2)` (the
  versions committed or effective in the interval) are distinct queries, not one query with
  different filters.
- Late events and ties follow a declared per-dataset/query-family profile, never a silent mix
  of axes. A profile default must still honour §§2–4.

## 6. Deletion

- Deleting an existing entity appends a durable **DELETED version** as a normal committed
  mutation, recording entity ID, its own version ID, predecessor (content) version ID, the
  deleting transaction, commit/effective time and provenance; actor and reason where the
  dataset's audit policy records them.
- The deletion **fact** is distinct from payload **retention**: deleting neither requires nor
  forbids retaining the predecessor payload, and the deletion version may reference the
  predecessor without duplicating its content.
- Ordinary current point read of a deleted entity reports `Deleted`, distinct from
  `NeverExisted`, `CoverageGap`, `NotRetained` and `Unauthorized`. Ordinary ranges and searches
  omit deleted entities by default.
- An explicit deleted-message view returns deletion metadata plus the last content **if it is
  retained and the reader is authorized**, separately identifying the deletion version and the
  content version. Retained content is never presented as the live value.
- Orthogonal facts: deletion records exist; an entity's latest version is a delete; a permanent
  purge/redaction occurred. Any combination is representable.
- `all`/history includes deletion markers unless an explicit filter excludes them.
- `Some(empty)` is not a deletion; an empty payload and a deletion are different states.

## 7. Worked example (normative)

Entity E: v1 `red` live, v2 `blue` live, v3 DELETED with predecessor v2.

- current point: `Deleted`, recording deletion v3 and content v2; default current search
  `red`: no hit; current search `blue`: no hit.
- deleted-message content view: `blue`, labelled deletion v3 / content v2.
- history (`all`) search `red`: v1. Deletion markers appear in the history view.
- restore: appends v4 as a new live version with provenance and predecessor v3; v3 remains a
  deletion record and its anti-resurrection fence stays until policy allows removal.
- purge/redaction: a separate explicit, authorized, auditable operation, not an ordinary
  delete (§8).

## 8. Retention, erasure and security

- Retention and security policy are per dataset and declared. This document invents no TTL, no
  erasure SLA and no infinite plaintext retention.
- Unavailability must not become fabricated absence: missing, purged, unauthorized and
  out-of-coverage are distinguished where policy permits disclosure; otherwise the answer is
  unavailable-by-policy, not "does not exist".
- Ordinary delete is **branch-scoped** in the labelled branch's visible history. Global
  erasure is an explicit stronger operation declaring its scope across affected versions,
  indexes, caches, copies and backups; it also states that already-delivered copies cannot be
  recalled.
- Anti-resurrection fences/tombstones are kept until replay/retention policy allows removal;
  they are not dropped merely because the current message is absent, and replaying an older
  commit must not silently resurrect a deleted entity.
- An entity ID is not reused for unrelated content without an explicit, recorded incarnation
  decision; implicit reuse is forbidden.

## 9. Goal refinements (interpretation, not edits to the goal table)

- **G03** — constraint and uniqueness conditions state their scope explicitly: logical entity,
  version, current state or history. A repeated write is not an unconditional conflict; the
  applicable absence/uniqueness scope decides.
- **G04** — branches share retained history, diverge privately and read labelled snapshots;
  deletion and retention follow §6–§8, so branch history stays reconstructible.
- **G05** — point reads expose source visibility, exact absence and §6 deletion states.
- **G06** — range reads use §2 selectors with bounded incremental pagination and §5 time rules,
  including late events and ties.
- **G07** — FTS keeps §4 ranking/filtering/branch visibility, matched-version hits and explicit
  freshness/coverage.
- **G08** — updates and deletes carry stable entity and version IDs; feeds group records by
  transaction so a consumer can reconstruct committed outcomes.
- **G01/G09** — retained versions and versioned indexes count in declared retention policy and
  whole-system cost; G01 autonomy may not drop promised business history.
- Historical MVCC garbage collection is not a licence to purge promised business history; it
  reclaims only versions a declared profile makes unnecessary.
- Old tests and receipts cover **only** their own declared profiles. None automatically
  qualifies this model; claims here require their own evidence.

## 10. Open implementation parameters

Explicit, not silent semantic waivers; none may weaken §§1–9:

- API wire encoding; `versionId` representation and width.
- Retention durations, purge/redaction schedules, and authorization granularity, including
  which deletion metadata/reason is disclosed and to whom.
- Delete-of-nonexistent behaviour and idempotency of repeated delete operations.
- Performance bounds: page sizes, index maintenance and `asOf` latency budgets.
- Not chosen here: SQL surface, runtime/storage engine, server/hardware envelope,
  merge/revision policy, or production SLO.

## 11. Claim limits

No engine or policy coverage is accepted here. No prototype's serving or measurement
receipt is transferred by copying the requirements. The original record had a historical
Prototype 1 FTS caveat; current product capability is separate from this document.
