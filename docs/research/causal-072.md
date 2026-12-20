# D072 · Move input work before acceptance, not the decision

**Early construction saved work without changing the selected
records. It did not rescue the complete path.** Median voter
construction time fell 28.8%. All 432 matched early/late voter
frames were byte-identical. Just 69 of 144 matched later windows
finished sooner, and **none of 576 live windows met its budget**.

[Plan](causal-plan.json) · [Protocol](causal-protocol.md) ·
[Sources](causal-sources.md) · [Measurement boundaries](causal-evidence.md) ·
[Replay](causal-replay.md) · [Decision](causal-072.json) ·
[Checks](../verification.md#causal-construction-and-changing-responders--2026-12-20)

## The dangerous handoff is before the first vote

Rotate the two responders within a fixed configuration of three.
One stays, one leaves, one joins a window behind. The leaver may
have a lone acceptance for a different successor. The
[generator](../../crates/goals/src/convergence/causal/handoff.rs)
crosses six changes of pair, both orders of the next two votes, two
parents, two continuations and the presence of that rival. Interrupt
each of the 96 cases at nine cuts and consult each surviving pair.

| Joining voter finishes installing the parent | Recovered | Unavailable | Failures after voting starts | Peak post-vote positions |
|---|---:|---:|---:|---:|
| Before either vote | 2,544 | 48 | 0 | 8 |
| Between the votes | 2,280 | 312 | 216 | 16 |
| After both votes | 1,776 | 816 | 720 | 16 |
| Never | 624 | 1,968 | 1,872 | 16 |

An old acceptance on the leaver and eight missing positions on
the joiner can already make recovery impossible **at entry**. The
48 cases are counted, not waived. After transfer, fetching and
adopting the same eight count once. Missing the parent and needing
the successor count separately. Even having the up-to-date voter
vote first is insufficient if it fails before transfer completes.
Fences are unavailability, not evidence of successful recovery.

With A and B surviving and C lost, A can hold value 2 and B value
1 in two different histories. Either A and C chose 2 in the newer
term or B and C chose 1. Dropping term makes their observations
identical. Of eight projections of parent, term and value, only
keeping all three distinguished every incompatible result among
1,440 forced majority cases. This is not a claim about arbitrary
membership changes or minimal byte encoding.

The [engine test](../../crates/engine/src/quorum/tests/causal/intersection.rs)
exercised all six changes on actual Complete stores. It left a
full competing acceptance at the old voter, completed catch-up,
lost learning on the new pair and reopened without the common
member. The newer run was adopted, retries returned the original
outcomes, and the feed contained no abandoned writes. The real
protocol, not the model, elected the leader.

## A single conditional price

Charge one complete handoff **per decision**: 31,232 B on the
wire, two flights, a round overhead, 61,440 pass-bytes and a durable
local stage. The extra 392,367,616 B/s raises the ordering and
hot-repair reservation to **1,083,273,391 B/s**. The 50 Gbit/s
route fails growth on ingress even at 300% provision. Two fixed
combiners at 100 Gbit/s still first fit all seven calendars at
297% on all three allocation points. At 296% branch drift exceeds
pool service. This prices transfer of the application record,
not election delays, partition duration or hardware availability.

Keep the D071 final seal every three decisions, rounded up, and
the 20% reserve. Complete and private installation fail even at
their optimistic prices. Merely rebuilding a fused record also
fails. Only the proposed shared traversal at **100 Gbit/s, 32 B/ns,
500 ns flight and 500 ns round work**, with a 16 µs protected vote
and 1 µs local stages, passes for scalar and Guarded across both
losses. The pending caller has the same single fit. The common
local ceiling is 1,248 ns; 1,249 fails. No 32 µs vote passes.

On the binding sustained row, the model leaves 4,167,118 ns over
12,563 decisions, about **332 ns per decision**. One extra pass
over even one 16,384 B body at 32 B/ns costs 512 ns. The joint
price depends on actually avoiding duplicate traversal and the
separate ledger representation. The timing run does not assume
either saving for free.

## What moved

The [streaming builder](../../crates/engine/src/quorum/indexed/record.rs)
emits canonical JSON chunks into the padded record while feeding
the entry and body digest states. The two hash computations still
run. It also examines supplied typed writes, retaining lengths
and distinct normalized term signatures privately per input. The
current parent is known at Offer, but its final continuation and
verdict are **not** assumed. Recheck and durable acceptance still
precede [selection](../../crates/engine/src/quorum/indexed/native/prepare.rs).
Only committed groups contribute keys, corpus statistics or filters.
The final widths still depend on the actual selected set.

Late construction instead decodes and verifies every bound input
before building the same metadata. For each policy and both voters
across the 24 histories of one arm, early construction avoided
reparsing **2,598,336 B** at this step. It also prepared 75,520 B
of text (4,800 tokens) that did not commit. Accepted input is
still checked at application. No estimate of skipped memory traffic
or CPU is derived by subtracting the transcript lengths.

Both arms construct the same D071 envelope at binding and export
only selected records after application. The separate export and
reopen are diagnostics. The original Complete ledger, authorization,
materialized view, passive evidence and drain are present in **all**
live cases. The two timed voters are 0 and 1, with voter 2 silent.
The changing-pair tests above are distinct from these timings.

## Matched results

Eight repeats per treatment and caller, rotating through every
execution position. The first window is reported separately in
the receipt. For each later window take the slower **per-voter sum**
of stage, bind and activation, not a sum of unrelated maxima.
Medians in ns, 48 later pairs per policy:

| Policy | Late construction | Early construction | Early construction wins | Through-read wins | Complete wins |
|---|---:|---:|---:|---:|---:|
| Scan | 265,096 | 155,767 | 48 | 25 | 25 |
| Fixed 16 | 380,830.5 | 261,401.5 | 43 | 18 | 21 |
| Adaptive | 390,397 | 292,003.5 | 44 | 26 | 23 |

Pooled across 144 pairs, early won **4** stage intervals and
**144** binding intervals. Construction fell from 349,107.5 to
248,581.5 ns. The median within-pair change was −111,332 ns for
construction but **+58,149.5 ns** for completion. A phase win and
a change in the pooled median are not a paired end-to-end win.

| Caller | Whole budget | Fastest early construction | Fastest local View + Observe + Follow | Fastest complete |
|---|---:|---:|---:|---:|
| Guarded | 75,520 | 111,042 | 123,723 | 27,346,744 |
| Sequential Reply | 120,832 | 132,746 | 722,292 | 37,872,144 |
| Pending Reply | 120,832 | 129,150 | 730,232 | 35,731,621 |

These are separate later-window minima. Read and complete columns
include all arms. Even without majority rounds, the fastest scalar
local View calls cost 517,906 ns and the fastest point plus Follow
196,795 ns. These include local transport and tracing, not just
database computation. No choice among the eight arms fixes the
gate. Do not train a selector or tune the digest loop.

The [campaign](../campaign.md) now tests whether one checked
representation can remain addressable from the caller through
the current reader, without rebuilding an object graph, weakening
the majority barrier or hiding verification off the clock.
