# Stillwater: can an ordinary store keep writing while its backup is copied?

Labs `3e115644`, ordinary single trusted Linux owner, generated
standalone main history only. This is an experiment, not a backup
command, permission to access a real store or a changed release plan.
Use **one** debug and one release test lane shared with
[Towline](towline-protocol.md), at most two Cargo build workers
in total, one test thread per experiment, tiny disposable fixtures
(under 256 MiB of test data combined). Never time competing runs.

## Distinguishing observation

The [normal copy](../backup.md#locking-and-source-safety) requires
the writer to be closed for the whole copy. Do not bypass that
lock or copy a live file. Use the existing owner's read transaction
instead, extending [D017](../architecture.md#d017--one-publication-owner-and-concurrent-snapshot-readers)
across **all** tables of an admitted schema. A new read per table,
even at the same business head, is not the same claim.

Predict a writer can finish new commits after some old data has
been copied and before the rest is read. All recovered state must
match the earlier cut. The source must remain open for writes.
This can remove the mandatory stop, not the cost of a full copy.
The long read delays page reuse; compare with the [short audit
leases](../studies/audit-003.md) and [path-specific leases](path-lease.md).
Report observed file sizes, copied rows, destination batch limits
and extra passes. No projected latency or claim of bounded space
for a stalled copy.

## Controls and stop rule

* Prove the old backup refuses a live writer. Copy from a single
  redb snapshot into fresh private staging, never the original path.
  Bound rows per destination commit. Reject unrecognized tables,
  nonlocal or unsupported layouts rather than silently omitting data.
* Include guarded successes, nonwrites, event time, indexed text and
  a pending consumer. Keep a pre-copy logical inventory. Require
  both durable writer progress and a consumer advance during the copy.
  Show why business head alone cannot detect a changed checkpoint.
* Publish only from the closed staging copy using existing backup,
  verify and fresh restore. Check identity, counters, whole feed,
  outcomes and retries, temporal and ranked answers, and redelivery
  of the old token. Confirm the source has advanced independently.
  Exercise both recovery modes, aborted copy, unsupported input,
  package limit and damaged package. Leave no selected partial copy.
* Stop on mixed cuts, uncertain publication presented as success,
  missing state, a source lock change or an unpriced required
  dependency. Measure correctness only; there is no guarantee of
  freshness after the cut, crash-safe activation or bounded tails.
  Capture of later decisions is a separate question, not free work.

Emit one stable `QOREDB_STILLWATER` JSON line per profile with
`protocol_sha256`, `synthetic:true` and false `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`.
Exclude random identities, sizes and tokens from this pin.
