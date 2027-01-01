# Convoy: range-resolved guarded publication on one protected history

Labs `11c81042`, one trusted Linux owner, test-only, generated data.
[Shared-host rules](../shared-host.md), [Outrigger](outrigger-protocol.md)
scratch, durability, observer and receiver limits apply. No change to
the service, field inputs, installation, operating limits or P001.
Two build jobs total, one trial at a time, no other experiment or
build during measurements. Leave normal applications alone.

## What changes

[Interactive](interactive-012.md#did-faster-validation-change-end-to-end-cost)
did the reads serially. [Ordinary groups](../architecture.md#d018--share-publication-without-merging-application-transactions)
were unconditional. [Keel](keel.md) checked guarded reads in order.
Take range resolution from [FoundationDB](discovery-controls.md),
separate order from physical work as in [Scalog](publication-002.md),
and keep an actual freshness fence, not a timestamp guess. Split
the indexed reads over four logical key ranges in the **same**
ordinary store. Both arms use the same exact parent, route boundaries,
conflict reduction, group publication, checked restore and audit.
One runs those ranges inline; Four runs them concurrently. Count
dispatch, slowest participant, assembly and handoff. No assumed
distribution, clock service, independent media or quorum.

For each request, return its earliest failure on the parent and
the earliest predicate or implicit write check that each preceding
candidate write would invalidate. Visit these compact results in
submission order, ignoring effects of retries, failures and read-only
decisions. Keep the earliest **actual** reason. This is possible
because every new write is strictly later than every admitted base
and invalidates every matching guard in this language, even deletion.
Do not merge local yes/no answers ([Preorder](preorder.md)). Reject
bad bases, missing coverage, failed workers and excess speculative
read budgets without publication. Keep the same exclusive handle
from parent acquisition through durable publication. No message
reuse after a parent change. No caller observes tentative output.

Stage each new decision and its complete frame, indexes and request
binding under one durable Store commit. Preserve each business cut.
Capture the whole group before releasing any result. The separately
retained selection covers every outstanding change including consumer
state and non-writes. Only the final selected state may serve; a
partly folded archive is not a store. Use the same sealed prefix,
verified switch and last two unmerged decisions as in [Basin](basin.md).
Keep the eight-record cap, sync, rename, directory sync and readback.
No change to [Complete](domain-026.md), [striped votes](stripes.md)
or the post-choice force in [D076](choice-076.md).

## Admission and stop

The [busy interval](outrigger.md#why-the-caller-limit-still-failed)
in arm 2 needed 25.8% less service at fixed boundaries. Its whole
run spent 18.461 s on ordinary calls and 23.632 s on protection
in 42.288 s active. Moving from eight to five source commits and
five to four protections per block could remove **11.65 s (27.6%)**
at equal cost per call, zero additional work. At 80% fixed cost
that is only 22.0%. This is not an interval estimate or enough
to promise a pass. The change also moves the deadlines of groups:
the first four may use 80 ms after formation before a ninth caller,
and a sustained block has 115.2 ms of active budget with reserve.
Even the slowest prior Overlap averaged 92.3 ms per block. Measure
**every** queue, including formation, not just that average. Neither
arm inherits a ranking from the different old workload.

For four equal ranges the ideal saving is 75% of the read phase
only; even a 2x read gain needs a 20% phase share to save 10%
end-to-end. Test whether concurrent reads shorten median resolution
for independent groups in **each** matched pair, with overlapping
range work observed. Require at least 10% less total protected
service for those groups in each pair, no worse scheduled p99,
no lost useful commits and all Four operating gates before crediting
an end-to-end advantage. Report all shapes separately including
rejects, successful writes and logical bytes. Do not count conflicts
as ingestion. Fixed offers do not establish saturation throughput.
If even free resolution leaves a failed budget, stop tuning it.
This tests a dependency, not the [D077](protection-077.md) service.

## Fixed history and schedules

* One fresh [100 GB](breakwater-replay.md) base, four ranges split
  at `site/1024`, `site/2048`, `site/3072`. Each restored writer
  uses 512 blocks of eight offers at original 16 ms spacing.
  Releases within each block: **(1,2,3,4), 5, (6,7), 8**. No
  request starts before its due time. No client needs a reply from
  another member of its group.
* Zero-based block `b`, member `i=0..3`, slot `s=8b+i+1`.
  Requests `convoy/{s}` share one current base. `p=i` except
  hot uses `p=0`. Guard 0 is Range over 32 sites starting at
  `1024p + 1 + (32b mod 960)` (four historical keys per site),
  bounds `site/NNNN` with four decimal digits, end exclusive.
  Write keys `site/NNNN/x/{b}/{i}/{j}` for `j=0,1`, with NNNN
  the four-digit first site of p. Use Mooring's `put(key,s)`
  for both. Rotate by `b mod 4`:
  0 independent; 1 occasional; 2 cross (second key on `(p+1)%4`);
  3 hot (all share member 0's first key, add Head guard 1).
  In occasional blocks with `b mod 16 = 1`, member 1 targets
  member 0's first key, 2 checks Empty over member 1's second
  key, 3 over member 2's second key (guard 1, end = key + `~`).
  Expect accepted masks 15, 5 on those collisions, 15, 1
  respectively; unaffected occasional groups have 15. Hot conflicts
  must report Head, not the later implicit write. Member 2 must
  not see member 1's failed write.
* Keep Mooring 5 (poll), 6 (ACK), 7 (write `current` and lane),
  8 (read-only except the final pending poll). Expect **1,600**
  accepted cohort writes, 448 conflicts, 512 additional writes,
  final head 27,112, 104,224 events. Reconcile every retry,
  original pending token, feed and consumer after source loss.
* Release arms 0–7: **off One Four; on Four One; on One Four;
  off Four One**. Preselect 2 for independent full regeneration.
  Each has Separate live audit and paced Overlap receiver. Use
  [Crosswind](crosswind-protocol.md) 1 s low-entry thresholds,
  seek up to 30 s, 50 ms samples and 250 ms gap bound. Require
  valid counters and low entry, 4,096 completed competing synced
  overwrites in the window and ≥256 per eighth when on, zero off.
  Retain noisy, late and underdelivered arms, no pooling or reruns.
* Require 3 GiB submitted by 8.192 s, verified copy within 60 s,
  switch before 65.520 s with a later reply, 4,096 protected replies
  and 4,094 folds by 65.536 s. At most eight callers and eight
  outstanding archive records. Active service ≤58.9824 s; retain
  [Lookout](lookout-protocol.md) warm walk, live audit, drain,
  age ≤2 s, peak lag ≤192, end debt ≤8 and occupancy limits.
  Include scheduled tails, maximum busy-interval excess and the
  optimistic replay deleting just the resolution phase.

Before scale compare scalar semantics including all guards, stale
bases, retries and refusals; exercise missing evidence, interruption
before and after source commit, interrupted group selection and
both small restores. Stop on any integrity or recovery failure.
Keep protocol-bound `QOREDB_CONVOY` identical in both profiles and
`QOREDB_CONVOY_SCALE` for the independent release audit, with
`synthetic:true` and `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized` false. Keep raw
times separate. No claim about removing the single writer, multiple
hosts, sustained scale beyond this workload, power cuts or field use.
