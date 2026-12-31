# Basin: put the outstanding changes inside the selection

Labs `51b5892f`. One trusted Linux owner and one previously protected
ordinary Scan store, not new enrollment or a service. Synthetic tests
only. No customer data, hardware changes, deployment or P001 change.
The failure branch and the measurement branch share two Labs build
jobs. One test thread, 256 MiB private small fixtures, one fresh
[100 GB logical base](breakwater-replay.md), 450 GB trial limit,
512 GB reserve and at least 1 TB initially free. No other planned
load tests or builds while measuring.

## Decision and admission

[Fairway](fairway.md) missed with the bulk copy deferred. Even
making selection free left its slower full-speed run short of 10%
service reserve. [Sharing a root](../group-publication.md) or
[a journal](../journal-bundle.md) kept the other barriers.
[Fused publication](../fused-publication.md) put payload and
witnesses in the same lane but did not retain an independent latest
value. Keep the ordinary source commit. Change what the separately
protected selection **contains**. Do not identify the latest reply
by scanning for the largest readable local record.

Carry a checked rolling suffix of all as-yet-unconfirmed row images
in the same file as the latest tip and replacement binding. One
temporary write, file sync, rename, directory sync and byte check
replaces both slot writes plus a selector. Copy old records forward
until the durable index has confirmed them. Count the additional
bytes and prior-selection reads. The file is outside the writer
and the archive; it still needs trusted freshness. The previous
selection must remain usable until the switch. Never fall back to
an older tip or treat a missing required record as already applied.

At Fairway arm 2 costs, retaining the ordinary work, capture and
residual while eliminating the pair leaves 26.544 s. If the larger
publication could cost the earlier 9.676 ms per selector, singles
would need 16.16 ms per operation; five publications per eight
offers would need 12.53 ms. The latter can afford up to 12.67 ms
per publication with 10% reserve. This sensitivity gives away the
extra bytes, queueing and transfer effects, not a tail prediction.
Test the safety dependency before paying for another large run.

## Safety branch

On small generated stores first use the actual publisher and
process exits on either side of a paired change. Include a write
and a nonwrite, an ACK and a pending token, more than one full
window of turnover, and an interrupted publication with earlier
unapplied rows. Observe the boundary before rename, after rename,
after sync/readback before reply and after reply. Require old or
new complete selection according to the actual namespace change;
neither half of a pair may be selected alone. Observe the exposed
reply prefix separately. Remove the generated primary. Check exact
outcomes before retry, identical feed and checkpoint or delivery
token, including when a reply is lost. A visible rename is not a
power-loss proof. Refuse a damaged, missing, disconnected or stale
window, concurrent publisher, wrong generation anchor and ninth
unresolved position. Do not claim to detect rollback of the
trusted path together with all other state.

Exercise both replacement readiness orders, recovery across the
archive split, no selection on failed publication, and arbitrary
fold progress including partial groups. Emit deterministic compact
`QOREDB_BASIN` and `QOREDB_BASIN_EXIT` JSON in both profiles.
Stop before scale on any safety failure.

## Timed branch

* Run **Fairway, Single, Pair, Pair, Single, Fairway** serially on
  one newly generated base. In each arm use the same verified
  512 MiB/s paced transfer, 4,096 calls due every 16 ms, original
  order, 256 KiB per row-image record, archive split at 2,048,
  replacement rule and recovery checks as [Fairway](fairway-protocol.md).
  No source shutdown during service. Only the controls use slots.
* Single selects each reply separately. Pair selects positions
  **(1,2), (3,4), 5, (6,7), 8** in each eight. Never wait for the
  next group. In particular the ACK at 6 cannot be prepared before
  the caller receives the poll at 5. Begin a group only once all
  its members are due. Reserve space for the entire group before
  mutation; include waiting for archive capacity in service. Neither
  member's reply may escape until publication readback. Keep every
  original due time and both observed reply times. Charge active
  service once per group, not once per waiting caller. Report
  formation delay separately; include it in scheduled latency and
  callers outstanding at every arrival.
* Keep the prior gates. Require all 4,096 replies and 4,094 folds
  by 65.536 s; 3 GiB submitted by 8.192 s; checked copy finished
  by 60 s; replacement selected before 65.520 s with a later
  protected reply. Also require at most eight outstanding callers
  and at most 58.9824 s active foreground service to claim reserve.
  Predict both paired arms will have reserve and less service than
  both controls in their respective order. Report every miss;
  do not retune, reschedule or retry an interrupted arm.
* After each arm remove the writer and original first index, require
  two replayed decisions, exact restored events, decisions, retries,
  consumer status and pending token. Check all six ledgers and
  independently regenerate the whole first paired restore (arm 2)
  even if slow. Emit `QOREDB_BASIN_SCALE` only after that audit.
  Stop on an uncharged dependency, silent shortening, ninth record
  or integrity failure. A reserve miss bars an operating claim.

All three markers include `protocol_sha256`, `synthetic:true` and
false `hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Keep timings and varying costs separate
from structural pins. No extrapolation to 1–10 TB.
