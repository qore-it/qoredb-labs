# Breakwater: remove the immutable prefix from the final snapshot

Labs `0eeeb0fe`, ordinary standalone main only. [Stillwater](stillwater.md)
holds one redb read transaction for all tables. [D020](../architecture.md#d020--move-a-consecutive-prefix-into-immutable-local-ranges)
can replace a frame with a different route: exclude such layouts,
external stores, forks, second writers and data outside the generated
fixture. Use [Lifeline](lifeline-protocol.md)'s shared job budget.
This is not an operator command or a test of production data.

## Hypothesis

Prestage sealed transaction **rows** from the original unpartitioned
frames table using short read snapshots, not a raw file copy. A
later coherent catalog can name the same bytes if the same owner
only appends and the earlier prefix remains immutable. Verify exact
contiguous keys and bytes per chunk before releasing it. Charge
both the old-row reads and staged verification. Stop at layout
changes or integrity loss; package only complete images.

Unlike the [generation frontier](renewal-003.md), this does not track
completed releases. Unlike [short audit leases](../studies/audit-003.md),
it constructs a recoverable store. One final snapshot still pays
for **all** mutable tables and every frame after the prestaged
watermark. With `N` initial frames, batch `b` and `d` new frames,
predict the longest single source snapshot covers no more than
`max(b, d)` frame rows rather than `N+d`, **not** a fixed bound on
total snapshot time or retained pages. Price the remaining history
and request indexes. Reject on mixed coverage or loss of retry,
subscription, cut, audit or verification evidence.

## Scale and comparison

* Release only: genuinely commit 25,000 ordinary four-event requests
  with 1,000,000 ASCII payload bytes per event, unique deterministic
  content and repeated keys, default compression and durability.
  Mix one high-entropy field with three structured repetitive fields
  per request. Use one history, exactly **100,000,000,000 retained
  logical bytes** before growth. No extrapolation from smaller runs.
  Record actual frame and file sizes; do not count compression,
  replicas or copies as additional logical bytes. No text workload
  or representative, production or throughput claim.
* Use a private fresh scratch directory only, at least 1 TB free at
  entry, stop before encroaching on 512 GB free. No more than 450 GB
  of generated files. Separate durable load checkpoints are allowed;
  do not count a partial load. Check the same identity, counter
  progression and prior boundary before extending the store. Retire
  only owned scratch after recording results.
* Keep the existing whole-snapshot reconstruction as the control at
  the same final cut. Move the writer between prefix reads and after
  the catalog pin. Verify the closed package and fresh restore. Check
  all restored transactions against the deterministic generator,
  history, retries, later live-only state, counts and ordering.
  Include a changed non-event result and consumer state. Track bytes,
  rows, largest pin in frame rows and staging batches separately.
* Small tests are **correctness only**, in both profiles. Challenge
  cancellation, wrong source or layout, missing or damaged staging,
  inconsistent tip and stale state. A short read is not permission
  to trust unchecked staged content. Name new failure windows, extra
  passes, repeated work and index growth. Stop on a failed check,
  resource bound or an unpublished/incomplete image. No claims for
  1–10 TB, device loss, hostile writes or a closed post-cut window.

Emit one `QOREDB_BREAKWATER` structural line in both profiles and a
distinct `QOREDB_BREAKWATER_SCALE` on the completed release screen.
Pin compact JSON with `protocol_sha256`, `synthetic:true`, false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Keep variable physical counts separate.
