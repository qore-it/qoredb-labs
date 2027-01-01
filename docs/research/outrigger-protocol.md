# Outrigger: one outstanding flush on the checked receiver

Labs `35feb850`. One trusted Linux owner, no service or field
data. Only private generated scratch. At least 1 TB free at entry,
450 GB sampled trial cap and 512 GB reserve. Two Labs build jobs,
one test thread per arm. No unrelated jobs on the timing host;
do not stop normal applications or change host settings.

## Admission

[Lookout](lookout.md) spent 8.24–14.44 s in serial interim syncs.
With other elapsed work fixed that leaves 4.41–7.41 s of a 60 s
deadline for the same 400 calls. The slowest copy needs to remove
10.02 s of waits, about 69% of its periodic cost. At 512 MiB/s
the next 64 MiB takes at least about 125 ms. Even the slowest
individual sync in that panel took 123.62 ms. In the ideal case
each except the last can overlap the following interval. This is
an opportunity, not a predicted saving: concurrent writes can
also block inside the filesystem. [Crosswind](crosswind.md)
observed long source calls during finalization and elsewhere.

Keep the same protected writer, [Basin pairs](basin-protocol.md),
separate audit and verified two-layer replacement. Only the
receiver schedule changes. The unchanged Store commits and selector
still have to meet the original budgets on a shared machine.

## Fixtures and controls

* **Deferred**: defer bulk transfer until after arrivals and the
  foreground drain. Use the original unpaced checked restore;
  this diagnostic cannot earn a concurrent pass.
* **End**: overlap a 512 MiB/s paced checked copy with arrivals,
  no periodic sync. **Serial**: same copy with synchronous
  `sync_data` at every 64 MiB. **Overlap**: same bytes and cadence
  with a single worker on a duplicate of the staging descriptor.
  Submit a sync after each complete 64 MiB. Before going beyond
  the next boundary, require the previous result. Only bytes at
  or below the submitted boundary can receive credit. Limit the
  submitted but unconfirmed span to 128 MiB. Do not rely on a
  concurrent sync covering later writes.
* Finish and join all pending work before final file `sync_all`.
  Keep checksum, inspection, staged publication, directory sync
  and manifest on the clock. Failure must prevent publication.
  Check short reads, boundary multiples, small and partial tails,
  real overlap and backpressure with deterministic barriers, worker
  failure, copy failure and cleanup before scale. Check timing and
  coverage evidence independently, including corrupt and missing
  records. Record individual write completions, sync intervals,
  time waiting for results and bytes outstanding. Do not add
  concurrent intervals to service time.
* One new [100 GB logical history](breakwater-replay.md). Four
  blocks, each on fresh restorations from the same protected base:
  **off D E O S; on S O E D; on D E O S; off S O E D**, where
  D = Deferred, E = End, O = Overlap, S = Serial. This reverses
  order within each host condition. Preselect **arm 5** (zero-based,
  first loaded Overlap) for the full independent regenerated walk.
  Retain the immutable receiving packages for E/O/S. For space,
  only after reconciliation retire the working restores except 5
  and the redundant Deferred replacement payloads. Keep all
  manifests, ledgers and checked layer bindings until final audit.
* Same [shared-host rule](../shared-host.md) as Lookout: observe
  up to 30 s for low entry and retain every run. Use Crosswind's
  entry thresholds, 50 ms samples and 250 ms gap limit. On adds
  the same 256 KiB/8 ms synced writer. Require 4,096 completions
  and at least 256 in each 8.192 s bin, zero in off. Missing
  counters, uncontrolled starts or insufficient work withhold
  a matched claim. No pooling or retrying unfavorable runs.

## Falsifier

Predict Overlap completes before Serial in all four blocks and
finishes within 60 s each time, keeping the 128 MiB ceiling and
showing actual later writes during sync. Compare final data-sync
duration and stalls with End. Do not claim an improvement without
all host conditions. Require the original 3 GiB by 8.192 s and a
switch before 65.520 s with a later protected reply. Keep all 4,096
offers at 16 ms spacing, 4,094 scheduled folds by 65.536 s, the
eight-caller limit and 58.9824 s active-service budget. Keep
[Lookout's](lookout-protocol.md) full prefix verification and live
audit limits: end debt at most eight including late arrivals,
peak lag at most 192 and oldest age at most two seconds. No
operating win unless all four Overlap arms also pass these gates.

Stop on uncharged work, missing coverage evidence, integrity
failure, a ninth unresolved protected decision or any recovery
mismatch. Keep deadline misses. Require original retries, outcomes,
consumer status, pending delivery and feed after writer loss.
Pin `QOREDB_OUTRIGGER` in both profiles and `QOREDB_OUTRIGGER_SCALE`
after release audit with `protocol_sha256`, `synthetic:true`,
and false `hardware_timing`, `promotion`, `qualification_evidence`,
`deployment_authorized`. Keep timings separate. No change to
production or proof of independent device survival.
