# Serving 013 — share the physical transaction, not the logical position

Freeze before implementation. Generated data, one filesystem, trusted
peers. Preserve the [interactive](interactive-012.md) vote, individual
receipts, intermediate cuts, current policy and eight-position recovery
cap. No inference about independent media, power loss or PB throughput.

## Admission

The [model](../../tools/serving-model.nu) uses the 60 uninterrupted
four-client groups from 012: mean 57.009 ms. If `p` is the share
actually removable, a free stage needs `p ≥ 29.84%` to reach 40 ms.
Replacing four equal waits by one needs `p ≥ 39.78%`. Measure the
shared work; stored bytes do not determine elapsed time. A fourfold
improvement alone cannot reach the illustrative 32 µs exclusive
occupation budget for four 1,000 B decisions at 100 MB/s. These are
planning calculations, not matched measurements or a product SLA.

With three binary changes and an intervening abort, eight ordered
histories collapse to two last values. A fork after the first change
distinguishes two histories with the same final value. A coalescer
that stores only the last version is inadmissible.

## Comparison

All arms use the same Complete durable majority and Ordered validation,
same construction of branch changes, same grouped staging of immutable
fragments on the two routes, same eligibility and same amount of allowed
replay. Preserve every catalog mutation, request identity, selector,
group seal and version index entry.

- **Pipeline**: per-position durable catalog commits; pipeline owner
  writes with catalog preparation. Do not charge a separate owner
  round per position to this control.
- **Grouped**: pipeline the same stages, install the consecutive catalog
  transactions with one durable commit. Later positions in the run
  must observe earlier changes, including repeated keys and aborts.
- **Suffix**: serve the fully constructed, checked logical suffix on
  the durable base after majority learning. The authoritative commands
  are durable, not provisional. Move physical serving installation to
  a separately driven worker. Account for pending memory, lookups,
  independent installation, pressure and recovery. Do not overflow
  the replay budget or serve from an incomplete projection.

Prediction: grouping removes three catalog publications per four
positions, not three versions. The suffix can shorten a client's wait
only by moving work. Reject any shortened history, fabricated absence,
incorrect read, leaked private result, policy rollback, new outcome
on retry, early publication or missing decision. Compare total duty
including materialization, not just ACK time.

## Schedule and gates

One measured release run. Cross zero/eight cold decisions with hot
and spread keys and the three arms. Rotate Pipeline, Grouped, Suffix
left between blocks. Twelve cells. Use disposable local stores. Check
two writes to one key in a single run, a rejected predicate, an
effective-time tie and an older correction, all intermediate views,
an intermediate fork and current erasure. Verify pinned ranking,
history pagination and ordered replay before and after reopen.
Exercise a stalled installer and bounded admission; interrupt durable
installation and recover from the authoritative votes. Test the
shortest distinguishing history before drawing a cost conclusion.

Offer 16 four-attempt groups per cell at 125 ms intervals on an
independent clock. Include competing writes, an invalidated read and
a read-only result. Do not wait for a previous completion to generate
the next offer. Charge queueing, assembly, quorum close, subsequent
reads and any pressure. During the stream independently flush the
serving copies and catch a nonvoting learner up to each submitted cut.
Verify the replacement and extend the history with a donor offline.
No credit for finishing late work after traffic stops.

Screen the maximum healthy group close at 40 ms and scheduled-to-ACK
at 250 ms. Bound producer lateness at 20 ms. Require all 64 attempts
decided by two seconds, at least 20% unused time on the foreground
and maintenance workers separately, no more than one run of unconfirmed
maintenance at that boundary, final drain and switch within two
seconds and no expansion of the eight-position takeover cap. Record
failed screens as data, no rerolls. If a structural improvement leaves
the absolute gap open, change placement of authority rather than tune
batch size or train a scheduler.
