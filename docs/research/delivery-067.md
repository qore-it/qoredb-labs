# D067 · Does voter fetch beat direct push?

**Only if the missing voter never asks.** In later scalar Reply
windows, median remote traffic fell from **45,391 B** for direct
push to **26,605 B** for early loss. Let the voter fetch before its
reply is lost and traffic rises to **45,807 B**, plus an extra round
trip. No allocation met both loss cases with fetch but not push.
Neither path met the live budget. Keep direct push as the control,
not a deployment choice.

[Protocol](delivery-protocol.md) · [Plan](delivery-plan.json) ·
[Primary sources](delivery-sources.md) · [Decision](delivery-067.json) ·
[Reproduction](delivery-replay.md) · [Checks](../verification.md#voter-body-delivery--2026-12-19)

## What crossed the boundary

The [leader](../../crates/engine/src/quorum/service.rs) can now hand
one logical call to the transport **before** making per-voter copies.
The default still uses the original typed scatter. The opt-in
[Courier](../../crates/engine/src/quorum/parcel.rs) uses blocking
Resident workers, not [D066's continuous polling](owner-066.md).

* Each Inspect is fresh. A 64 B request and 160 B clean reply include
  the selected configuration, voter, term, session and sequence.
  An accepted run or extra state must use the full status, not a
  compact assertion that nothing is pending.
* Encode one InlineSeal Offer after the inputs exist. Bind the
  operation, voter, session, sequence, length and content digest in
  104 B. Push sends the body immediately. Fetch notifies each remote
  voter; a requesting voter returns a request and receives a data
  header and the body. The local voter also checks an independent
  copy. There is no body cache. A notice never counts as a vote.
* Each delivered copy must match before decoding. Retain the source
  until all attempted recipients are terminal, including absence.
  Publish still needs the checked survey and LearnRun still needs the
  matching acceptance. Neither retransmits the Offer body. The two
  real local voters still perform publication, application and recovery.

The physical boundary is **simulated in process**. The receiving
copies are checked and decoded locally before handing independent
packets to the workers. Member 2 is a silent destination, not a third
durable replica. Early loss logs an attempt locally without copying a
body to it. Late loss includes that copy and its checks. These are
accounted bytes, including modeled correlation tags, not a NIC counter.

## The allocation that would be needed

The [model](../../crates/goals/src/convergence/delivery.rs) prices
the indexed record as the body allowance, rather than assuming the
smaller live input is the whole durable bill. For Reply:2 this is
24,576 B. Fetch saves `B − 208` bytes on early loss but adds **416 B**
on late loss regardless of B. With late loss the two paths perform
equal body work. Fetch must also pay for another exchange.

Use the full later Guarded:2 sequence at both sustained loads. This
raises the shared order reservation from D066's 444,470,339 B/s to
**573,287,379** for push and **578,513,587** for fetch. Four extra
64 KiB body buffers bring the reservation to **9,068,544 B**, not an
RSS bound for the test harness. Both prices kept all nine D064 cold
frontier fits and all eleven failure witnesses, including the narrow
common cut. Neither creates a new independent failure domain.

Each cell below counts **matching prices** that fit all fourteen
rows under **both** losses, out of 144 per link, caller, method and
protected step. Guarded is required with either Reply caller.
The original 646,641 ns local persistence sensitivity has no fit.

| Caller | Link | Push at 16 µs | Fetch at 16 µs | Push at 32 µs | Fetch at 32 µs |
|---|---:|---:|---:|---:|---:|
| Scalar | 50 Gbit/s | 29 | 20 | 0 | 0 |
| Scalar | 100 Gbit/s | 38 | 32 | 3 | 1 |
| Pending | 50 Gbit/s | 34 | 23 | 0 | 0 |
| Pending | 100 Gbit/s | 51 | 37 | 3 | 1 |

At 32 µs the scalar survivors require **500 ns one-way flight** and
**32 B/ns per body pass**. At 500 ns each for check and write overhead,
the 12,563-decision/s row binds. It permits at most **34,083 ns** of
protection for push and **32,549 ns** for late fetch. One more ns
fails. These are prices to challenge, not observed hardware service.
At 50 Gbit/s an early-only screen would wrongly keep three scalar
fetch prices at 32 µs. Even a free chooser told the loss schedule
in advance adds no fit to direct push on the full grid.

## What the implementation actually cost

Four repeats per mode rotate the four arms through all four positions.
Each arm used the same generated genesis and the same inputs. For
each row the table gives the integer median of **eight later windows**.
The first four windows per arm and mode stay separate in the receipt.
Offer work measures source creation through local receiver preparation
and retirement outside the worker sends. Check work sums the compact
confirmation costs outside the sends. These intervals include frame
accounting; they are not additive to the live times, which include them.

| Caller | Arm | Remote B | Offer work (ns) | Check work (ns) | Through ACK (ms) | Complete (ms) |
|---|---|---:|---:|---:|---:|---:|
| Guarded | Resident | 37,349 | — | — | 8.692 | 25.843 |
| Guarded | Push | 35,723 | 90,950 | 2,578 | 8.779 | 24.628 |
| Guarded | FetchEarly | 20,472 | 71,836 | 4,068 | 8.250 | 26.045 |
| Guarded | FetchLate | 36,139 | 93,190 | 2,804 | 8.042 | 25.256 |
| Scalar Reply | Resident | 53,573 | — | — | 9.230 | 24.438 |
| Scalar Reply | Push | 45,391 | 103,711 | 13,837 | 7.673 | 24.857 |
| Scalar Reply | FetchEarly | 26,605 | 78,246 | 14,646 | 8.795 | 25.131 |
| Scalar Reply | FetchLate | 45,807 | 107,397 | 15,080 | 9.100 | 26.011 |
| Pending Reply | Resident | 47,474 | — | — | 9.149 | 27.094 |
| Pending Reply | Push | 43,663 | 102,895 | 6,730 | 8.556 | 24.085 |
| Pending Reply | FetchEarly | 24,877 | 76,423 | 6,340 | 7.755 | 24.550 |
| Pending Reply | FetchLate | 44,079 | 106,851 | 6,685 | 8.751 | 24.700 |

Push improved complete time over Resident in 15/24 later pairs.
Early fetch beat push in 9/24 and late fetch in 9/24. The scalar
median serialized Offer was **18,994 B**. Byte differences hold
exactly per matched window; separately rounded medians can differ
by a byte. The same records, heads, retries and delivery survived
restart. No live window fitted its complete budget.

Give away dispatch and all worker time. Apply only the measured
compact preparation and retirement, inherited local and caller
charges, modeled wire at 100 Gbit/s and 500 ns one-way flight.
At 16 µs protection only three first windows pass, all FetchEarly.
At 32 µs none do. Even choosing the cheapest of the three measured
paths independently for every later window gives **0/24** at 16 µs.

## Why not tune the encoding?

A post-run diagnostic removes **every fan-out**, including voter
work, plus drain and final audit. For each later compact window,
subtract the sum of its live round spans from the interval from
previous end through `read_ns`. Across 24 observations per mode,
the best remainders were **347,109 ns** Guarded, **1,322,518 ns**
scalar Reply and **1,320,766 ns** pending. Their whole budgets are
75,520 and 120,832 ns. The remainders include local calls, tracing
and coordinator work. They are not universal lower bounds.

The [next comparison](../campaign.md) must change how decisions
become readable and replayable, not just move the same packet faster.
The [indexed log](file-order.md) was reconstructed from completed
histories. Test whether it can be built and served online **without
knowing a later decision at Offer** and without dropping validation,
authorization, retry evidence or the eight-position recovery limit.
