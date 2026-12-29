# Keep the history in place when the writers change

**Decision: retain a conditional architecture, not a new serving path.**
A worker need not own a local copy of every predecessor if it can
directly use the surviving, already installed records. In the bounded
recovery model this kept the unresolved tail within eight positions,
even when no site held the entire selected chain. Access to the records
then became critical. One logical request to the holder for a known
window could return both the directory and a checked input where two
caller round trips missed the model budget. That is **not** evidence of
higher measured throughput or a qualified implementation.

[Original test](resident-protocol.md) · [Follow-up](resident-contact-protocol.md) ·
[Replay](resident-replay.md) · [Original physical control](protection-077.md)

## The change to authority

Keep the indexed outcome append. Instead of transferring and durably
installing the previous window on a returning voter before it can vote,
leave its immutable contents, decision index and retry evidence at the
original sites. Make the **installed record itself** addressable to
different executors. A successful read does not constitute a vote.
The current ballot must still protect the actual new choice at two
sites, followed by matching application on two. No speculative ACK.

For example, let A+B, B+C, A+C successively accept three windows.
Lose B and all volatile state. A holds the first window, C the second,
and both the last. Neither has a complete local history. A successor
acceptance carries the previous selection proof, including term, value,
scope and responding pair. Walk back from a terminal proof or the
highest visible last acceptance. Check each predecessor against its
named surviving signers. A tail without a surviving seal requires fresh
adoption even if it was acknowledged before the crash. Never serve it
on the strength of those recovery instructions.

This joins [direct mounting](mount-order.md), [proof carry](native-071.md)
and [changing responders](causal-072.md). It changes the physical
availability assumption behind predecessor installation. It does not
contradict the earlier result that **missing** the parent and adopting
the child can cost 16 positions. The old state must be usable *without*
reinstalling those positions. A network copy followed by reconstruction
is still a transfer. Shared-storage systems already separate compute
and storage; the [prior work](resident-protocol.md#competing-architectures)
is a control, not evidence of novelty or performance here.

## Challenge the loss boundary

The [model](../../crates/goals/src/synthesis/resident.rs) sees two
surviving fenced inventories, not the generator's chosen history.
The [test](../../crates/goals/tests/resident.rs) crosses 27 ordered
response-pair schedules, eight content paths, 27 combinations of
missing, rival and late records, two vote orders, seven interruption
points in the third window and three survivor pairs.

| Observation | Result |
|---|---:|
| Total survivor observations | 244,944 |
| Current quorum chosen / live ACK eligible | 174,960 / 104,976 |
| Terminal proof visible / one tail requiring adoption | 58,320 / 186,624 |
| Visible terminal proof with no signer common to all windows | 12,960 |
| Older rival to adopt before the new choice was forced | 11,664 |
| Maximum recovery union with direct access | 8 |
| Local-only **without** predecessor installation: over eight / maximum | 186,624 / 24 |
| Remove one directed route: direct access lost / cases | 272,160 / 489,888 |
| Of those route removals, union above eight | 220,320 |
| Remove all access to selected images | 244,944 unavailable |

These are enumerated cases, **not probabilities**. The local-only
negative control omits the work the original append actually performs.
`direct` describes access to selected windows only. Pending recovery
includes a possible fetch of the same eight positions once, not a
second eight. Eligibility in a live term additionally requires the
matching application receipts that disappear at restart.

For `2f+1` sites, suppose any `f+1` can write and any `f+1` can survive.
For any two distinct sites R and S, choose a survivor set containing
both and a write majority consisting of S and all `f` non-survivors.
R must be able to use S. This requires **all directed pairs of logical
reachability** if no other copies are promised. It does not require a
physical cable per pair. The exhaustive check covers 3, 5, 7 and 9
sites. Adding voters is not free scaling. A cached root does not keep
its last holder alive or restore redundancy after permanent media loss.

The histories assume authentic, complete inventories, legal fenced
ballots and a known base. A torn write is not durable. No directory
service, authentication, election, general partition liveness or
power-loss survival was implemented. The model checks a bounded
selection rule, not those preconditions.

## What the retained bytes actually answered

The [file check](../../crates/reference/tests/mount_prefix.rs) used four
existing adaptive D071 files: Guarded and Reply, members 0 and 1. Full
offline admission checked **298,984 B** against the pinned report and
decoded the inputs. The lookup side got bound file handles, the domain,
and a logical locator per window (8-byte offset and 64 ASCII digest
bytes), not copied keys or outcomes. The two mixed paths per shape
alternated physical sources at each window. They did **not** turn two
files into a third voter. The original membership stayed fixed.

Twelve 4,096 B directory reads sufficed for the tested key sets,
25,500 empty-range comparisons and 2,500 request lookups across
prefixes, including absences. Each three-window view required **three**
directories. The 96 actual request bodies required another 211,622 B.
Directory-only evidence cannot return the payload, authorize a retry
or establish that earlier windows are irrelevant. These files have
unique keys and fixed policy. They are not general overwrite, branch
or ranked-query coverage.

**Follow-up on the exposed inputs.** Rather than ask for a directory
and then request a byte range, send a request ID and selected window
to the bank. The [bank function](../../crates/reference/tests/mount_prefix/contact.rs)
reads the directory and the indicated input locally. The receiver
independently verifies the returned directory, request ID, length,
body digest, position and recorded verdict. The largest reply was
**6,525 B** versus **22,950 B** to cover the largest contiguous span
from the start of the page. All 96 hits matched. Twelve misses within
one window were hits elsewhere. All 576 altered replies or contexts
were refused. This was a function call over retained files, not an RPC
measurement. It still takes two dependent local reads for a hit.

## Can the dependency change an absolute gate?

The [budget](../../crates/goals/tests/resident_budget.rs) reconstructs
all 56 D076 outcome rows from [D078's inventory](intervals-078-rows.json),
not selected favourable intervals. The original free-byte boundary is
8,669 ns per protected start; 8,670 misses. Keep the vote and the seal
every third and last decision. At 12,563 decisions this removes at most
12,563 of 29,314 protected starts, leaving **16,751**, before paying
for access. Also remove the previous transfer and traversal from the
[original prices](../../crates/goals/src/tournament/obligations/price.rs):
5,919 ns elapsed and 3,920 ns CPU per decision. Change nothing else
in the common work.

Keep protected starts at 16,000 ns. For one contact returning `B`
bytes charge 512 control bytes, a 1,500 ns round, wire at 100 Gbit/s,
two traversals of `B+512` at 32 B/ns and byte service at the indicated
rate. Round each up. Add `x` ns for remaining service. Charge 2,000 ns
CPU, the traversals and twice byte service plus twice `x`. Add byte
service and `x` to peak device occupation. Require the 800 ms peak
and four-context CPU limits. Count both local transfers separately
even when there is only one reply.

| Required access | At 16 GB/s | At 32 GB/s |
|---|---:|---:|
| One directory | 821 ns | 1,738 ns |
| Directory then a second directory | fails at zero | fails at zero |
| Directory then largest observed input | fails at zero | fails at zero |
| One contiguous return through the last requested byte | fails at zero | fails at zero |
| One bank return, directory + largest observed input | **323 ns** | **1,316 ns** |
| Oracle already knowing both addresses, one scatter request | 323 ns | 1,316 ns |
| Whole 30,720 B predecessor | fails at zero | fails at zero |

These are the **maximum unpriced nanoseconds**, not measured latencies.
One extra nanosecond fails at each reported limit. The bank allowance
must cover *both* local access startups, lookup, extra verification,
queuing, routing and anything else not already paid. If even one lookup
needs the same 16 µs startup as a protected write, no tested real-read
path fits. At 8 GB/s even zero extra latency allows only 304 payload
bytes in one contact. A bandwidth-only ideal or a no-read diagnostic
is not an eligible system. The two-directory free-byte clock alone
permits 249 ns per contact but exceeds the original fixed CPU allowance.

The screen assumes the former 30,720 B receive workspace is reusable
and preserves the 65,536 B hot cap. No saving from the cold calendar
or from eliminating support work is claimed. The earlier seven
calendars are **not** a new price for the changed placement. The
locator count alone matters: one 72 B locator per 9,440–15,104 logical
bytes at 2 PB would take roughly **9.5–15.3 TB** before redundancy,
if those fixture widths persisted. That is a planning example, not
a proposed resident memory allocation.

## Where to stop

Stop transferring whole predecessors on the proposed route. Do not
replace the control or claim the architecture fits. The favourable
case presupposes a known window. If locating that window adds a
dependent directory round, or a broad predicate needs all its input,
the saving can disappear. The next core question is whether a growing
history can **prove where to look, including absence**, without a
serial global directory or a fresh lookup per generation. Include
every routing update and rebuild, missing locations, overwritten
keys, old cuts, changing permission, branch divergence and erasure.
Hot contention, multi-PB renewal, automatic policy and whole-system
cost remain requirements on the same service.
