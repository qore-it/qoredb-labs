# D066 · Can the coordinator collect replies fast enough?

**No.** Posting to three independently running endpoints before collecting
any reply cut median scalar Reply dispatch from **165,831 to 46,056 ns**.
The median from registration through collection fell from **189,909 to
68,810 ns**. Even the best such window needed **57,471 ns**. With the
tagged 100 Gbit/s link, 1 µs one-way flight and 32 µs protected step,
the two later windows allow **20,314 and 20,312 ns** respectively.
Continuous polling also misses the four-context CPU budget.

Keep the ticket and cancellation rules for experiments. Do not enable
polling by default, tune its wakeups or train a transport selector.
Change how voters receive both current-term checks and publication work.

[Protocol](owner-protocol.md) · [Plan](owner-plan.json) ·
[Decision](owner-066.json) · [Replay guide](owner-replay.md) ·
[Checks](../verification.md#owner-driven-completion--2026-12-19)

## Why change ownership?

In [D065](dispatch-065.md), subtracting the gaps before the first and
after the last worker in every resident round left **27,741 ns** in
the best later scalar window. Even this optimistic remainder exceeded
the untagged allowance of 20,392 ns. D066 changes who makes progress,
not the vote, the order of caller inputs or the protection assumption.

| Primary work reviewed | Consequence for the comparison | Limit |
|---|---|---|
| [Kalia, Kaminsky and Andersen, eRPC §§3.1, 4.3, 5–6](https://www.usenix.org/system/files/nsdi19-kalia.pdf) | Give an endpoint ownership of progress, bound outstanding requests and compare ready results with independently serviced requests. | No imported latency, hardware or free polling capacity. |
| [Welsh, Culler and Brewer, SEDA §§3.2–3.4, 4.1–4.2](http://www.sosp.org/2001/papers/welsh.pdf) | Make admission and finite stage capacity explicit. Test overload while the previous job still owns a slot. | A queue is neither capacity nor evidence of completion. |
| [Axboe, Efficient IO with io_uring §§4.1–4.2, 5–6](https://kernel.dk/io_uring.pdf) | Separate submission from completion and keep operation identity until the terminal result. | This is a local typed transport, not a kernel I/O benchmark. Cancellation does not undo a vote. |

The [owner](../../crates/engine/src/quorum/service/owner.rs) accepts
one round of two or three distinct members. It posts every request
before polling, validates session, round and member, then restores input
order. A missing reply is an explicit terminal result. Drop, timeout or
partial submission cancels the outstanding accepted subset; the owner
cannot admit another round or direct send until those tickets drain.
Invalid completions fence the owner. A blocked peer can still delay
shutdown. Tickets are local correlation, never a reusable read grant.

## Matched measurements

The [runner](../../crates/reference/src/owner_order.rs) used the Resident
side of each of 18 verified D065 pairs, including the unavailable voter.
For each source it ran Resident (parked workers), Polled (active peer
endpoints), Serial (inline blocking sends) and Ready (local replies
collected in reverse order). Only the first two execute peers
independently. In each mode Resident preceded Polled three times and
followed it three times. The D066 Resident numbers below are **new matched
measurements**, not the earlier D065 medians.

Each later cell is the integer median of 12 eight-position windows
(six sources × two windows), in ns. The first window has a separate
six-source median. Paid time sums registration, current typed packet
creation and dispatch **within each window** before taking a median.
Predecoding, verification, single-member data calls and real voter
work are not timed by those intervals. No prepared reply reaches a live
leader. The last column counts later paid **time** fits only, at 1 µs
flight and 32 µs protection.

| Caller | Arm | First paid | Register | Copy | Dispatch | Later paid | Fits at 50 / 100 Gbit/s |
|---|---|---:|---:|---:|---:|---:|---:|
| Guarded | Resident | 100,705 | 2,880 | 10,210 | 60,639 | 75,106 | 0 / 0 |
| Guarded | Polled | 32,064 | 2,954 | 9,759 | 18,592 | 33,432 | 0 / 0 |
| Guarded | Serial | 11,948 | 560 | 3,475 | 3,014 | 7,035 | 12 / 12 |
| Guarded | Ready | 14,548 | 540 | 3,551 | 4,938 | 9,018 | 12 / 12 |
| Scalar Reply | Resident | 86,108 | 7,197 | 13,140 | 165,831 | 189,909 | 0 / 0 |
| Scalar Reply | Polled | 29,565 | 7,640 | 14,237 | 46,056 | 68,810 | 0 / 0 |
| Scalar Reply | Serial | 8,949 | 1,638 | 4,722 | 5,890 | 12,338 | 12 / 12 |
| Scalar Reply | Ready | 11,979 | 1,648 | 4,812 | 11,237 | 17,722 | 0 / 11 |
| Pending Reply | Resident | 77,279 | 4,205 | 13,126 | 96,459 | 118,087 | 0 / 0 |
| Pending Reply | Polled | 40,197 | 4,396 | 12,869 | 25,089 | 43,065 | 0 / 1 |
| Pending Reply | Serial | 11,928 | 903 | 4,157 | 4,052 | 9,104 | 12 / 12 |
| Pending Reply | Ready | 15,354 | 932 | 4,186 | 7,426 | 12,528 | 12 / 12 |

Polled won **36/36** matched later windows for dispatch and paid time
and **25/36** for process CPU inside the measured rounds. The scalar
median sum of entry and exit gaps fell from 118,632 to 30,439 ns.
The full three-window process CPU median, including decoding, startup,
checks, gaps and shutdown, **rose** from 3,054,081 to 4,335,108 ns.
These are local observations, not estimates of remote voter service.

## What the joint price rules out

* **Memory and bandwidth.** The largest local descriptor measured 400 B.
  Reserve six 4 KiB slots beyond the stacks and frames: **8,806,400 B**
  in total, not a process RSS measurement. A 16 B tag per charged frame
  raises peak order traffic from 442,266,950 to **444,470,339 B/s**.
  Keep the original frame count even for pending starts. All nine
  [D064](upstream-064.md) frontier points still fit; the nine preceding
  capacity points and two cap failures still fail. Use one rotating
  combiner at 50 or two fixed at 100 with the 200 Gbit/s fabric.
  Separate ingress is a control, not free capacity.
* **CPU.** At 80% service the three polling peers consume 453,120 of
  483,328 context-ns per later Reply. After 19,800 ns of local work
  at most **10,408 ns** remain for the caller. Its measured scalar
  median was 74,245 ns. The charge is the greater of measured process
  CPU or peer reservation plus caller CPU, then local work. Polled
  passed 0/36 windows per allocation; Resident passed 36/36.
* **Time.** At 1 µs and 32 µs the uniform tagged limit is 1,117 ns
  per round at 50 and 1,450 ns at 100 for a scalar caller. At 100
  even Ready misses one later scalar window. No independent arm
  covered every scalar window even with zero flight and persistence
  and the retained wire, caller and local prices. At 100 and 1 µs,
  Polled with **already pending** starts permits only a 2,696 ns
  protected step across all required windows, before the CPU veto.
* **Joint result.** Neither independent arm passed any of the **96**
  positive-price combinations (two arms × two links × two caller
  contracts × four positive flights × three positive steps). Each
  comparison requires Guarded and the selected Reply contract at
  one price. No result depends on substituting pending for scalar.
  No price establishes the existence of a protected device.

## Which work must change?

In the scalar Polled windows at 100 Gbit/s, removing **only** registration
or **only** packet creation rescued 0/12. Even free dispatch rescued
only 6/12. In the separate live experiment three fresh histories
recovered correctly, but their nine full windows took **22.199–30.602 ms**.
These are traced correctness controls, not a second storage benchmark.

Two **post-run diagnostics** guide the [next comparison](../campaign.md).
For each later source window, match every D066 round by ordinal to the
D065 live span and classify the requests inside that span. Sum
`probe.span.end - register_ns` by class. The eleven scalar Inspect
rounds alone cost at least **37,708 ns** under Polled. Making all of
them free leaves Offer, Publish and LearnRun within the allowance in
only **4/12** cases. Conversely, making all three write rounds free
rescues **0/12**. Both tests retain flight and the other fixed charges.

Even choosing the faster independent arm for **each matching round**,
with free switching and no CPU veto, fits 0/12 Guarded, 0/12 scalar
and 1/12 pending windows at that price. This is an optimistic selection
over these observations, not a bound on other architectures. A different
path must pay for both confirmations and publication without three
continuously busy peer contexts. The ordinary database is unchanged.
