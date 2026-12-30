# Can a stalled reader retain just its active path?

R6 with R2/R4. [Common comparison](second-growth-protocol.md).
[Rollover](rollover.md) retained unreachable pages, while
[Renewal](renewal-003.md) checked one extent with keyed tickets.
[GCTrees](https://doi.org/10.1109/MSST.2015.7208282) motivates
tracking block lineage rather than scanning every snapshot. Here
logical pins do **not** confer perpetual access to old physical roots.

Test a persistent path-copy directory, with immutable page identities,
shared children, repeated growth and replacement of old units. Use
a local deterministic state model; serialise and reopen representative
states. Compare never collecting, waiting for the oldest active reader
and an incremental retire list keyed by pages actually in use. Acquire
the complete traversal under a checked selector or validate and restart
before use. A stalled physical handle cannot subsequently traverse an
unprotected edge. A cursor alone must not block retirement. State the
trust, durability and concurrency assumptions of the acquisition step.

* Keep the earliest logical pin, a lagging consumer, several physical
  readers and an abandoned attempt across at least three height changes
  and repeated replacement. Check continued progress under a stalled
  borrow. Interleave update, acquisition, release, duplicate release
  and interruption on either side of selection; lose an ACK and
  redeliver a whole transaction, not a suffix of its members. Keep
  sibling isolation, current erasure/denial and refusal on missing
  selected bytes; an old borrow must not authorise stale disclosure.
* Use an independent full reachability oracle for **tests only**.
  Require no reclamation of selected, shared or still borrowed pages.
  Check teardown as well as peak state. Show a premature reclamation
  or stale-acquisition counterexample and test admission when the
  live-borrow budget fills. No expiry in lieu of safe fencing.
* Record live, abandoned and retained counts, update/retirement work,
  per-reader cost, restart state and finite limits. Separate what grows
  with history, height, concurrency and lag. Price serialization or
  replay separately from incremental work; do not hide a full scan.

Prediction: bounded physical borrows cost path length per outstanding
operation, not all changes since the oldest reader. Stop on a gap,
resurrection, alias, unsafe free, hidden history walk on updates or
unbounded debt under the stated allowance. No crash or media claim.
