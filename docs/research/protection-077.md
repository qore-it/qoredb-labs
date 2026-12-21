# D077 · Can one physical service pay for the whole decision?

**No verified installation meets this envelope.** Keep the directly
addressable indexed append as the control. A protected queue buys
time only if it genuinely changes the service doing the work. Neither
queue removes the need to protect a new decision. Both add a migration,
another failure boundary and a substantial drain reservation.

The largest fixed startup the control can afford is **8,669 ns even
with instantaneous byte transfer**. This is not a measured limit of
any storage technology. It is what remains for each of the coupled
durable operations under this workload, pricing and failure schedule.

[Protocol](protection-077-protocol.md) · [Plan](protection-plan.json) ·
[Primary sources](protection-sources.md) · [Replay](protection-replay.md)
· [Decision](protection-077.json)

## Why 18,894 ns is not an equipment specification

[D076](choice-076.md) left 18,894 ns for the vote **if** predecessor
installation and a periodic terminal proof each cost 1,000 ns. It
never established two such independent services. Here one endpoint
pays for all three. Retain the exact D076 direct row and CPU charges
except those two provisional prices. For n decisions with
`c = ceil(n/3)` and protected completion `s(x) = t + ceil(x/r)`, pay
`n·s(H) + n·s(V) + c·s(C)`. Ordered inputs must also finish the
overlapped 800 ns validation. The outcome control instead keeps that
computation before its vote. No credit for private results.

On the binding 12,563-decision row, the old non-vote clock was
562,625,913 ns. Return exactly `(12,563 + 4,188) × 1,000 ns` and fit
29,314 starts in the remaining part of 800,000,000 ns. At zero byte
cost, 8,669 ns fits; 8,670 ns does not. The separate ideal limits for
the dependent Reply and later Guarded intervals are 11,506 and
10,689 ns. No single window buys a sustained fit.

The [panel checker](../../crates/goals/src/tournament/protection/evidence.rs)
also constructs a counterexample. One hypothetical setup can do the
small duties in 1 µs but the votes in 32 µs. A second takes 16 µs for
every duty. They miss by 13,106 and 17,106 ns per decision. Choosing
the cheaper duties from each fabricates a 2,894 ns margin. The checker
refuses mixed identities, wrong sizes and missing or duplicated duties.
Matching identifiers alone cannot verify a device or its provenance.

## Compare complete paths

The table shows **maximum startup t in ns**, not total latency. Each
finite column sets r in decimal GB/s. A dash fails even at t = 0.
Results are for protected outcomes and include busiest-device occupancy.
These are requirements after buying the necessary capacity, not a
claim that an installation provides it.

| Path | Additional link | 4 | 5 | 8 | 16 | 32 | Free bytes |
|---|---:|---:|---:|---:|---:|---:|---:|
| Direct append | — | 2,671 | 3,870 | 5,670 | 7,169 | 7,919 | 8,669 |
| Local queue | — | 1,729 | 3,215 | 5,131 | 6,658 | 7,422 | 8,185 |
| Detached | 100 Gbit/s | — | — | — | — | — | — |
| Detached | 200 Gbit/s | — | — | — | — | — | 1,138 |
| Detached | 400 Gbit/s | — | — | — | 1,022 | 2,467 | 3,911 |
| Detached | 800 Gbit/s | — | — | — | 2,409 | 3,854 | 5,298 |

No 1 or 2 GB/s path passed. Counting both agreement objects, there
are 96 profiles including the zero-transfer diagnostic. **None** fits
a uniform 16 µs startup. Only the direct path had finite fits on the
entirely shared allocation. The detached tier batches the voter records
at each of three sites, in parallel across sites, with one startup
per stage. The additional wire, rounds and distinct voter records
are not free. Different compression, hardware multicast or a separate
address oracle would need independent identity and cost evidence.

**Rounding changed a decision.** At 5 GB/s the local queue's foreground
clock allowed 3,299 ns. The pilot pooled all transfer bytes before
rounding. Charging each reserved slot instead adds 49,871 ns/s.
The corrected endpoint is busy 799,936,398 ns at 3,215 ns and
800,023,705 ns at 3,216 ns. The latter was a false fit. Only the
[discrete replay](protection-replay.md) is decision evidence.

## Where the authoritative bytes are

The [cover generator](../../crates/goals/src/tournament/protection/handoff.rs)
finds every inclusion-minimal set of locations intersecting the allowed
surviving views for **one labelled acceptance**. A local protected
record can follow its own surviving member. If instead a separate
ingestion site can disappear independently, any one detached location
is insufficient. Any two of three suffice under that loss. The two
copies still count as **one** vote. RAM, an unprotected shared
controller and an unreachable common directory provide no coverage.

The model interrupts the two moves independently. Verify the exact
destination, publish the binding, read it back and release pins before
retiring the original. A physically complete but unselected blob is
not a substitute. A protected slot is only useful if it is directly
addressable after restart. Replaying one older eight-position window
while resolving a fresh one needs **16** positions, even if both fit
in memory. Already installed, indexed history can remain undrained
without that replay; a missing index cannot.

All 201,960 bounded observations were checked. In the additional
**whole detached tier blackout**, 116,640 of 157,464 detached post-ACK
observations could no longer establish every surviving vote. The
other 40,824 had verified local destinations. These are enumerated
states, not probabilities. If that blackout belongs to the required
availability profile, the detached design fails regardless of speed.

The separate [physical control](../../crates/reference/tests/tournament/choice/custody.rs)
used the existing local engine and an entire closed history. Six of
eight cuts with complete destination bytes lacked verified publication.
This checks the distinction against real files, not atomic recovery
of a new queue, fencing under partition or survival of power loss.

## Backlog is not replay depth

Withhold drain for 120 seconds. Keep 12,563 decisions/s arriving
and require the queue empty by second 900 **while** reserving the
original 450 GB urgent restoration. The minimum drain is
`ceil(12,563 × 900 / 780) = 14,496` decisions/s. At 14,495, 600
decisions remain. With 60 seconds of interruption the same service
empties at second 450. Book each second's arrivals before its drain.
Allow two 31,232-byte slots at the busiest local voter per decision
and four at each detached site. These include the changing responder
and uncertain late work. The reserve is 20% of physical capacity.

| Per endpoint | Local queue | Detached queue |
|---|---:|---:|
| Peak outstanding slots, second 121 | 3,040,246 | 6,080,492 |
| Required physical bytes | 118,691,219,456 | 237,382,407,680 |
| First refused second at 8 / 16 decimal GB | 9 / 17 | 5 / 9 |
| Charged device bytes/s through recovery | 2,595,972,608 | 5,191,882,752 |
| If the entire peak is dirty: time to flush at 5 GB/s | 18.99 s | 37.98 s |

The flush figures exclude setup, degradation and recharge. They do
not establish any capacitor's hold-up time or require that a persistent
medium has a volatile queue of that size. A service relying on
hold-up must bound **actual dirty bytes** through a second interruption.

Keep the same three owners per 2 PB, eight lanes and 100 Gbit/s
two-fixed cold placement. The direct control first fits at 297%
provision. At 300% both shared queues fail. A common **95% local or
99% detached share of incremental rates** must move to separately
provisioned equipment to pass the seven calendar tests; one percentage
point less fails branch drift. This is not a fraction of the database
or a cost saving. Temporary space and resident memory remain charged.
All faster detached links require **100%** separate incremental
traffic. At that point provision an additional 20,073,274,880 B/s
pool and 8,149,717,120 B/s wire capacity including reserve. These are
reservation vectors, not independent assets proved available.

## Smallest discriminating evidence

Start with a **single authorized append configuration**, not an engine
rewrite. At the actual acknowledged persistence boundary measure the
30,720 B predecessor, 24,576 B Guarded vote, 28,672 B Reply vote and
2,048 B terminal proof under the same offered load. Record per-duty
distributions, joint interval traces and device busy time at the
754,718,720 B/s peak reservation. Test with one responder missing.
Do not sum unrelated percentile samples. A failure already eliminates
that service. A timing pass still needs verified power cuts, repeated
interruption, leader loss, independent placement, ongoing growth and
the total cost of the installation. The [checked specifications](protection-sources.md)
do not provide this panel. No protected service or engine change is
admitted; all 49 mandatory product checks remain unverified here.
