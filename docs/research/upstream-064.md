# D064 · Reconstruct before the replacement port?

**Yes, if the other paths can carry the work.** Six of ten route and
priority combinations clear the cold calendar with a shared 100 Gbit/s
destination and a 200 Gbit/s fabric. Two clear it at 50 Gbit/s. None
clear a single 100 Gbit/s common cut. Combining upstream shifts traffic
off the destination but increases total traffic.

**The original caller still fails at 32 µs.** The new grouped-start
API reduces inspections for requests submitted together. It cannot
apply that saving to [D047's synchronous loop](../../crates/reference/src/wave_order.rs).
The model, the reconstruction experiment and the quorum tests answer
different questions. They are not measurements of a deployed cluster.

[Protocol](upstream-protocol.md) · [Plan](upstream-plan.json) ·
[Decision](upstream-064.json) · [Replay and accounting](upstream-replay.md)

## Why test this instead of another selector change?

The [D063 direct path](finite-063.md#the-replacement-bound) needs at
least 1,290,626,317,850,503 fewer bytes through the replacement port
in a week at 10 PB. A selector cannot remove them. But there is room
for **two** site-sized results at 100 Gbit/s, or **one** at 50, before
paying for helpers. This justified an exact test on one stripe. We
retained independently addressed units and exact scan, the only two
cold survivors under separate ingress, and changed where the same
reconstruction runs. Both priorities get every route and read schedule.

| Source and scope | Mechanism transferred | Constraint retained |
|---|---|---|
| [Li et al., Repair Pipelining for Erasure-coded Storage, §§3, 4.2](https://doi.org/10.1145/3436890) | Slice work across helpers instead of collecting everything at the replacement. Measure the busiest helper as well as the destination. | A chain does not erase its intermediate hops. We compare stars rather than claiming the paper's throughput or topology. |
| [Shen et al., Cross-Rack-Aware Single Failure Recovery, §4](https://doi.org/10.1109/TDSC.2017.2774299) | Compute partial linear combinations near the sources, then combine those contributions. | No free intra-rack communication, no new independence from colocation. Array8 is not their scalar code. |
| [Ongaro, Consensus: Bridging Theory and Practice, §6.4](https://web.stanford.edu/~ouster/cgi-bin/papers/OngaroPhD.pdf) | A confirmation can cover accumulated reads. Determine membership **before** the round starts. | No lease assumption or confirmation for future arrivals. Check actual head, term, actor, branch, policy and application; do not substitute another protocol's safety proof. |

## Executed reconstruction

The [stripe test](../../crates/goals/tests/upstream_repair.rs) reuses
the [D019 equations](../../crates/goals/src/bin/topology-files/code.rs)
and canonical data. Lose one of eight sites and withhold another.
All six remaining helpers supply eight selected 4 KiB packets. The
operator maps those 48 packets to sixteen recovered rows. Its columns
remain indexed by source identity, not arrival order.

* **Direct:** do all of the work at the target.
* **One:** a helper keeps its own eight packets, receives forty,
  reconstructs all sixteen rows and sends them to the target.
* **Two:** each leader in two triples keeps eight packets and receives
  sixteen. Each constructs the contribution of its three helpers to
  **all** rows. The target XORs the two sixteen-row results.

| Measured logical work per 65,536 B target | Direct | One | Two |
|---|---:|---:|---:|
| Donor bytes read | 196,608 | 196,608 | 196,608 |
| Destination payload B | 196,608 | 65,536 | 131,072 |
| Helper-to-helper payload B | 0 | 163,840 | 131,072 |
| Payload B over all hops | 196,608 | 229,376 | 262,144 |
| Peak helper packets received + sent | 8 | 56 | 32 |
| Maximum nonzero scaled packet operations at one endpoint | 140 | 140 | 72 |
| Final XOR packets | 0 | 0 | 16 |
| Logical result buffers B, including partials | 65,536 | 131,072 | 196,608 |
| Packet manifest checks + partial digests | 64 + 0 | 64 + 2 | 64 + 4 |

All **56 ordered loss/withholding pairs × three routes × six rotations**
matched both the direct operator and the original bytes. These are
in-process byte and operation counts, not wire captures or process RSS.
The [receiver](../../crates/goals/src/convergence/upstream/relay/receiver.rs)
checks the independently supplied repair identity, contributors, attempt
and current cut. It discards staged contributions on abort or revocation.
Restart requires a new version. Rehashing corrupted partials cannot
substitute for checking the final rows against the trusted manifest.
Transport integrity is not proof of authorization. Real forwarding
requires live grants covering each helper's exposure, with revocation
and erasure. The experiment supplies explicit authorization locally.

## Projected replacement service

The search covers **4,000 coordinates**, 758,851 integer provisions and
4,784,692 audited phases. A coordinate is a fixed route, priority, service,
owner count and lane width. Each first pass funds all seven D063 workload
rows; scan bills agree under both term distributions. The table shows
the lowest common byte-service percentage with two owners per 2 PB
and eleven lanes per owner, foreground first. The other nondominated
owner/lane pairs are `(3,8)` and `(6,4)` at the same percentage.
“Separate” funds order independently, not on the shared port.

| Route | Separate | Shared 50 | Shared 100 | Common cut 100 | Shared 100, lower compute |
|---|---:|---:|---:|---:|---:|
| Direct | 179% | — | — | — | — |
| One fixed | — | — | — | — | — |
| One rotating | 200% | 200% | 200% | — | 200% |
| Two fixed | 179% | — | 179% | — | — |
| Two rotating | 200% | — | 200% | — | 200% |

Recovery-first needs **210%** wherever its counterpart passes. No
shared 10, 11, 12, 25 or 40 Gbit/s choice survives. A dash is a failed
calendar, not zero price. The service model includes frame overhead,
whole-cycle rounding, rerunning one cycle per hundred or fraction and
a dense compute allowance. It does not price a hypothetical zero-copy
codec using measured sparse operation counts.

| Growth to 10 PB | Minimum destination rate | Minimum aggregate rate |
|---|---:|---:|
| Direct | 125 Gbit/s | 125 Gbit/s |
| One | 45 Gbit/s | 145 Gbit/s |
| Two | 85 Gbit/s | 165 Gbit/s |

These are necessary integer rates, **not passing thresholds**. Charge
the 2,363,702,095,399,600 B site obligation at the projected repair
ratio, add 442,266,950 order B/s for 604,800 seconds, allow 40 ms
of queue and keep 20% reserve. D063's 122 Gbit/s was a lower bound
before the additional framing and retry charges. For one combiner
the repair portion falls from about 7.25 to 2.42 PB at destination,
but rises to 8.46 PB across all hops. No policy can fix a 100 Gbit/s
common cut by choosing among these three paths.

Three failed neighbours explain the route choice:

1. A fixed combiner needs 13,949,490,707 B of combined port service
   per growth repair rate block against 10,000,000,000 B/s paid.
   Even at 300% the week misses by 675,254,456,876,800 B. Rotation
   spreads that work. A single fast uplink is not enough.
2. With rotation the quarter-rate helper pays for a leadership turn.
   At 199% its 796,000,000 B/s permits 792,370,220 restored B/s.
   After the urgent window, 236,815,223,920 B remain overdue at
   week end. At 200% the helper ceiling rises to 796,351,980 B/s
   and that debt clears. The first failure is the original `clock-only`
   row with the **new** allocation, not its old hardware.
3. Two fixed leaders avoid the designated slow helper. At 178% the
   drift burst queues for 451 ms; at 179% the peak is zero. Both meet
   the urgent and weekly deadlines. Fixed leaders cease to fit at the
   lower compute price. This advantage assumes a known slow role;
   arbitrary changes in the slow site are not covered by this calendar.

## Executed caller distinction

[Leader::begin_group](../../crates/engine/src/quorum/service/interactive.rs)
accepts one actor, one branch and one through eight distinct nonzero
request IDs. Membership is closed at entry. It confirms the current
head once on a majority, obtains a separate authorized answer for
each ID and requires identical views. No barrier handle escapes the
call. A failed read returns no partial vector. This does not change
the certify limit, voting rule, publication or retry protocol.

The [quorum test](../../crates/engine/src/quorum/tests/cohort.rs) first
observed a real preceding result. With one voter unavailable, seven
scalar starts sent 21 Inspect requests (14 to survivors, seven
unanswered). Grouping those seven sent three (two plus one). **All
seven data calls remained.** The scalar and grouped transaction
transcripts were byte-identical. The eight-position InlineSeal
publication committed once; scalar retries recovered all eight
receipts. A later start required a new round at the advanced head.
An election during the group returned no handles. Changed policy,
private branch, unknown decision and altered retry controls refused.

| Order link | Recorded max device ns | All seven submitted ns | Smallest simultaneous prefix for 32 µs, rest serial | Passing partitions / 64 |
|---|---:|---:|---:|---:|
| 25 Gbit/s | 10,503 | 30,755 | none | 0 |
| 40 Gbit/s | 17,449 | 35,767 | 5 | 22 |
| 50 Gbit/s | 19,766 | 37,436 | 5 | 22 |
| 100 Gbit/s | 24,392 | 40,776 | 3 | 57 |

Each of six boundaries can require another round. The partition
counts describe possible arrival contracts, **not** their frequency.
The price keeps every D063 byte, response, local read and caller turn,
and saves only the round trips for co-submission. At 100 Gbit/s,
one saved round leaves 28,392 ns and two leave 32,392 ns. The
three-start threshold has only 392 ns of margin. No serial client
earns it, and two dependent 32 µs forces never fit.

## Decision

Retain direct repair as control, one rotating helper for a constrained
destination, and two fixed leaders as the lower-provision alternative
when their roles and compute are available. Keep the ordinary server,
Native and deterministic compression unchanged. Do not deploy a new
layout or train a selector from these results. Before a topology trial,
test how much time and service are actually available on the **serial**
decision path. A cold fit does not pay for a missed read or an unsafe
ACK. See the [campaign](../campaign.md) and [verification record](../verification.md#upstream-reconstruction-and-pending-reads--2026-12-19).
