# Capstan: measure and change the durable reply path

Labs `ef2feeea`. One new [100 GB generated history](breakwater-replay.md),
one trusted owner and one writer. Reserve at least 1 TB free on
entry, up to 450 GB of scratch and at least 512 GB remaining. Share
two Labs build jobs with [Jetty](jetty-protocol.md); run the scale
arms one at a time without other planned load tests. No private input,
service, P001 change or activity on a real installation.

## Why this test

[Mooring](mooring.md) took 22.206 s to finish an 8.192 s schedule.
The last archive backlog was just two. Reaching the deadline requires
removing about 27.37 ms per operation on average from that observed
span. There is no evidence that changing only the folder could do
that. [Earlier attribution](../durable-phase-attribution.md) showed
how much two sequential publication steps can cost, but on another
writer. [Grouping](../journal-bundle.md) still left syncs per
decision. [Fused](../fused-publication.md) had a single lane and
full catalog rotation. Here the archive already applies incrementally.

Use the **same** ordinary operation, row capture, eight-operation
admission limit, separately retained freshness assumption and
independent archive worker. Instead of two write-sync-rename-directory
syncs in series, write to separate fixed body and selection files,
sync them concurrently, then require both exact readbacks before
reply. Grant no hardware independence or atomicity across files.
With four equal sync waits and ideal overlap, one wait could remain.
Even that could close the old gap only if the removed waits account
for at least 27.37 ms per operation. Measure rather than assume it.

## Checks before scale

* Nine distinct slots per file, indexed by ordinal. A write may not
  displace any unmerged record. Check store/base binding, ordinal,
  length, contents, previous tip and exact retained terminal selection.
  Keep Mooring's size bound. Prepay file creation and directory syncs.
* Reopen after multiple wraps, with a full backlog, and after partial
  or one-sided writes. Refuse missing, changed, truncated, mismatched
  and coherently stale required evidence even at an equal event head.
  An unpublished next attempt may not cost an earlier protected reply.
  Refuse a ninth pending effect before source mutation.
* Delete the generated source before recovery. Check the full suffix,
  retry identities, old client cuts, consumer checkpoint and pending
  token. Distinguish controlled tests from power loss. Stop on safety
  mismatch or an unpriced dependency.

## Matched scale panel

Use a single pre-service verified base; do not count its setup as
online enrollment. Re-open a fresh private restore per arm; never
serve two writable stores. Run ordinary source only, then Mooring
and slots, then slots and Mooring (AB/BA). The ordinary arm cannot
qualify for recovery. Each arm must include the same checked base
transfer. Keep the [same 512 offers at 16 ms](mooring-protocol.md),
including conflicts, nonwrites, consumer polls and ACKs. Preserve the
original due times. End the fold stream two records short deliberately.

Count issued, replied and applied in-window, late work, debt and
transfer overlap. Record scheduled and issued p99, ordinary operation,
capture, publication, sync and application times. Do not add overlapping
or nested intervals. Charge file creation, bytes and retirement. Check
each protected recovery against its own selected replies. Record
whether source loss happened during the actual transfer, not just
before recovery. Separately audit every event of a selected slots
restore against the generated source on disk, after primary loss.

Prediction: slots reduce the publication wait. A route through this
screen requires **both** slots runs to reply to all 512 by 8.192 s,
apply the 510 scheduled folds by then, exhibit more than eight
protected replies during transfer, and recover with at most eight
outstanding. Keep every miss even if duration improves. If the
ordinary arm misses, expose the lower control's own costs. No
inference of an installation SLO, device performance or 1 TB fit.

Emit one compact `QOREDB_CAPSTAN` line identical across small debug
and release controls; `QOREDB_CAPSTAN_SCALE` after the release audit.
Use `protocol_sha256`, `synthetic:true` and false `hardware_timing`,
`promotion`, `qualification_evidence` and `deployment_authorized`.
Keep timings, variable verdicts and physical sizes separate.
