# Mooring: do not put the next full backup on the reply path

Labs `1f406e56`. Reuse [Breakwater's generator](breakwater-replay.md)
on a new, disposable history with 100,000,000,000 committed logical
payload bytes before measured activity. The 1 TB free-space entry
check, 450 GB scratch bound and 512 GB reserve still apply. One
large store, two Labs build jobs maximum, one test thread per arm.
[Watchpost](watchpost-protocol.md) runs a separate small correctness
study. No private data, user store, release change or operator command.

## Admission

[Lifeline](lifeline.md) blocked all four replies on its first base.
[Breakwater](breakwater.md) could accept only eight new frames
before the final pin and copied 241,400 other rows. Give the new
owner a verified base **before** service, as in the [protected
starting copy](live-010.md). Charge that bootstrap separately.
It does not solve initialization of a live installation.

The alternative stores actual changed rows in a separate recovery
archive. Do not open a second writable Store alongside the owner.
Use one writer, ordinary unpartitioned main with no text index,
fork, external placement or other mutator. Capture frame, request,
decision, entity, history, time, metadata and consumer changes at
the exact publication. Charge full row values, not just user bytes.
Protect each operation before reporting success. Check a separately
retained watermark, not the event head. Fold records into a private
indexed overlay with the applied boundary committed atomically.
Copying or applying that material is not free. Bound not-yet-folded
decisions by eight from the selected applied boundary. Stop admission
rather than letting a ninth in. Never turn an uncertain call into an
abort. Do not scan the original feed per reply.

## Frozen contrast

* Test loss of the source, missing, changed and out-of-order evidence,
  rollback to a prior complete selection, an interrupted fold, a
  stale client cut and a consumer checkpoint without a new event.
  Use the normal store as the answer oracle. Force full backlog and
  check the next admission, then resume. Use both build profiles on
  small fixtures before the scale run. Stop the large run on a safety
  mismatch. These probes cannot establish device or power-loss safety.
* On the release history, start a real transfer of the verified closed
  base to a fresh recovery path. During the transfer offer **512**
  operations at 16 ms intervals without changing a late due time.
  Use committed writes with multiple members, conflicts, read-only
  decisions and actual consumer offers/acknowledgements. Give the
  foreground no credit for post-window drain. Report work due,
  issued, replied and applied at the window, the backlog maximum,
  actual overlap, scheduled-to-reply and issue-to-reply tails,
  archive costs and calls completed only after the deadline.
* Require more than eight protected replies during transfer, all
  512 admitted and checked, at least two full fold boundaries during
  ongoing arrivals, no unresolved ninth decision, no missing reply
  effect and no delay hidden by moving the schedule. A persistent
  queue or missed deadline is a negative service result even with a
  correct restore. The local cadence is a probe, not an SLO.
* After deleting the generated primary, materialize the verified
  overlay and at most eight remaining decisions on the private copy.
  Compare the exact application outcomes, retries, consumer state,
  ordered feed and audit the entire restored history, including the
  initial generated transactions. Refuse publication on gaps. Report
  what still grows with activity, failed transitions and age.

Emit `QOREDB_MOORING` on both small profiles, and
`QOREDB_MOORING_SCALE` only after the large recovery check. Compact
JSON, `protocol_sha256`, `synthetic:true`, false `hardware_timing`,
`promotion`, `qualification_evidence`, `deployment_authorized`.
Separate variable local clocks, costs and identifiers from the
structural pins. Do not infer 1–10 TB behavior, independent media
or continuous availability from this test.
