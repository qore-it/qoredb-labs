# D076 · What must a surviving voter remember?

**Two durable fragments let the final vote carry half the payload.
They do not make the complete decision cheaper.** With one responder
missing, the two protections together would have to finish in
**15,676 ns** rather than the joined control's **18,894 ns**. The split
also needs 4,992 B more hot space per voter than reserved. Neither is a
measured hardware capability.

Keep the joined log. Retain the generated recovery channels as tools
for studying different placements. Do **not** select a new engine,
assume a faster media service for small records or train on these cases.

[Protocol](choice-protocol.md) · [Plan](choice-plan.json) ·
[Research](choice-sources.md) · [Replay](choice-replay.md) ·
[Decision](choice-076.json)

## Why even the best prediction cannot remove the last force

Hold the complete protected prefix and the caller's read reply fixed.
Give every site both alternative bodies in advance. If only one
member learns the actual choice durably, the other two can survive
without it. They see exactly the same history whether the caller picked
A or B. The same collision exists if order is missing. No recovery rule
can always produce the right receipt, feed and state. The contents may
be old; the **selection** is new.

Under the fixed membership and no external durable decision witness,
at least two members must protect fresh evidence. They can act in
parallel, so this proves **one** unavoidable post-choice completion,
not two serial forces. The historical 646,641 ns paired persistence
step exceeds even the whole 120,832 ns Reply interval by 525,809 ns
and the 75,520 ns Guarded interval by 571,121 ns. This eliminates paths
using that service, not all storage technology. No flush trial repeated.

[Origin 015](origin-015.md) bounded the prefix that can remain unresolved.
Here the question is which **contents** every surviving pair needs
when it sees even one highest-term acceptance. A concurrent transfer
with no durable confirmation yet gives no protection at that cut.

## Synthesize a recovery rule from collisions

The [solver](../../crates/goals/src/tournament/choice/channels.rs)
accepts required answers and alternative observations. Connect two
histories if they require different answers but some permitted recovery
cannot tell them apart. Give connected histories different labels,
minimizing the alphabet by exhaustive coloring. The encoder must work
for **all** those observations; it cannot choose after seeing the loss.
For example, three observations that each conceal a different pair
of three histories each need only two labels in isolation, but the
single encoder needs three.

Take four payload states, two bits at a time. Each site can send any
partition of the states. Up to renaming, there are 15 partitions, so
3,375 triples. For every subset of completed writes and every voter,
intersect the usable fragments with the later survivors. The budget
is the **largest** vote width across all voters and masks with the
specified count. A single layout has to work across counts. The
[search](../../crates/goals/src/tournament/choice/frontier.rs) found
one attaining each column's separate lower bound simultaneously.

| Largest fragment per site | None confirmed | One | Two | Three |
|---|---:|---:|---:|---:|
| No payload | 2 | 2 | 2 | 2 |
| One bit | 2 | 2 | **1** | **0** |
| Two bits | 2 | 2 | 0 | 0 |
| Content blackout, any width | 2 | 2 | 2 | 2 |

These are **additional payload bits per two input bits**, not entire
records. Every acceptance still binds instance, order, parent, intent,
authority and coverage. The separate order bit could not be eliminated
by encoding all eight ordered outcomes jointly. No payload is signalled
by length, responder selection, timing or a supposedly free digest.

The discovered half-width table is `0011 / 0101 / 0110`: the two
input bits and their parity, a familiar construction, not a claim of
novel coding theory. Any two distinct outputs recover the pair.
If sites 0 and 1 confirmed, one can subsequently disappear. The vote
contains the complementary label that works with either survivor.
If all three confirmed, any two still suffice without vote payload.
Waiting for all three is not a two-responder guarantee.

**Paired and independent losses have different implications.** The
worst widths above coincide. With only site 0 ready and shared fate,
voter 0 knows its fragment survives whenever it does. Required widths
are `[1,2,2]`, versus `[2,2,2]` if a different storage site can fail.
A blackout **after** sealing a smaller vote can force a wait. An
encoder designed to tolerate blackout must retain the entire new value.
That test removes content fragments, not D075's primary-state backups.

## A byte bound beyond the small alphabet

With exactly two fragment confirmations, there are 36 independent
vote/storage survivor combinations with one acceptance and one usable
fragment. Let P and A be maximum payload bytes per staged site and
accepting voter. With no other informative channel, an arbitrary U-byte
string has `256^U` possible values. The two pieces offer at most
`256^(P+A)` observations, so **P + A ≥ U**. Losing one byte of capacity
leaves at least 256 possibilities sharing an observation in the worst
case. This is a fixed-width worst-case bound, not an entropy estimate
for any organization's data.

With the two original extents, shadow evidence and two new 256 B
bindings, the outcome control has room for only 2,560 staged payload
bytes. At U = 15,104 the vote still needs ≥12,544 payload bytes; at
9,440 it needs ≥6,880. The input seal leaves 2,304 B and needs at least
12,800 or 7,136 B respectively. With two confirmations, splitting
therefore cannot reduce the sum of maximum packet sizes: it adds at
least 512 B of binding. This does not rule out different physical
services or a genuinely smaller set of possible inputs.

## Reprice the whole path

Use the [D075](obligations-075.md) two-lane, independent-write control at
100 ns per predicate. Replace its body transport, rounded body-wire
group and protected step, not a discount on the whole path. Stage and
vote sizes below are per site for the larger tier, **including**
bindings. Limits are the joint effective device time in ns after all
other work. They do not forgive a space failure. Time for an overlapped
input vote is at least its 800 ns validation branch.

| Path | Stage B | Vote B | Outcome limit | Input limit | Outcome hot deficit B |
|---|---:|---:|---:|---:|---:|
| Joined full content | 0 | 24,576 | 18,894 | 17,817 | 0 |
| Prepared pair, hit | 30,464 | 9,729 | 8,560 | 7,483 | 27,648 |
| Prepared pair, miss | 30,464 | 24,832 | 4,691 | 3,614 | 27,648 |
| Half fragments, all ready | 7,808 | 9,728 | 17,907 | 16,830 | 4,992 |
| Half fragments, two ready | 7,808 | 17,280 | 15,676 | 14,599 | 4,992 |
| Half fragments, one ready | 7,808 | 24,832 | 14,036 | 12,959 | 4,992 |
| Full copies, two ready | 15,360 | 9,728 | 14,792 | 13,715 | 12,544 |
| Half fragments, tolerate blackout | 7,808 | 24,832 | 14,036 | 12,959 | 4,992 |

The joined log can use the same preparation and encoders. There is no
special staged advantage to withhold from it. **A menu hit does help
the individual caller** if the earlier stage is already paid: the
Reply allowance for the final outcome vote becomes 33,870 rather
than 32,520 ns. On a miss it falls to 27,679 ns. Both must pay for
preparation, unused copies and reclamation in steady service. The
binding interval remains `steady:0:1000` at late loss, not Reply.

All routes fit the conditional CPU budget and the 100 Gbit/s cold
calendars at 297%, not 296%. No 50 Gbit/s allocation passed. At 16 µs
per protection only the two direct controls fit time **and** hot space.
Even a free placement service cannot rescue a 16 µs final vote with
two half fragments: it is 324 ns too slow. All numbers are conditional.

## Evidence and limits

The [reference test](../../crates/reference/tests/tournament/choice.rs)
branched 15 real local histories from identical files. Two external
inputs produced the same reply, key, request ID, timestamps, size,
outcome and 64-byte tail, but different first halves. The old ACK
was set aside until retry after reopening with a different voter
isolated. A changed intent using the same request ID was refused.
Policy withdrawal exposed a crucial distinction before synthesis:
an unsubmitted `Forbidden` has no record; ordered `Policy` retains a
durable position and exact retry but emits no document. Neither earns
useful-payload credit.

Only the incumbent voted. The placement and interruption checks are
finite models of verified immutable evidence, not an election proof,
a new durable store or proof of physical erasure. See the
[verification record](../verification.md#post-choice-durable-evidence--2026-12-21).
No result qualifies a mandatory product check.
