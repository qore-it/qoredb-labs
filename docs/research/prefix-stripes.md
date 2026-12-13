# Prefix 020 follow-up — can a known bulk prerequisite fit?

Freeze after the [primary experiment](prefix-protocol.md), before
running this follow-up. Primary timing SHA-256
`ad5defd4220e054c0c94c936dfb531c16767edcc53f07d659b426190294ef649`;
primary joint prices
`f626b13617d578be6d418d49b857b7077595469870b8ff3f5f0039f971263783`.
No tuning on the transfer cases. Their earlier calendars and baseline
results are already known. This is a sensitivity test, not a holdout.

At a fixed 32 µs, server-owned Pipeline fits 142/192, but even
choosing the best of four placements freely per workload covers only
44/48 distinct mixes. All four remaining workloads have 180 small
requests at zero with the fifth awaiting a 100 KB predecessor.
State is the only path with nonnegative timing slack for *all* 48.
Its tightest fixed price is 28,892 ns. Instead of assuming a faster
durability step, invert the **bulk preparation** requirement there.

Trace 190: let `B` be the occupancy to prepare that one bulk command,
including reserve. There are 40,000 ns per publication and 992,000 ns
to close the burst. If three or fewer small requests are done through
the bulk wave, at least 23 further waves are needed, hence
`B + 24 × 40000 ≤ 992000`. If four are done, then the first quartet
costs 14,630 ns and none of the next eight can be prepared before
bulk publication. With only 22 further waves they must each be full;
the first eight cost 29,260 ns before their step. This gives
`B + 14630 + 29260 + 23 × 40000 ≤ 992000`. Extra publication waves
cannot improve that bound. In either case `B ≤ 32,000 ns` or **25,600
ns before reserve**. This does not establish achievability.

## Displaced work

Let 1, 2, 4 or 8 independently provisioned data paths per live owner
protect disjoint stripes of a known bulk body concurrently. No new
votes; never split the **decision**. Use the same opportunity on
indexed log and prepared state. One lane reproduces State. For `k>1`
charge `ceil(100000/k)+160+64k` ns before reserve: the slowest body
path at the original price, metadata and `k` 32 B receipts from
**each** owner at the same serial byte rate. Add `64k` temporary
bytes per bulk from offer to close. Add one write and one read of
each such receipt to the 019 byte ledger. Bind the selected aggregate
in the already charged decision metadata. No reduction of retained
bytes, first read, spill, coverage, conflict or protected copy price.
Charge the full extra receipt traffic against the busiest source and
target as well as the shared pool. The already known body is not
permission to assume an earlier submission.

For **all** State calendars (48 primary, 64 transfer), keep the
unchanged fixed price. Solve the largest integral bulk worker price
up to 100,160 ns that fits server-owned Pipeline, or show that even
1 ns fails. Invert with the original hold debit; separately check
the true per-width pressure for every point tested. Check both
endpoints independently. Compare Pipeline, Turn and Mixed at each
width. Intersect primary results with Array8, raw and Blend, uniform
lookups, full and quarter helper, 2 and 10 PB. Do not count a
solution requiring a different placement or timing row.

For Pipeline compare the zero-timer causal rule with **Lead**:
when the first bulk is ready at time zero, launch it alone. Then
apply zero-timer earliest-deadline packing but publish an already
prepared partial group when the publisher frees before **or at** the
next head release rather than taking a tied newly eligible job.
No other anticipation, no future label. Refute a universal claim
on any regression. Recheck online schedules, not just the oracle.

## One necessary CPU test

Test the bulk boundary with actual 100,000-byte generated bodies,
not a full database. One warmup and 31 timed generations per width;
rotate width order. A trusted issuer already has the correct
generation-, position-, length- and stripe-bound SHA-256 commitments.
Price forming them separately. Two data owners, each with `k` persistent
workers, check all their own stripe bytes and return position-bound
32-byte receipts. The coordinator must wait for, authenticate in
the trusted local process, and compare every required receipt to
the expected content and owner before success. Measure the entire
dispatch-to-check wall interval and summed owner work separately.
Keep raw samples. Reject missing, duplicated, corrupt, reordered,
wrong-job and stale receipts or bodies even if both owners agree.
No per-trial thread creation in the timed region. Only local CPU
and worker coordination; no durable writes, network or tail inference.

Compare the larger of this measured interval and the modeled byte
cost to the 25,600 ns boundary (optimistic overlap), and their sum
as a serial sensitivity. A single miss refutes guaranteed service in
the sample; even a clean run proves no deployment speed. No retry
until the numbers improve. Preserve the client-chain counterexample
even if the closed program fits.
