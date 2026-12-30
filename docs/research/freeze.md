# Route by the first change, not the last one

**Keep a target-aware directory as the control.** A first-change
time is enough to route every recorded point across one outage when
the two surviving sites have complete versions on their respective
sides of the split. Grouping targets under one time moves work from
the directory to copying old values. Even an ideal common message
cannot keep that work within the tested budget for every placement.

[Comparison](freeze-protocol.md) · [Arbitrary spread](freeze-spread-protocol.md) ·
[Replacement](freeze-repair-protocol.md) · [Replay](freeze-replay.md)

## A two-site answer without two probes

Suppose A and B have all decisions through a boundary F. A goes
offline. B and C take new decisions until A returns. Now lose B,
before A has caught up. The caller gets a fresh grant and only
then chooses a key and a recorded pin. No directory lookup, private
placement table, second probe or forwarding on this path.

For a key first changed at turn 7 and changed again at 21:

* A can answer through turn 6, even though it stopped **before**
  turn 1, provided the grant proves there was no earlier change.
* C has a complete replacement at turn 7 and can serve all later
  pins, including the one immediately before 21. Routing by the
  last change would give the wrong answer for turns 7–20.
* To switch to C at turn 3, also install the version in force at F.
  It is needed for turns 3–6. Later writes do not discharge that
  historical obligation. An absent key needs verified coverage of
  its absence; a tombstone is a version.

This is routing for **selected** records, not a way to select them.
The domain order must still cover the request registry, non-writes,
branch ownership and authorization. A pointer to an unavailable
parent cannot stand in for a complete replacement.

[Dynamo](https://doi.org/10.1145/1294261.1294281) redirects work
during failure, but an unreturned hint cannot authorize a strong
negative answer here. [Chain replication](https://www.usenix.org/conference/osdi-04/chain-replication-supporting-high-throughput-and-availability)
and [FoundationDB](https://www.foundationdb.org/files/fdb-paper.pdf)
are controls for ordered replication and selective delivery.
[Parallax](https://www.cs.ubc.ca/~andy/papers/parallax-eurosys-final.pdf)
shares parent data in snapshots. The question here is which parents
must **move** when sharing would require contacting the other site.

## Exact trade between clocks and copies

Let `f` be the first change (infinity if never), `g` the first
post-F cut sent to C. A feasible route needs `g ≤ f`: A cannot
answer at `f`. If `g < f`, C needs the boundary value. Once it has
that value it can also answer all later pins. Thus normalizing any
feasible route to **stay on C** after its first C read costs no more
copies, even if the original routing program changed its mind.

The [small model](../../crates/goals/tests/freeze_codes.rs) checked
all 512 routing functions, 64 histories and eight subsets of copied
values for three targets over three turns. The normalization held
in all 3,375 feasible route/history pairs. Exact set cover gave:

| Maximum boundary copies | 0 | 1 | 2 | 3 |
|---|---:|---:|---:|---:|
| Fewest distinct common messages | 64 | 12 | 4 | 1 |
| Minimum fixed bits | 6 | 4 | 2 | 0 |

These are not storage space requirements for a target-aware index.
That index is allowed to wait for the question.

### What the best grouping can and cannot do

The [planner](../../crates/goals/src/synthesis/freeze.rs) gives each
tile one switch time and some targets an exact override. For a default
time `t`, all earlier changes need overrides. Changes at `t` are
free. Each later target needs a copy or an override. Choose one time
per tile to maximize the number of equalities, subject to paying for
every earlier change. Use remaining overrides to avoid copies.
This is a multiple-choice knapsack, not a prediction.

The [independent check](../../crates/goals/tests/freeze_tiles.rs)
enumerated all defaults and override subsets for 3,840 small cases.
The online control instead queues a newly touched tile, retains the
first times of the changed keys as exceptions, and switches the whole
tile only after paying for its missing boundary values. No credit
for arrivals after the first forced wait.

Take 65,536 independent targets. Each of 255 turns changes 40;
another 40 boundary values can be installed per turn. Give the
grant 2,560 B including 64 B common, one byte per tile and three
per override. Compare widths at the same placement:

| Workload · tile width | Earliest switch copies | Offline minimum copies | Online turns before wait / 255 |
|---|---:|---:|---:|
| Same hot 40 · 32 | 24 | 0 | 255 |
| Consecutive · 32 | 3,072 | 2,635 | 255 |
| Consecutive · 1,024 | 10,000 | 9,030 | 20 |
| Bit reversed · 32 | 63,488 | 62,340 | 3 |
| Bit reversed · 1,024 | 65,472 | 60,342 | 20 |

The third row is an online scheduling failure, not proof that no
schedule can serve the prefix. The last two exceed even the entire
10,200-copy budget **for that encoding**. Bit reversal is easy to
undo if known: allowing one layout byte restores the 2,635 result
at width 32. This alone would be a poor reason to reject learning.

## Can a better code rescue arbitrary spread?

The [fixed-width adversary](../../crates/goals/tests/freeze_spread.rs)
does not assume tiles. Change `K = 10,200` distinct targets, 40 per
turn, in any balanced order among `N = 65,536`. Allow the encoder to
see the whole history and choose **any** message, even with 256 extra
bits beyond the entire 2,560 B allowance. All changing advice counts,
including a layout or model identifier. Require direct service for
any subsequent target and pin. The base answers are independent
uncoded values, each supplied at most once to C for this accounting.

Even **12,800** boundary copies do not suffice in the worst case.
For any fixed message let `m` be the number of targets ever routed
to C. Those must include every changed target. Each of the other
`m−K` targets costs one copy, so `m ≤ 23,000`.

1. If `m ≤ 15,360`, the ratio of possible changed sets to those
   covered by one message is at least `(N/m)^K > 2^21,250` since
   `(64/15)^12 > 2^25`. Already too many.
2. Otherwise the same ratio exceeds `2^15,300` since
   `N² > 8 × 23,000²`. At most 7,639 changed targets can switch
   early: the rest of the copies are spent on unchanged targets.
   For each fixed changed set, identify the early subset with `K`
   bits and give it eight bits per mismatch. That allows at most
   `2^(10,200 + 8 × 7,639)` assignments of first-change times.
3. There are more than `2^76,755` balanced assignments. The equal
   counts maximize the multinomial coefficient among at most
   `10,201^255` count vectors for `255^10,200` assignments. Use
   `255⁸ > 2⁶³` and `10,201 < 2¹⁴`. Combining both ratios needs
   more than `15,300 + 76,755 − 10,200 − 8 × 7,639 = 20,743`
   bits, exceeding the generous 20,736.

The conservative inequality stops ruling out 12,801 copies; it
does **not** prove that many suffice. The check also covered 459,270
small schedule/route/budget cases. This result does not rule out
choosing the pin or target before issuing a grant, contacting another
site, coded bases, or an independently paid routing service.

## Strong controls and capacity

The [structural screen](../../crates/goals/tests/freeze_cost.rs)
keeps all offers in the denominator. No option receives credit for
an installation that will only complete later.

* **Fixed AB** cannot accept the first change while A is absent.
  A **complete third copy** prepays 30,932,992 B for 65,536
  independent 472 B base values. C then needs no old data transfer
  during the outage.
* **Exact exceptions** fit 832 entries. In whole turns the two
  nonrepeating traces stop at 800 changes, deferring 9,400. Forty
  hot keys never overflow, but A would still need all 10,200 versions
  to restore history, not just the last forty.
* The **per-target directory** takes 65,536 bytes plus the common
  header. It can serve the entire trace without seeding values by
  attaching the right time to a routed request. It need not ship
  the table to every reader. It must still install, protect and
  query the correct table for the selected cut. We have not measured
  that cost or proved the directory can recover without a scan.

For the separate 256-way first-change family with independent
targets and as many fillers as necessary, any one message covers
at most `2^N × 256^r` histories if it can copy at most `r` values.
Choose the copied subset; every noncopied first change is fixed.
Covering `256^N` histories with `b` bits therefore requires
`r ≥ ceil((7N−b)/8)`. At 65,536 targets and 20,480 bits that is
54,784 values. This is **not** the 40-change schedule above.

If the boundary alone held 2 PB of live independent 472 B values,
this latter bound would imply about **1.75 PB** of copying in the
worst history. Even the first forty changes on forty different
tiles in the plain 2,496-tile scheme could require 32.05 TB of
old values. These are different conditional examples, not demands
on all 2 PB histories. We did not count historical versions as
live keys or borrow the urgent repair budget to make either fit.

## Split and return on local files

The [file check](../../crates/reference/tests/freeze_home.rs) used
the [reopened guarded fixture](../../crates/reference/tests/crossbar/history.rs).
Its known submission order put the boundary at main@12, side@12 and
**decision 22**. The next 30 decisions ended at main@32 and side@20.
The last read-only submission changed the answer for `rq/0036`
without changing either event head.

A and B held identical closed prefix files. Park A. Build B's
complete control, then [extract C's changes](../../crates/reference/tests/freeze_home/placement.rs)
from B using verified predecessor reads. Each snapshot contains
all current entries in one of 256 hashed slots, scoped separately to
main/private and entity/receipt. Version identity distinguishes
repeated values. The fixture explicitly materialized 25 inherited
rows to keep branch points local. A receipt binds branch, store,
base and intent; an unsuccessful request is not an event.

Every switch requires C to include the old winners that are **not**
replaced at that switch. Even one clock per slot is not one clock per
key. Different keys can collide. Deleting a required winner before
building the index produced a valid proof of an incorrect miss. The
admission check against B caught it. It compared **all** applicable
slot/pin combinations, not just positive results.

| Slots per tile | Overrides | Routing bytes¹ | Boundary values | Encoded seeds | C file |
|---|---:|---:|---:|---:|---:|
| 1 | 0 | 256 | 37 | 21,340 B | 193,381 B |
| 16 | 0 | 16 | 91 | 48,909 B | 239,206 B |
| 16 | 8 | 40 | 78 | 42,659 B | 228,676 B |
| 64 | 0 | 4 | 92 | 49,661 B | 239,959 B |

¹ Variable bytes only. The actual JSON manifests including roots
and scope were 1,092, 584, 650 and 557 B respectively. The eight
overrides were chosen offline to minimize early **slots**, not
serialized value bytes. The file size includes repeated snapshots.
B's extraction used 5,888 probes and 14,290,690 B of proofs and
data per layout to retrieve 115 changed rows plus base evidence.
The separate audit took 20,480 probes and 45.4–46.6 MB per layout.
This is deliberately expensive verification, not a proposal to scan
during every failover.

Return A and remove both B files. Reopen the selected A+C images
using the grant, not the writer's key map. Compare them to the
[ordinary store oracle](../../crates/reference/tests/freeze_home/oracle.rs).
Each pass matched 6,858 points, 74 outcome lookups, the pre-final
read-only miss and 162 live range predicates. The 52 original
intents matched and all changed intents differed. The reader made
10,389 logical bank contacts: one per point or ID and 64 per branch
cut for ranges, with three predicates sharing each of 54 scans.
These are not remote RPC measurements.

## Replacement has a separate bill

Suppose B is permanently gone and both A and C must end with a
complete copy. Let `D` be the original base, `S` the entire suffix
and `X` the boundary payload already copied. Even if every copied
byte can be reused, movement beyond the ordinary suffix writes is

`X + (D − X) + S = D + S`.

The sum is **35,747,392 B** for the 65,536-target screen:
30,932,992 B of base and 4,814,400 B of suffix. This holds even
when all updates hit the same forty targets, because old pins need
all versions. The clock scheme can change *when* copies are needed,
not eliminate this restoration. This equality is for independent
uncoded records on these two sites. It does not price a returning
intact B or a separately protected storage tier.

The [handback test](freeze-repair-protocol.md) kept both survivors.
Copy the 96,234 B prefix to C and the C file to A. Unlike the ideal
calculation this duplicates seed data. Depending on the layout,
the transfers wrote 289,615–336,193 B. File verification read four
times that amount, separately from construction, issuance and the
reads themselves. Withholding either transfer or substituting an
original file for its replacement blocked the switch. The old split
route worked until withdrawal. Both complete homes then independently
matched the same answers, and the stale grant refused.

This gives twelve passes (four layouts × split, restored A, restored C).
These are generated files on one machine, with an in-process fence,
trusted construction, temporary installation identities and an
already selected history. There was no concurrent admission of new
transactions, election, independent power failure, device test,
proof of erasure, search recovery or qualification. We do not infer
fresh authority, redundancy or eight-position takeover from a
successful split read.

**Decision:** stop the common pre-query grant as a general answer.
Keep first-change routing and exact exception handling as controls.
Change either the information available when routing a request or
where the base payload is durably protected. Charge both restoration
and access under the same failure schedule.
