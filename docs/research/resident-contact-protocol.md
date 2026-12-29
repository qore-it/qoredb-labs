# Follow-up: send a question to the record

This is a separate challenge after the [residency screen](resident-protocol.md),
not a fresh workload. Its pinned directory probe
`a6e566f1812282865567f5ae02b2f719973f3d9641e30e196d542182b46adae0`
found a maximum request length of 2,429 B but a maximum end offset of
18,854 B. Two serial directory reads cannot fit at the finite rates.

Test a different dependency: the storage site receives a **request ID**
and an already selected eight-position window. It interprets the
immutable directory locally and returns that full directory plus the
exact request bytes, or the directory alone for a miss. The receiver
must verify both against its independent page binding. The responder
cannot decide the verdict, invent a miss, choose the window or waive
permission. A missing object is not an empty answer. This resembles
function shipping, not a new consensus operation.

* Check all 96 retained slots, one known missing ID per window, and
  omissions, wrong inputs, wrong scope, truncated replies and changed
  directories. Use a real positional read on the retained files. At
  the caller retain only the same selected page locator and scope, not
  the row mapping. Test a range with a gap between windows separately:
  single-window absence must not be promoted to global absence.
* At the worst observed size compare two serial requests, one contiguous
  read extending to the requested row, a single bank response, and an
  oracle giving the caller the row's exact offset for a single scatter
  request. The oracle gets the same wire allowance as the bank. Also
  price fetching every input in the largest window. Require the original
  56 clocks, CPU, device, transfer and scratch reservations. The
  single response still has two dependent local reads. Round their byte
  times separately and bound the **combined** unpriced service, lookup,
  routing, queueing and verification costs. Do not grant a measured fit.
* Predict that the bank can match the oracle's reply size and admit
  some strictly positive overhead at a finite rate where the extra
  client round cannot. Stop on an incorrect answer or no such separation.
  Do not assume that one ID, one responder or one window suffices for
  general transactions. No hardware admission or runtime change.
