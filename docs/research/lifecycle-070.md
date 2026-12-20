# D070 · Smaller projections shifted work into search

**Keep full materialization as the control.** Omitting postings cut
stored projection growth **52.22%**, but the last Reply window broke
the new byte limit. The same search probes fetched **18×** as many
document groups. Passive receipts removed the synchronous inspection
from the reply gap, not the cost of a complete audit. **No live
window met its deadline.**

[Protocol](lifecycle-protocol.md) · [Plan](lifecycle-plan.json) ·
[Sources](lifecycle-sources.md) · [Decision](lifecycle-070.json) ·
[Reproduction](lifecycle-replay.md) · [Checks](../verification.md#projection-and-proof-lifecycle--2026-12-20)

## Admission

We reverified [D069](layout-069.md) and kept its Base View: direct
push, complete commands, separate current-term authorization and
the original dependent caller. Compare **Full** with a **Frontier**
that keeps the same version metadata, ordered documents and outcomes
but omits derived term postings. Both use the same branch directories,
durable acceptance, majority application, held proof and install
schedule. No second eight-position request over an unpaid eight.

The [calendar](../../crates/goals/src/convergence/upstream/lifecycle.rs)
adds three hot copies at 12,563 decisions/s to the existing cold work,
not to the representative payload. This is a peak reservation, not
the measured voting rate. The space column includes a day of overlap
and the reserve. The replacement column adds one hot copy over seven
days to shared ingress and fabric. All rates below are decimal B/s.

| Layout | Projection cap, two voters | Three hot writes/s | Additional space (B) | Replacement/s | Extra search/s |
|---|---:|---:|---:|---:|---:|
| Full | 196,608 B | 4,631,224,320 | 1,000,344,453,120,000 | 220,534,492 | 0 |
| Frontier | 81,920 B | 2,469,986,304 | 533,517,041,664,000 | 117,618,396 | 835,584,000 |

* With renewal, verification, search burst, replacement, audit and
  20% reserve, Full failed six calendars at 300% provision. Frontier
  first passed all seven at **297%** at all three owner/width points
  on each route. At 296%, branch drift exceeded pool service. This
  says nothing about the availability or price of such resources.
* Without turnover, three copies at the reserved caps would add
  **39.05×** or **20.83×** the 9,440 B Guarded payload, above the
  16× screen before adding cold storage. No hot prefix was discarded.
  Turnover requires separately verified cold coverage.
* Of 144 paired prices per link, projection and caller contract,
  just **one** passed for scalar plus Guarded, also one for pending
  plus Guarded. Both were Frontier at 100 Gbit/s, 32 B/ns, 500 ns
  one-way flight and 500 ns check and write work. The same price
  must survive both loss schedules. No 32 µs vote fit.
* The binding sustained row leaves 27,310 ns after Base work.
  Reserve 16,000 ns for vote protection, 6,912 ns for the extra
  byte passes and 1,000 ns for evidence. That leaves **3,398 ns**
  for proof sealing, owner installation and catalog installation:
  **1,132 ns each** at equal prices. Not even one of the three
  stages can cost another 16 µs. A positive 1 µs planning probe
  admitted the distinguishing test, not a claim about hardware.

## What actually grew

Each format ran 24 generated histories, half with each observer.
The totals below count both voters. The denominator is 996,864 B
of repeated logical input **per format**, not distinct retained data.

| Measurement | Full | Frontier |
|---|---:|---:|
| Term-key postings written | 311,040 | 0 |
| Serialized tile bytes before storage | 9,388,192 | 983,392 |
| Stored ledger growth, including seals | 2,615,544 | 2,615,544 |
| Stored projection growth, including owners | 11,480,624 | 5,485,248 |
| Combined stored bytes per useful byte | 14.14 | 8.13 |
| Windows within **both** frame caps | 72/72 | 56/72 |
| Document groups fetched by 144 reopened search probes | 120 | 2,160 |

The **42.53%** combined reduction is not a media-write measurement.
Serialized tile lengths and stored frame growth are different
quantities, not additive. Ledger growth never exceeded 37,891 B
against 49,152 B. The independent checker reconstructed every tile's
serialized length and posting count. The [physical replay](lifecycle-replay.md#why-the-physical-replay-is-mandatory)
also verified actual frame lengths and encoding. It did not measure
device I/O.

| Two-voter projection growth by window (B) | First | Second | Third |
|---|---:|---:|---:|
| Guarded Full | 166,400 | 110,918 | 115,204 |
| Guarded Frontier | 73,770 | 60,282 | 64,300 |
| Scalar or pending Reply Full | 166,400 | 173,834 | 181,044 |
| Scalar or pending Reply Frontier | 73,770 | 81,366 | **88,516** |

Every final Reply Frontier window exceeded 81,920 B by **6,596 B**.
The mean over its three windows was only 81,217⅓ B. Averaging
would have concealed the failure. Between the last two windows
serialized Frontier tiles grew by just 32 B, while stored projection
growth increased by 7,150 B. This comparison does not attribute
the difference to a specific directory, codec or owner.

The [search path](../../crates/engine/src/handoff/branches/query.rs)
checks the current policy, loads visible documents for uncovered
tiles and ranks over the whole visible corpus. On the final Reply
cut the positive and absent probes fetched 3 and 0 groups with Full,
24 and 24 with Frontier. Both returned the same versions, order and
exact score fractions. A missing dependency is an error, not a miss.

## Did instrumentation explain the gap?

Both arms checked the same two marks against full inspection **after**
Follow and **before** drain. Synchronous observation also inspected
the voters immediately after ACK. Passive observation instead captured
one bounded receipt during each voter's activation. The peak encoded
mark and audit charge plus both mailboxes was 1,744 B. The mailbox
cannot commit, authorize a read, or repair a lost vote.

Medians in ns over eight later windows per row, synchronous → passive.
The gap ends at the first post-ACK broadcast; complete time includes
the audit, installation and final accounting.

| Caller | Format | Gap | Through read | Complete |
|---|---|---:|---:|---:|
| Guarded | Full | 161,785 → 306 | 9,103,557 → 8,433,821 | 26,209,848 → 25,140,069 |
| Guarded | Frontier | 111,873 → 310 | 8,581,615 → 8,800,954 | 25,493,321 → 25,618,490 |
| Scalar | Full | 221,618 → 255 | 9,870,482 → 9,885,220 | 25,669,673 → 25,793,766 |
| Scalar | Frontier | 145,600 → 295 | 8,532,289 → 8,760,916 | 24,865,179 → 24,905,762 |
| Pending | Full | 352,269 → 260 | 9,647,497 → 9,932,117 | 26,209,703 → 24,837,782 |
| Pending | Frontier | 150,007 → 240 | 8,972,348 → 8,911,650 | 24,265,764 → 24,651,980 |

Passive won **48/48** matched gaps, **23/48** through read and
**22/48** complete. Even the fastest later scalar path took
7,018,238 ns through read and the shortest drain took 11,507,256 ns
against 120,832 ns for everything. Those are separate minima, not
a composite execution. Neither the observer nor a selector choosing
the best of these four arms can close the gap.

Every later window missed on local read exchanges alone. Summing
only the non-overlapping local View, Observe and Follow intervals
gives minima of **171,054 ns** Guarded, **713,552 ns** scalar
and **710,890 ns** pending. The respective allowances for the entire
path are 75,520, 120,832 and 120,832 ns. This includes the local test
transport and tracing within each call, not the gap or a storage
force. It is not a lower bound for a different execution architecture.

## What changes the decision

Two altered reports passed the original checker. It trusted a
well-formed genesis digest and agreement among reported voter charges.
The corrected checker reads the sealed package and closed stores
independently. It rejected both mutations and confirmed every
measurement without running the live experiment again. Keep the
closed stores with the report; a trace-only copy cannot reproduce
the corrected receipt.

As a diagnostic, substituting 88,516 B for the projection reservation
while holding the ledger reserve fixed costs 7,325 ns instead of
6,912 ns. That leaves only **995 ns** per local stage. Substituting
the *observed* ledger peak too would leave 1,112 ns, but is neither
a safe bound nor a new pass. We do not pool the limits after the run.

Even **zero** projection bytes at the original ledger reservation
would leave only 24,518 ns for all protection, less than two
dependent 16 µs steps. Stop tuning tile encoding and observation.
The [campaign](../campaign.md) now asks whether a single protected
indexed acceptance can support durable selection of the next cut
without a second serial storage barrier or unbounded replay. It
must also change the paid path through reads; installation alone
cannot explain the measured miss.
