# The 10 TB product baseline

The first product capacity floor is **at least
10,000,000,000,000 logical bytes of retained, representative application payload**, not
a 5 TB proxy, a sparse file of that size, allocated index space, or an extrapolated rate.
No representative export is available. Generated test data can narrow scaling risks
without claiming that floor. Before qualifying a real dataset, measure its exact
retained bytes and semantics; qualify the larger amount if it exceeds 10 TB.
Petabyte scale and the nine original goals remain requirements.

The [campaign](campaign.md) records the current decision and the smallest run
that can advance it. Use the [scale model](scale-model.md) for planning; this page
defines full qualification, not the pilot.

## What “working well” must cover

- Import/replay a read-only source copy or a representative, approved trace. Specify
  source format, event sizes, transaction shape, key skew, history depth, late events,
  deletions, retention and retry IDs. Count accepted durable work separately from
  attempted, refused, repeated and unacknowledged work.
- Serve current/historical point reads, paginated ranges and transaction replay under
  sustained ingest **and real background work**. Declare freshness/coverage and the
  durability and integrity profile before comparison. Report latency distributions and
  useful throughput, not just setup success or a short warm microbenchmark.
- Exercise healthy open, unclean recovery, lost-ACK retry, corrupt input and verified
  backup/restore. Report coldness and exactly what was checked; fast serving isn't
  verification of unread bytes. Set separate readiness, recovery and audit bounds.
- Cap and observe memory, maintenance backlog, temporary space and I/O. For
  audit debt, record count, oldest unverified age, and gaps in observation;
  ending fully caught up isn't enough on its own. Charge data, indexes, retry
  state, copies, compaction and rebuild costs; don't equate logical bytes with
  allocated or device bytes. A full sequential scan at 1 GB/s alone is about
  2 h 47 min at the floor.

## Qualification boundary

The initial comparison profile is a single Linux host, one writable engine and a
filesystem honoring sync. Other failure classes, including actual power loss and
replica/AZ loss, need their own runs. The first store uses a transactional on-disk
index rather than materializing all retained history or retry IDs in application
memory. The storage substrate and layout are candidates, not prequalified choices.

The real data location, permission to read it, hardware/placement, space for verified
copies, sustained load, and acceptable latency/recovery/cost limits have not been
established. Use disposable data for development. Do not point a synthetic runner at
the owner's data, touch old prototype authorities, treat generated data as representative
without review, or mark the 10 TB baseline qualified from a smaller run.

## Admit a real qualification run

1. Pin an authorized read-only source manifest and an import mapping. Declare how
   opaque IDs, deleted state, transactions, event time and oversized or malformed
   records are represented. Give each request a stable identity across interrupted
   imports. Reconcile **retained** payload bytes and record counts against an
   independent source inventory; a larger input file does not prove retention.
   For a normalized NDJSON import, [source preflight](source-preflight.md) gives an
   exact input digest and transaction-shape counts without opening a database.
   Use its payload count for planning only: duplicates and state-dependent
   refusals still need reconciliation against the imported, audited history.
   Preserve the selected file order and per-chunk identity in an [import
   manifest](import-plan.md). A completed, verified chunk should not have to be
   opened again just to resume a later chunk.
   Start with the bounded [import rehearsal](import-rehearsal.md), not the
   full source.
2. Name the writable volume and separately budget the store, allocator/maintenance
   peaks, restore destination and verified backup. Record filesystem, cache,
   sustained read/write bandwidth, CPU, cgroup limits and sync/failure assumptions.
   Keep copies separate from the only good copy of the source.
3. Declare the workload and pass thresholds before running it: useful ingest rate,
   read/write p99, foreground memory and I/O caps, allowed time to become writable
   after a crash, and backup/restore windows. Test both ordinary and skewed or
   version-heavy regimes under mixed traffic; retain refused and censored runs.
4. Compare the `Scan` and `AllocatorSnapshot` modes with equal ACK and validation
   guarantees. If saving allocator state breaks the ingest envelope or full repair
   breaks recovery time, that is a reason to test a segmented authority, not to
   weaken ACKs or call resume full verification. Reject an implementation that
   improves latency by deferring unbounded maintenance work.

Until placement, source authorization and thresholds are supplied, these are
qualification inputs, not selected SLOs. The local screen cannot set them.
