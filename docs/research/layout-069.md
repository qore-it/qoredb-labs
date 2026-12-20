# D069 · Smaller vote values did not make a smaller ledger

**Keep full commands and the separate authorized read as the control.**
Canonical slices cut vote value bytes by **14.48%**, but stored ledger
growth **rose 1.81%**. Returning an authorized View during the quorum
exchange removed a separate call, not the cost of checking permissions.
No new treatment added a joint fit, and none of 288 live windows met
the planning budget.

[Protocol](layout-protocol.md) · [Plan](layout-plan.json) ·
[Sources](layout-sources.md) · [Decision](layout-069.json) ·
[Reproduction](layout-replay.md) · [Checks](../verification.md#shared-layout-and-fresh-views--2026-12-20)

## What changed

Four treatments ran on both the materialized **View** and the
[D068 Index](online-068.md). All used direct push to two Complete
voters with the third not responding.

* **Base** offers typed inputs and stores complete commands. A fresh
  Inspect majority precedes an authorized local View.
* **Grant** changes only the current View exchange. Each voter
  checks the requested head, term, policy and branch ownership. The
  leader requires a majority of matching answers with the right
  member, actor, branch and fresh request number. No lease survives.
  Explicitly pending starts keep their one Inspect and seven local
  reads. Historical queries, Observe and Follow are unchanged.
* **Slices** delivers eight concatenated canonical inputs, their
  byte lengths and a padded body digest. Each voter checks exact
  coverage, canonical encoding, domain and content before reuse.
  The vote payload contains a 71 B header and the original slice,
  not a second command encoding. Acceptance and these values share
  one ledger write. Recovery reconstructs a linked command and checks
  the actual predecessor and successor. The new directory still
  cannot be selected before application.
* **Both** combines the changes. No shared address space, skipped
  validation or new authority. These are local experimental paths.

## Before execution

The [price model](../../crates/goals/src/convergence/layout.rs)
added ledger payload work to **all** arms, not just the challenger.
Slices also pays for the transport envelope. Grant reserves two
384 B requests and one 1,280 B reply in place of the smaller Inspect
exchange, plus additional voter authorization work. The peak ordering
reservation rose from 573,287,379 to 595,398,259 B/s for the joined
arms. Both peak groups retained nine D064 cold fits and eleven
failures with 9,854,976 B of additional reserved memory.

One **16 µs** protected step, scalar caller plus Guarded. Each count
is out of 144 prices at that link, requiring all fourteen rows, both
loss schedules, CPU and cold work at the same price. The final column
is the best affordable step on the 100 Gbit/s menu.

| Serving | Treatment | 50 Gbit/s | 100 Gbit/s | Maximum (ns) |
|---|---|---:|---:|---:|
| View | Base | 13 | 15 | 27,310 |
| View | Grant | 1 | 5 | 23,189 |
| View | Slices | 9 | 13 | 25,482 |
| View | Both | 0 | 3 | 20,849 |
| Index | Base | 11 | 15 | 26,876 |
| Index | Grant | 0 | 4 | 21,573 |
| Index | Slices | 7 | 13 | 25,048 |
| Index | Both | 0 | 2 | 19,233 |

At 100 Gbit/s, combined scalar View required 500 ns one-way flight,
500 ns check work and 32 B/ns. Even then its binding row changed
from sustained load to scalar Reply. Across both caller contracts,
links and serving paths, Base retained 115 one-force prices, Grant
53, Slices 87 and Both 37. **All alternatives were subsets of Base.**
No 32 µs step or pair of dependent 16 µs steps fit. Perfect treatment
selection adds no price here; there is no reason to train it.

## What actually grew

The [runner](../../crates/reference/src/dispatch_order/layout.rs)
rotated treatments through all four positions. Each treatment ran
24 three-window histories from the same generated genesis. These
totals include **both voters** and repeated data. Input volume was
996,864 useful bytes per treatment, not distinct retained history.

| Bytes | Base | Grant | Slices | Both |
|---|---:|---:|---:|---:|
| Reopened vote payloads | 3,128,640 | 3,128,640 | 2,675,520 | 2,675,520 |
| Serialized ledger requests | 3,968,176 | 3,968,176 | 3,452,848 | 3,452,848 |
| Stored vote frame growth through ACK | 2,422,584 | 2,422,584 | 2,469,952 | 2,469,952 |
| Total stored ledger growth | 2,615,112 | 2,615,112 | 2,662,480 | 2,662,480 |
| Serving projection growth | 11,483,872 | 11,483,872 | 11,483,872 | 11,483,872 |
| Accounted remote traffic | 3,007,744 | 3,258,472 | 3,120,592 | 3,371,320 |

The entire 47,368 B increase occurred in the acceptance frames.
The subsequent ledger growth was identical. Replacing repeated
fields with per-input digests changes what the storage codec sees;
these observations do **not** isolate a cause or guarantee the same
result on a different corpus. Frame growth is neither media writes
nor filesystem allocation. Projection growth alone accounted for
**81.45%** of Base's combined ledger and projection growth.

## When did a joined View help?

Each cell is the median in ns of eight later windows. Sum the
actual broadcast intervals covering View and any separate local
View calls, not just the calls that disappeared. The first window
is separate in the receipt.

| Caller | Serving | Base | Grant | Slices | Both |
|---|---|---:|---:|---:|---:|
| Guarded | View | 62,837 | 41,769 | 55,090 | 44,043 |
| Guarded | Index | 56,863 | 41,233 | 59,938 | 41,168 |
| Scalar Reply | View | 809,590 | 843,361 | 816,862 | 946,691 |
| Scalar Reply | Index | 817,583 | 970,218 | 823,777 | 923,440 |
| Pending Reply | View | 701,116 | 763,152 | 727,236 | 668,700 |
| Pending Reply | Index | 685,295 | 735,869 | 686,848 | 734,068 |

Grant beat Base in 15/16 later Guarded pairs, 5/16 scalar pairs and
6/16 pending pairs. Even the **fastest** scalar View work across
all treatments and serving paths was 630,248 ns, over five times
the 120,832 ns **whole window** budget. Both beat Base through
completion in 24/48 later pairs. No deadline was rescued.

## Evidence that changes the next comparison

A post-run diagnostic subtracted every recorded broadcast and every
remaining local View, Observe and Follow interval from elapsed time
through read. All 192 later remainders still missed. But the
[runner](../../crates/reference/src/dispatch_order.rs) takes two
[synchronous measurements](../../crates/reference/src/wave_order.rs)
between ACK and the first post-ACK broadcast. This gap alone was at
least 134,057 ns Guarded and 199,570 ns scalar. It also includes
unmeasured coordination, so it cannot all be attributed to tracing.

Giving away **that entire gap as well** makes the remainder fit
95/96 times for Base and Grant combined and 0/96 for Slices and Both.
This is a diagnostic, not a corrected performance result. It explains
why the residual cannot be treated as an unavoidable coordinator
cost. Even a free observer would not fix the measured View calls.

The [campaign](../campaign.md) now asks what the full projection
and proof lifecycle costs, with evidence collected separately from
the dependency it measures. No deployment or qualification inference.
