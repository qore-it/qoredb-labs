# Capacity 027 — separate two publication costs

Freeze after Native, before implementing the alternatives. [Original
protocol](capacity-protocol.md) applies. Native record
`6154f39e865fac04f0ba2342af1b4074edf9ea295892686bd68b2061ebe9b5b2`.

No continuous deadline band. At 200 ms, 26/192 short-run ACKs
missed even though capacity fit and no request waited 2 ms to start.
Making all reads or all repair free on that schedule rescues **no**
cells. At 125 ms every run passed. At 80 ms all six had reserve on
occupancy but only three passed. At 60 ms the learner exceeded
80% in **all six**; removing the entire writer still leaves that
constraint. At 50 ms neither lane had reserve in any run. Deeper
history adds about 8 ms/group of fully consumed reads, almost all
in the two-key history. Neither a search predictor nor a faster
encoding is the first experiment.

Use a **2 × 2** test on the *same sealed inputs*, not a faster
fixture. Keep Native's per-window durable learner ledger and fresh
ordered voting. Toggle:

- **Pack**: after verifying all four records and persisting the
  learner ledger, materialize the learner's logical positions using
  the same grouped serving machinery as the voters. Pay for building
  each cut. Owner staging and one durable catalog install must finish
  before reporting progress. On uncertainty reopen against the
  learned ledger, never promote an uninstalled cut. Predict lower
  total install time at 60 ms for both depths, not a faster vote.
- **Tail**: reuse [Serving 013](serving-013.md)'s checked suffix.
  Reply only after the complete commands and learned decisions are
  durable on a majority and their logical serving state is checked.
  Read and stream the group against that state, then flush both
  surviving voters concurrently **before** taking the next offer.
  Record debt, charged flush times and drain. Predict fewer missed
  ACKs at 200 ms but not necessarily less occupied time.
- **Both**: test interaction, not addition of component savings.
  **Control** remeasures Native on the same schedule. Use identical
  scalar catch-up outside the timed interval for all arms.

Use every original 32-group case with spacing **200, 80, 60 or
50 ms**, in original order. Add a 96-group test at 125 ms from
the shallow cut. Run the four arms sequentially per case, rotating
the order Control, Pack, Tail, Both by one place per case. No
reselection of rates from these outcomes. Keep the original 50 runs.
Check every restored backup and compare heads, ordered histories,
query transcripts, receipts and resume results. Test injected failure
at the learner catalog barrier and loss of uninstalled voter state.
Count the initial six-window debt and all timed work, not the setup.

Require all three short repeats at both depths for a joint rung,
including the original reserve and 40 ms conditions. Report the
held-out long challenge separately. Compare fixed arms with a free
per-case choice, including ties, then with a rate-only rule chosen
on the first two repeats and evaluated on the third. Do not learn
from the test repeat. A free chooser of realized runs has unfair
access to noise; it is not a deployable policy. No selection work
if it cannot open an otherwise closed rung with a credible path
to the absolute budget. Even perfect scaling of these four-position
lanes is not an implementation of a distributed order.
