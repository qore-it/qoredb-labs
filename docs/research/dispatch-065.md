# D065 · Does keeping voter threads ready buy enough time?

**No.** Keeping three workers ready cut median dispatch for the serial
Reply chain from **1,127,659 to 175,165 ns**. Even the fastest of
twelve later resident windows needed **162,240 ns** with predecoded
requests and replies. That exceeds the **120,832 ns** budget before
charging a single voter operation, network flight or durable write.

Keep the resident implementation as an opt-in control, not a new
default. Stop tuning thread launch, wakeups or queue depth. Test
whether the coordinator can issue and collect independent requests
without scheduling another thread at each exchange. Changing dispatch
alone cannot rescue the original protected-step and flight assumptions.

[Protocol](dispatch-protocol.md) · [Plan](dispatch-plan.json) ·
[Decision](dispatch-065.json) · [Replay and report guide](dispatch-replay.md)

## Admission and controls

We reused the checked [D047](wave-order.md) InlineSeal captures. Across
twenty later windows of each shape, even the **fastest** sum of member
zero's Inspect, Observe and Read intervals was 227,843 ns for Guarded
and 1,225,095 ns for Reply. Those intervals include instrumentation.
Removing only the ledger interval from that member's entire exchange
chain left at least 2,071,905 and 2,568,030 ns respectively. A faster
thread launcher would not make the old implementation viable.

The narrower question was whether a proposed architecture with
pre-positioned voters could **afford its dispatch mechanism**. The
optimistic control moves decoding and every response outside the
measured rounds. It cannot decide or acknowledge anything. A separate
live run checks whether the same dispatcher preserves the protocol.
We did not repeat the D048 storage timing trial.

| Source | Implication for the experiment | Not assumed |
|---|---|---|
| [Kaffes et al., Shinjuku, §§3.1, 3.4, 4.3](https://www.usenix.org/conference/nsdi19/presentation/kaffes) | Count dispatch, queue admission, worker resources and saturation. Refuse a second claim while a worker is stalled. | Neither preemption nor a literature latency number pays for our handoff. |
| [Chandra et al., Paxos Made Live, §§4.2, 5.2–5.3, 7](https://research.google.com/archive/paxos_made_live.pdf) | Keep parallel sends, worker failure, epoch fencing, adoption and application in the correctness test. | A parallel flush is not a decision. An absent reply does not establish a failed vote. |
| [Howard et al., Flexible Paxos, §§4.2, 6](https://arxiv.org/abs/1608.06696) | Keep the vote and takeover requirements fixed when comparing paths. | Changing intersections would change the loss and recovery contract. |

## What was executed

The [engine](../../crates/engine/src/quorum/service/resident.rs) accepts
one fan-out at a time. Each member has a one-slot inbox and each job
a private reply channel. A busy claim refuses rather than queueing a
later caller. A round consumes all admitted jobs, even on partial
submission failure. The leader still checks reply count, identity,
configuration, term and the required majority. Single data calls
run directly. A permanently stalled peer still requires a bounded
transport; admission control is not cancellation or fault detection.

The [runner](../../crates/reference/src/dispatch_order.rs) restored
one generated genesis for each of six matched pairs per mode.
Scoped creates workers for each round; Resident creates three once.
The first arm alternated. The third voter was unavailable. Guarded
submits its requests before release. Reply obtains the predecessor
from a real point read after the prior response. Pending makes
only the seven subsequent starts one [explicit group](upstream-064.md#executed-caller-distinction).
All other requests retain their original order.

In **36 live histories**, both surviving voters agreed on the three
indexed records reconstructed after publication. Each history produced
24 positions, including controls. The independent verifier checked all
900 prefixes including genesis, 864 exact retries live and again after
reopening, and the application and subscription results. These are
repeated tests, not 36 independent domains or a new online D048 log.

The [separate replay](../../crates/reference/src/dispatch_order/tape.rs)
ran every live fan-out through the corresponding dispatcher with the
typed request and its exact response already available. It retained the
unanswered job, ordering, slot checks and clock instrumentation. No
voter handler, ledger, local data read or decode ran inside those
intervals. These are local measurements for this implementation, not a
general lower bound on dispatch.

## Measured separation

Medians below are per later eight-position window, twelve per arm per
mode. Durations sum actual round intervals within a window. Window zero
is in the receipt but not pooled with dependent windows.

| Mode | Fan-outs | Scoped → resident replay (µs) | Resident replay range (µs) | Replay alone within budget | Budget (µs) |
|---|---:|---:|---:|---:|---:|
| Guarded | 5 | 419.724 → 63.383 | 58.983–79.212 | 10/12 | 75.520 |
| Serial Reply | 14 | 1,127.659 → 175.165 | 162.240–233.713 | 0/12 | 120.832 |
| Pending Reply | 8 | 626.169 → 96.438 | 91.292–99.444 | 12/12 | 120.832 |

The resident arm was faster in **36/36** later replay pairs. On the
serial path the median sum of the gaps before the first job and after
the last was 116,978 ns. Even the smallest such sum, 110,344 ns, plus
the inherited caller turn and wire cost missed the 100 Gbit/s budget.
This additional diagnostic discards the entire middle of each round.
It does not identify how much of a gap is scheduler delay.

| Live mode | Through read, scoped → resident (ms) | Through window end, scoped → resident (ms) | Resident faster through end |
|---|---:|---:|---:|
| Guarded | 9.938 → 8.373 | 26.210 → 25.807 | 9/12 |
| Serial Reply | 10.832 → 9.469 | 27.211 → 24.275 | 10/12 |
| Pending Reply | 10.500 → 9.555 | 26.518 → 25.374 | 9/12 |

The serial resident publish round alone had a 6.610 ms median, with a
6.395 ms median for the longer voter ledger interval. Live timing also
includes tracing. No live window among **108** met its budget through
drain. The two tables do not form an additive decomposition. In
particular, the pending and serial callers have different arrival
contracts and are not paired implementations of the same API call.

## What would have to change?

The [clock inversion](../../crates/goals/src/convergence/dispatch/clock.rs)
prices all ten captures and four sustained rows. At each boundary it
funds all rows and checks the first failure one nanosecond later.
The following serial maxima are independent sensitivities, not one
allocation that can consume all the maxima at once.

| Assumption | 50 Gbit/s | 100 Gbit/s |
|---|---:|---:|
| Maximum protected step, 2 µs flight, no dispatch | 19,766 ns | 24,392 ns |
| Maximum one-way flight, 32 µs protected, no dispatch | 1,563 ns | 1,728 ns |
| Additional dispatch per round, 1 µs flight, 32 µs protected | 1,126 ns | 1,456 ns |
| Additional dispatch per round, free local service, flight and persistence | 6,826 ns | 7,156 ns |

For Guarded, with free local work, flight and persistence but paid wire
and caller time, the replay fits 8/12 and 10/12 at 50 and 100 Gbit/s.
For Pending it fits 4/12 and 12/12; for serial Reply, 0/12 at either
link. Charging the 32 µs step, full local prices and even 1 µs flight
leaves **zero** fits across all 108 windows. The cold assumptions are
still [D064's](upstream-064.md): a 200 Gbit/s switch, one rotating
combiner at 50 or two fixed leaders at 100; no common-cut fit.

One caller plus three workers and six framed buffers reserve
**8,781,824 B** beyond those cold allocations. This is not process RSS.
At the useful-byte target the median live process CPU demand would
require 142, 115 and 116 context equivalents for the three resident
modes respectively. Even unlimited parallel CPU cannot remove an
individual serial dependency. Four contexts cover the resident replay's
CPU charge in all 36 later windows, not its wall time or complete work.
There is no conversion from D064's byte-operation price to available
cores. See the [verification record](../verification.md#voter-dispatch--2026-12-19).
