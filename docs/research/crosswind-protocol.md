# Crosswind: a competing process during a protected backup

Labs `8bcaa3d3`. Follow the [standing host rule](../shared-host.md).
Do not change kernel settings, stop other processes, inspect unrelated
processes or use owner data. One Linux account, two Labs build jobs,
one test thread per arm, no unrelated builds or scheduled trials
while timing. One fresh [100 GB generated history](breakwater-replay.md),
1 TB free initially, 450 GB trial limit and 512 GB reserve. No live
installation, P001 change or field claim.

## Why

[L06](../studies/sync-load-006.md) found a repeatable local Scan
effect with an added writer and no audit, not a production rate.
[Basin](basin.md) found source calls of 321 and 2,526 ms near the end
of a copy. With an offer every 16 ms, 128 ms without a reply can
already put more than eight callers in flight. A cheaper selector
cannot absorb these waits. Before changing the design, test whether
the copy is necessary for a long source call, whether receiver
sync actually overlaps it and whether a controlled co-resident
writer changes the queue. The host is shared, not isolated.

## Frozen panel

* Use [Basin Pair](basin-protocol.md) unchanged: 4,096 offers,
  65.536 s, 2,560 publications, 4,094 scheduled folds, two protected
  records to recover and a split at 2,048. **P** copies at 512 MiB/s
  from the first offer. **D** defers only the bulk copy until after
  the foreground; it cannot pass a concurrent copy test. Keep every
  setup, clock, sync, readback, recovery and verification check.
* Run eight cells in order **D off, D on, P on, P off, P off,
  P on, D on, D off**. Off means no added work, not an idle machine.
  Keep an identical prepared 64 MiB scratch file and observer in both.
  On runs one additional real process issuing 256 KiB overwrites
  followed by `sync_data` on the same filesystem at most once per
  8 ms slot. No catch-up. Up to 8,192 offers or 2 GiB per on cell.
  This is a file-writer profile, not a CPU or memory stress test.
* Require receipts for completed syncs within the original window,
  not just attempted work. Require at least 4,096 completions and
  at least 256 in each of eight 8.192 s intervals; zero on off.
  Credit only confirmations observed by the parent before the
  deadline. Retain under-delivery and exclude that contrast.
* Collect approximately 50 ms aggregate samples with the same
  monotonic epoch as the caller. Include at least one second before
  the first offer, the whole offer interval and late foreground
  and transfer work. Include CPU use and pressure, writer runtime
  and run-queue delay, available memory, memory pressure, dirty and
  writeback state, I/O pressure and the scratch block device's
  queue and time counters. Withhold admission on missing coverage,
  a required counter reset or a sample gap above 250 ms. Keep
  individual source and group spans and receiver data sync and
  publication times. Intersect actual intervals, not nearest events.
* Classify **baseline entry** over the last second before offers:
  CPU utilization at most 20%, CPU some pressure at most 10%,
  memory some and I/O full pressure each at most 1%, scratch device
  busy at most 20%. Require valid coverage. A miss means ambient,
  not low contention. Never claim isolation during the run or
  attribute aggregate traffic to another application.
* After each source loss reconcile every exposed result, exact
  retry, feed, consumer and pending delivery. Keep the selected
  package and layer. Retire only checked generated restore copies
  other than arm **2** after reconciliation to stay within budget.
  Independently check all eight rows and regenerate every event on
  arm 2 even if slow. Refuse an incomplete matrix, lost coverage,
  silent shortening or ninth unmerged position. No retries for misses.

## Predictions and decision

Keep 3 GiB by 8.192 s, checked copy by 60 s and switch before
65.520 s with a later reply for P. Require original end counts,
at most eight callers, and at least 10% active service reserve.
Do not pool rows. Predict higher scheduled p99 and more source
calls of at least **100 ms** in at least three of the four
off/on pairs. Report the stricter **128 ms** source threshold,
overlap with the final data sync, and the largest pause in each
condition. Require all four contrasts with valid counters and
delivered load for a repeatability statement. Separate the
low-contention entry classification from an ambient comparison.
Long source calls on D disprove necessity, not contribution by P.
Neither association nor lack of it diagnoses earlier runs.

Use small deterministic controls and both profiles first. Emit
`QOREDB_CROSSWIND` in both and `QOREDB_CROSSWIND_SCALE` after
release audit. Include `protocol_sha256`, `synthetic:true` and
false `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized`. Keep varying measurements separate.
