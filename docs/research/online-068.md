# D068 · Can an indexed outcome serve the next caller?

**Yes for the bounded history, but it does not pay for the whole
path.** In twelve matched later scalar Reply windows, serving the
actual predecessor observation from the selected record cut median
time from **373,090 to 81,464 ns**. It won all twelve observations
but only **three** complete windows. Neither arm met the live budget.

Keep the materialized view as the default and the online index as
an opt-in comparison. A working read path is not evidence that the
index can replace the ledger or the rest of branch application.

[Protocol](online-protocol.md) · [Plan](online-plan.json) ·
[Decision](online-068.json) · [Replay guide](online-replay.md) ·
[Checks](../verification.md#online-indexed-serving--2026-12-20)

## What was known when

The [D048 reader](file-order.md) used records reconstructed from
completed histories. D068 splits [record construction](../../crates/engine/src/quorum/indexed/record.rs)
so the live voter cannot look ahead.

| Boundary | Work permitted | What remains private or unknown |
|---|---|---|
| Offer | Validate eight supplied transcripts, retain their canonical slices, offsets, entry hashes, existing input addresses and padded body hash. | The first 4 KiB is blank. No selected position, final predecessor, committed key map or verdict. |
| Publish | After the voter has persisted its acceptance, check the offer name, term, actual parent, receipts and linked tip. Fill the page with the actual verdicts and committed keys. | A local acceptance is not an applied directory or a client result. |
| LearnRun | Match the two selected voters, learned tip, applied head, receipts and page bytes. Install the local lookup only now. | A single installation does not authorize a client ACK or read. |
| Read | Confirm a ready majority in the current term, validate the requested view and permissions, and verify the selected input before decoding it. | A missing or damaged input cannot become a miss. A future caller does not inherit this grant. |

A test copied a closed genesis into two independent histories. The
**same padded body digest** led to a commit at position 1 with no
intervening write and a conflict at position 2 after the witnessed
key changed. The second history retired the index and used the
ordinary view. An Offer-time page selecting the first outcome in
both histories would be wrong.

The [projection](../../crates/engine/src/quorum/indexed/online.rs)
is bounded to three eight-position records, actor and branch zero,
policy zero and distinct committed keys. The directory maps a key to
one entry; a full-window Follow visits only its eight positions.
Unsupported queries use the ordinary path. Unsupported history,
including an overwrite or a policy change, retires the projection.
The real application, policy checks, compact confirmations, retry
protocol and recovery remain in both arms. Reopening does not make
the volatile directory authoritative.

## What changed after reading primary work

| Primary source | Consequence for this test | Limit |
|---|---|---|
| [Tidehunter §§3.1–3.4, 4.4](https://www.vldb.org/pvldb/vol19/p3786-zablotchi.pdf) | Address values in the log and separate lookup from index loading and replay. Charge retention of referenced values. | Process-crash visibility is not power-loss-safe majority acceptance. |
| [Lakebase §§3.5.2, 4.3–4.4, 4.7.2, 6](https://www.vldb.org/pvldb/vol19/p4385-pandis.pdf) | Give the materialized control a bounded suffix and select a precise requested cut. Check authorization before reading. | A retention window or replica lease cannot stand in for indefinite history or a fresh grant. |
| [The Cascade Log §§2–5](https://arxiv.org/pdf/2606.05467) | Separate immutable inputs from publishing a selected root. Challenge both sides of the switch. | A single-writer root change does not establish quorum agreement. |
| [Machine-Checked Dual-Write Recovery §§5–9](https://arxiv.org/pdf/2608.00501v5) | Keep durable acceptance, application and the evidence needed after loss separate. Test a lagging member together with unresolved work. | A source entry is not proof of application elsewhere. Neither preprint supplies a liveness or deployment guarantee. |

## Admission before implementation

The [model](../../crates/goals/src/convergence/online.rs) retained
the D067 push case, including both loss schedules, all fourteen rows,
seven cold calendars, both term distributions and the 20% reserve.
It charged additional construction, verification, retry and output
work separately. The two alternatives price two materialized copies
or verification and decoding from the indexed representation.
These are stipulated byte passes, not measurements of memory bandwidth.
The live comparison retains normal branch application even in Index.

At one **16 µs** protected step, out of 144 candidate prices per row:

| Required caller plus Guarded | Link | Both | View only | Index only | Neither |
|---|---:|---:|---:|---:|---:|
| Scalar | 50 Gbit/s | 13 | 0 | 0 | 131 |
| Scalar | 100 Gbit/s | 15 | 1 | 0 | 128 |
| Pending | 50 Gbit/s | 14 | 0 | 0 | 130 |
| Pending | 100 Gbit/s | 20 | 3 | 0 | 121 |

No 32 µs case or pair of dependent 16 µs forces survived. At 100
Gbit/s the best common scalar limits were **28,590 ns View** and
**28,156 ns Index**. One extra ns failed. The controlling sustained
load is 12,563 decisions/s. Its 63,679 ns per decision must also pay
for the caller path. Both alternatives reserved 9,592,832 B above the
cold allocation at 573,287,379 ordering B/s. The nine foreground fits
and eleven failures remained unchanged.

## Matched live measurements

Six pairs per mode used one generated genesis, two Complete voters
and one missing voter on direct push. Each path ran first three times.
No warm-up exclusion. The first window is separate from the twelve
later observations per arm below. Medians use integer midpoints.
Observe and Follow measure individual traced calls; Data sums both
**per window**. Build sums the slower voter duration in each of
preparation, binding and activation. These intervals are already
inside the complete time.

| Caller | Path | Observe (ns) | Follow (ns) | Data (ns) | Build (ns) | Through ACK (ms) | Complete (ms) |
|---|---|---:|---:|---:|---:|---:|---:|
| Guarded | View | — | 191,438 | 191,438 | 86,622 | 8.192 | 24.759 |
| Guarded | Index | — | 127,937 | 127,937 | 93,993 | 9.033 | 26.771 |
| Scalar Reply | View | 373,090 | 220,163 | 618,959 | 101,089 | 9.257 | 25.116 |
| Scalar Reply | Index | 81,464 | 146,952 | 246,545 | 101,265 | 9.481 | 27.242 |
| Pending Reply | View | 378,889 | 221,129 | 607,871 | 97,874 | 9.086 | 25.567 |
| Pending Reply | Index | 83,472 | 140,176 | 236,964 | 101,431 | 9.223 | 27.422 |

Index won **24/24** dependent observations, **30/36** Follow calls,
**33/36** combined Data intervals, **11/36** through the post-ACK read
and **11/36** complete windows. Guarded has no dependent Observe
inside these intervals. The first-window median Follow times for
View → Index were 168,952 → 117,371 ns Guarded, 169,833 → 87,353 ns
scalar and 171,576 → 82,215 ns pending. Index consumed 57,240
canonical bytes for 24 points and 932,868 B for 54 feeds. These are
in-memory input bytes, not measured media traffic.

## What would have to change?

Two post-run diagnostics bound the [next decision](../campaign.md).

1. Give away all fan-outs, Observe, Follow, drain and audit. The
   nine remaining View calls in a later scalar Index window alone
   took at least **537,583 ns** against **120,832 ns**. Even removing
   *all* local data and View calls leaves at least **260,802 ns** of
   other elapsed time outside the rounds through read. These traced
   intervals include coordination and instrumentation; they do not
   establish an irreducible CPU cost.
2. At the fastest D067 32 µs push price, only 2,083 ns or
   **66,656 pass-bytes** at 32 B/ns remain for online work on the
   sustained row. View adds 175,776 and Index 189,664. Removing all
   98,304 preparation bytes still permits only 31,662 and 31,228 ns
   of protection respectively. No tuning of preparation alone pays
   the bill. Reprice both the request representation and how an
   authorized read obtains its cut before building another path.

No free choice between the measured alternatives met a later live
budget. This is not a training opportunity or representative evidence.
