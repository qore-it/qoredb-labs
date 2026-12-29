# D078 · Falsify a matched storage trace before trusting it

**Decision: verification only.** The [D077](protection-077.md) control
remains indexed append, protected outcomes, three fixed voters and a
100 Gbit/s fabric. Do not build another engine path or benchmark the
local disk. A uniform 16 µs startup already misses even with free byte
transfer. We lack a named, independently inventoried and authorised
physical configuration. This check buys no reduction in that cost.

## Prediction and stopping rule

The five scalar inputs to `screen_panel` cannot expose a suppressed
offer, an unrecorded queue wait, or a late application reply after fast
storage. Replace summaries with ordered offers, including work that
does not finish. The recorder pays for the extra instrumentation and
storage; the verifier keeps at most one window of spans. The same
device service can fit with one completion trace and fail with another.

Preserve all 56 direct seal-0 D076 windows at the D077 prices. Add a
worst-size occupancy second for each caller/loss pairing. Try to make
an incomplete, spliced or impossible history fit, even after recomputing
file hashes. Check both sides of the integer time and busy limits.
Stop on a false fit. Do not interpret a synthetic fit, a trace hash or
a declared setup as evidence of power safety or hardware performance.

## Freeze before capture

Use one independent, externally pinned inventory for one sweep. Freeze
the runner, subject, devices, firmware, completion semantics, shared
loads, routing, queue depth, placement, failure groups, clocks, authority,
retention, budget and permission. Capture raw, unrounded nanoseconds on
one time base per window. Preserve the raw trace and pin it separately;
never pool the best rows of multiple sweeps. Mark every generated input
synthetic. An inventory is not permission to use the hardware.

Offer every position at `floor(i × 1,000,000,000 / n)` for zero-based
`i`. Account from that scheduled time, not a delayed dispatch. Scalar
callers cannot issue the next install before the previous decision
returns. Pending callers can overlap. Track one missing follower per
decision, alternating by row and position. Early loss omits that write;
late loss charges its service without counting its vote. This timing
probe keeps voter 0 as the busy endpoint, not a failover experiment.

## Accounting

Use the [direct outcome rows](intervals-078-rows.json) from the
[pinned D076 report](choice-replay.md), `prices[0].ceilings[0].rows`
in `Limit` field order, not the later sorted JSON object order. Remove
exactly the D077 predecessor and proof placeholders:
`P = (n + ceil(n/3)) × 1,000 ns`. For each decision take the actual
predecessor and terminal submit-to-durable durations `H` and `C` (zero
if no proof due), and the span `V` from first responding vote submission
to last responding durable completion. Keep the order install, choice,
votes, proof where due, completion. No unrelated percentiles.

* Require both `non_device_ns − P + Σ(H + V + C)` **and** the sum of
  scheduled-offer-to-completion intervals to fit `budget_ns`. The
  latter charges pending wait even if it overlaps another caller.
  Do not add these two views of the same decision together.
* Require both `cpu_ns − 2P + 2Σ(H + C)` and recorded aggregate CPU
  to fit four times that budget. Preserve the worst actual decision,
  p99 and the individual window margins, not a mean across workloads.
* In each loaded second require all work to close within the second.
  Reconstruct each device's occupied time by union of half-open busy
  intervals, including separately inventoried competing work. Charge
  issue-to-durable time for queue depth, not just media busy time.
  No device may exceed 800,000,000 busy ns. In the four additional
  occupancy seconds require 12,563 offers with 28,672-byte votes,
  29,314 starts and 754,718,720 submitted bytes on endpoint 0.
  Those seconds test device headroom, not a new foreground clock.

An explicit refusal defeats a fit. An unresolved outcome leaves the
trace incomplete. Missing slots, contradictory identities or impossible
ordering invalidate it. Retain all such attempts. Even a fit on a real
capture would still require independently witnessed loss, restart,
fencing, transfer, leader replacement, growth, audit, erasure, cost and
reserve evidence. Do not change any product or qualification decision.
