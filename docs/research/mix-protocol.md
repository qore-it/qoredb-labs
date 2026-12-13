# Mix 017 — what does one history have to sustain?

Freeze before implementation. [Input](mix-plan.json) SHA-256:
`98108fc140bc14da772215d07669a54863e28346cf48efcae2480bd5ecad6f7a`.
Generated histories and the digest-bound [Roots 016](roots-016.md)
release cases only. No representative workload, cross-zone hardware
or product qualification. Keep the [joint contract](../contract.md).

## Admission and falsifier

Roots' best backend-only per-wave average, even admitting the
indispensable selector, was 3,634,260 ns. With 20% slack, even a
free stage and eight positions per wave the most generous demand
below allows only 296,296 ns. Do not try to close that by tuning
the old writer. Instead **invert** the question: for each architecture,
what is the largest fixed irreversible dependency compatible with the
actual bursts, first reads and joint background load?

Predict that moving candidate payloads out of the serialized path
can help but cannot remove the decision-rate limit. On identical
averages, a bulk burst, a current cross-lane read or a dependent hot
key can defeat a rate-only screen. Distinguish a real layout change
from an equally capable replicated log with the same indirection.
Keep both a cheaper simple rule and free offline foresight.

## Fixed experiment

One domain. A and B independently protect every selected value, index
and receipt, C unavailable; the reserve and replacement must not supply
votes. A complete wave includes current validation, exact outcomes,
one consistent serving cut and the ordered feed. No early exposure,
no hidden unresolved second wave. Carry at most eight positions,
including abort and read-only outcomes. No privilege to join clients'
transactions or change the branch, erasure, freshness or retry contract.
This is a conditional service model, not a proof of any commit protocol.

Repeat a closed 10 ms frame. Admissions are independent of completions;
all work and replies must finish by its end. Every frame has 1,000,000
useful bytes (100 MB/s) and **209, 1,005 or 1,801 distinct decisions**.
Cross all three mixes with:

- smooth or clustered offers;
- independent first writes or one shared sequential read-modify-write key;
- free interleaving or a joint current observation (the fifth small
  request needs the first bulk decision in a strictly earlier wave);
- shared indexes or private branch overrides;
- the four physical paths below. No cherry-picking one arm per phase.

Two FIFO streams. At each four small offers: one 1,000 B write, a
1,000 B private-or-shared insertion, a 1,000 B attempted write that
conflicts with that insertion on an empty range, then a read-only
outcome. Each insertion/conflict pair has a fresh interval; charge
the aborted input but count neither its bytes nor its retry as useful.
The first write of each quartet in the hot profile requires a fresh
read of its predecessor's outcome. At most one per wave. The private
profile charges one additional 128 B overlay per insertion. Each bulk
request is one independently required 100,000 B transaction. All
requests retain 128 B of identity, validation and order evidence;
successful writes also retain 32 B of index. These are declared
prices, not a sufficient schema for an actual production index.

Zero-based arrivals: `floor(i × 9 ms / n)` small and
`floor(j × 6 ms / m)` bulk. Clustered: ten equal small bursts
900 µs apart, all bulk at zero. Deadline is the earlier of frame
end and arrival plus 1 ms (small) or 8 ms (bulk), **including** 8 µs
post-publication first read. Stricter planning targets than the 40 ms
close screen. The 8 µs is the most favorable warm lookup from Roots,
not a claim about a remote read. Hot reads additionally cost 8 µs
inside the critical phase. No other validation CPU or network tail
in the optimistic solver; price the missing work explicitly.

## Paths and reservations

All capacities are per surviving bottleneck, same traffic in both
live zones. Reserve 20% by charging `ceil(work × 100/80)` in ns.
The critical path moves 1 GB/s (1 ns/byte) plus an unknown fixed
delay per nonoverlapping wave. Every position pays its metadata,
plus any unstaged input (including conflicts). At most 1,000,000 B
of input plus metadata may wait, counted from offer through wave
completion. Return credits before arrivals at the same instant;
simultaneous offers cannot be serialized to hide pressure.

1. **Journal**: complete replicated log with payload indirection and
   preinstalled cuts. Stage every known body at 500 MB/s plus a
   200 µs pipelined protection delay after transfer. The delay is
   latency, not exclusive occupancy. One transfer queue per zone,
   FIFO by offer with bulk first at ties.
2. **Sliced**: same log, same bandwidth, reconsider pending small
   traffic first between 4,000 B bulk fragments. Charge the entire
   bulk job, with a single irreversible position after all fragments.
3. **State**: directly persist state and evidence in the shared
   critical path. Pay for all input there, no prior stage. Price
   asynchronous archival spill of live bytes; never assume ordinary
   volatile replication gives independent persistence.
4. **Split**: retain small requests directly in the same authority
   and stage only the bulk bodies ahead. A Journal adopting that same
   partition must be charged identically; no exclusive invention claim.

Hot writes and the small request requiring the joint current
observation cannot pre-stage their dependent input. A ready batch
may wait without consuming the authority. Compare the best legal
merge with the best grouping locked to arrival tickets (bulk first
on ties). Within a wave order by arrival, bulk first at ties. Never
allow an unmet prerequisite in the same wave.

## What to compute

- For each trace, search the exact largest sustainable integer fixed
  step in each ordering model. Keep infeasible-at-zero results. Give
  a concrete schedule and rule out one nanosecond more. Cross-check
  using a separate reverse recurrence and tiny exhaustive enumeration.
  Count deadlines, headroom, spill and peak pending bytes. At 32 µs
  also compute the minimum queue capacity with the same deadlines,
  or show why no buffer suffices. Compare all secondary prices in the
  plan. Never report the oracle as a deployable online scheduler.
- At the 32 µs probe, compare causal earliest-deadline packing with
  fixed coalescing timers in the input. Start from available heads,
  add the earliest deadline eligible head, bulk first on ties. Launch
  a full group or stop waiting on expiry, deadline pressure or a
  barrier. Start a timer on the first packable head, wake on readiness
  events or the current group's latest start. A blocked head alone
  cannot delay an otherwise empty eligible queue. No knowledge of
  unseen arrivals. Count a prediction
  opportunity only if exact scheduling can convert an actual miss
  over the best fixed timer, including the background screens.
  Do not train if a deterministic control covers the attainable
  cases or there is no independently supported useful signal.
- Reuse the measured authority evidence only as a conditional
  comparison. Measure one shared prerequisite locally: verifying
  staged contents versus checking bound owner receipts. Use the
  generated mixes in memory, one warmup then 31 timed frames per
  mix, rotate the order. Include all work at both owners and at
  the publisher. Verify content **and** posting coverage before
  permitting metadata-only acceptance. Attack substitution, missing
  coverage, stale generation, intent mix-up and duplicate owners.
  No I/O, power or network inference from this CPU check.

## Growth under loss

At 2 and 10 decimal PB, count retained payload once and scale
per-position metadata by the same useful mix. Four maintained
histories including reserve and rebuild target. Price all four
30-day verification streams, 0.1% daily movement of one history,
200 MB/s of reads, a consumer 30 days behind catching up in ten
days, and reserve plus replacement tail streams. Restore one 450 GB
physical unit in 900 s **and the missing zone in seven days**:
allow unit work to count toward that rebuild, not vice versa.
Also show the cost of rebuilding just the unit. Count one additional
spill of in-authority payload per live zone for direct state,
including the small payload in Split. Report archive reads and
writes separately with 20% spare, fixed 10 GB/s per direction and
5 GB/s per logical PB, and required provisioning, not just utilization.
Do not assert that all traffic shares a free independent network.

Reject any illegal schedule, incomplete evidence or optimistic
arithmetic that waives a required resource. A screen is necessary
for this model, never sufficient evidence of real service. If no
architecture covers the declared adversarial profiles, identify a
specific dependency or placement change and its break-even, not
another grouping or hardware assumption chosen after seeing results.

For accounting, let `G` be one physical history's growth rate,
`S` its committed in-authority payload rate, `A` the attempted
conflicting payload rate and `P` the staged attempted byte rate.
The write floor is `4G + move + rebuild + 2S + 2A`: two additional
live transient state writes before spill, and two copies of discarded
input. Reads include `2S` for spill and `2P` for stage verification
in addition to the streams above. Use 200 MB/s for base queries
plus 64 B per first read and one 4 KiB read per guarded hot
transaction. Round separate periodic byte rates up. Report per-zone
critical and stage requirements too; these paths can share physical
devices only with additional interference accounting.
