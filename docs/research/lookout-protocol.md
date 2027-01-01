# Lookout: revisit live audit placement on a shared host

Labs `67abab0e`. One [Breakwater](breakwater-replay.md) 100 GB
logical Scan history and the [Crosswind](crosswind-protocol.md)
one-owner Linux limits. Two Labs build jobs, one test thread per
arm, 1 TB available initially, 450 GB trial cap, 512 GB reserve.
No concurrent builds, other experiments, host changes, inspection
of other processes or access to representative data or a service.

## Admission

The separate lane [caught up in A03](../studies/audit-003.md)
but did not consistently improve tails. In [A04](../studies/audit-004.md)
seven inline controls missed the verification bounds. A faster
answer with less verification cannot win. Crosswind can now price
host activity alongside exact source and copy intervals; increase
the live window fourfold over A04 and use the protected workload,
not the old small fixture or an unverified shortcut to a warm cursor.

All four Crosswind paced transfers saw source stalls during the
receiver's final data sync. The shared test receiver now also calls
`sync_data` every 64 MiB, retaining the final `sync_all`, manifest,
inspection and atomic publication. At 26,844,598,272 B that is 400
additional calls; a 52 s copy leaves about 20 ms per call before
60 s, not a promise they will fit. A 0.30–1.92 s final sync divided
evenly would be 0.75–4.8 ms per call. Count and time the actual calls.
This common fixture changes the dependency for both placements.
It does **not** compare sync policies or bound unrelated system work.

## Frozen comparison

* Restore a fresh writer from the same previously protected base in
  every arm. Attach exactly one real `AuditReader`. For Separate
  use the engine `AuditLane`; for Inline drive that lease on the
  foreground owner. No second audit reader, simulated page or stored
  starting cursor. From position zero, verify the first 24,936
  transactions (99,744,000,000 logical B) on each writer, recording
  setup work separately. Verify the remaining 64 (256 MB) from the
  first due instant. Keep one audit lifetime through all live work.
  At an illustrative 500 MB/s, the initial debt needs about 0.51 s
  against a 2 s age limit; 32 MiB per call is about 67 ms, below
  the 128 ms stall budget but not negligible for the writer.
* Same maximum 32 rows, 32 MiB and 256 examined, minimum 8 ms
  between starts. Publish every new business cut immediately after
  its checked group reply. Coalesce to the newest published target.
  Inline runs an eligible page before the next group if the page
  is due earlier. Do not give inline an invented periodic sleep or
  wait for a future page when a group is already due.
* Use Basin Pair and the paced copy for all eight cells: 4,096
  operations 16 ms apart, 2,560 selected publications, 4,094 folds
  and two intentionally pending, replacement at a 2,048-fold split.
  Preserve exact original offers, retries, ACKs, selection and recovery.
  Arm order: **Inline off, Separate off, Separate on, Inline on,
  Inline on, Separate on, Separate off, Inline off**. No injected
  load is not an idle-host claim. Apply the [standing rule](../shared-host.md).
* Use Crosswind's 50 ms observer and 256 KiB/8 ms competing process.
  Before starting **each** cell, observe until the first complete
  low-contention second or 30 s of samples, whichever comes first.
  Record the wait and retain the run either way. Use Crosswind's
  actual entry thresholds, complete-counter and 250 ms maximum-gap
  checks. Require 4,096 credited syncs and at least 256 in each
  8.192 s bin when on, none when off. Do not retry a noisy cell.
* Record individual audit pages and successful credit times against
  the first offer, and commit-release times for the live cuts.
  Reconstruct exact peak lag and oldest outstanding age through
  65.536 s from the events, not only occasional snapshots. A seed
  transaction ages from zero, a new one from its protected reply.
  Only completed pages count. Record the live and total target gaps
  at the fixed deadline; unissued work cannot shrink the latter.
  Drain to the actual final head and verify counts and payloads,
  but never credit late work. Charge inline page time separately
  and in foreground occupancy, excluding initial preparation.

## Falsifier

Predict at least 20% lower scheduled-to-reply p99 for Separate in
each matched pair, with no more final debt than Inline. Require both
sides' end debt at most eight transactions, peak lag at most seed
debt plus 128, and oldest age at most 2,000 ms. Preserve incomplete
and invalid comparisons. A placement claim needs all four matched
pairs with verified equal work, valid host evidence, low entry,
original end counts and admissible audit results. An operating claim
additionally requires at most eight callers, active service including
inline pages at most 58.9824 s, 3 GiB submitted by 8.192 s, verified
copy by 60 s and switch before 65.520 s with a later reply. No
claim about AllocatorSnapshot, dedicated devices or deployment.

First run both-profile small correctness, accounting and failure
controls. Stop on integrity failure, broken admission, missed or
invented coverage, uncharged work or a ninth unresolved protected
change. Keep timing misses. Reconcile each recovered source after
writer and first-index deletion. Retire only verified restore copies
except arm **2**. Independently check all ledgers and regenerate
every event of that Separate/on restore even if slow. Emit structural
`QOREDB_LOOKOUT` in both profiles and `QOREDB_LOOKOUT_SCALE` after
the release audit with `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Do not pin variable timings as proof.
