# D067 · Push one immutable offer or fetch it at the voter?

Keep the [D066](owner-066.md) contract and [D063](finite-063.md) source.
Do not repeat the flush or polling trials. Change what reaches each
voter, not who decides. A current-term confirmation is per request
unless a closed group was actually submitted. An availability notice
cannot authorize a read, vote, ACK or discarded body.

## Model first

Give direct push and voter fetch the **same** compact confirmations,
single encoded Offer, checks, non-spinning service and indexed
publication. One voter is local and two are remote. One remote does
not reply. Compare loss **before** requesting a body with loss **after**
receiving and checking it. Do not give either path advance knowledge
of who will respond. No caching or lookup in another domain.

Retain the ten captured rows, four sustained loads, seven calendars,
both term distributions, four contexts and 20% reserve. Strengthen
each sustained row to a full later Guarded:2 sequence per decision
at its own offered rate and at least its original local work. Reserve
one source and three materializations of up to 65,536 B each beyond
the D066 stacks, descriptors and frames. Include the worst order rate
of each arm in the original cold allocation, not a different route
when the third voter fails late. Keep the two shared controls and
separate-ingress, common-cut and direct witnesses.

For each inspection charge two 64 B requests and one 160 B reply.
Keep all scalar confirmation bytes even for pending arrivals; only
the six shared turns disappear. For Offer reserve the larger indexed
record B for **each** delivered body, including a lost push. Push
sends `2 × (104 + B)` bytes. Fetch sends two notices, then `k × 104`
bytes of requests and `k × (104 + B)` bytes of data, k = 1 or 2.
Fetch adds one round trip. Charge each group separately, rounding up
at the link rate. Retain the Offer response and the Publish and
LearnRun calls and replies with 16 B correlation on each.

Price two source passes, one copy per destination (including local)
and two passes per checking voter. Charge the sum at 4, 8, 16 or
32 B/ns, not the fastest voter alone. Vary confirmation and write
round overhead independently at 500, 1,000 or 2,000 ns. Charge one
write overhead for each of the three write rounds and the extra fetch.
Add the D066 local work and caller turn. For CPU count these, the
passes and four times the round overhead; no continuous progress
workers. For elapsed time add wire, two flights per turn (500, 1,000,
1,500 or 2,000 ns each) and one protected step per decision (16,000,
32,000 or 646,641 ns). Check the last possible step and its failing
neighbour. Require the **same** price across early and late loss,
all required windows, CPU and cold work. Report scalar and pending
separately. A price is a prediction, not measured service.

## Smallest execution test

Stop before building if neither arm survives. Otherwise use one
generated genesis, two real Complete voters and a silent third slot.
Use the D065 InlineSeal caller, eight-position limit and full live
history oracle. Four repeats per Guarded, scalar Reply and pending
Reply. Rotate Resident, Push, FetchEarly and FetchLate through all
four positions. Resident is the matched unmodified logical transport.
Push sends before learning of loss; exercise late loss. In FetchEarly
the third destination never asks; in FetchLate it takes and checks
the body but returns no vote. The logical trace records every
attempted destination even if no body crossed that boundary.

Use a trusted local transport. Bind session, sequence, config, term,
member and operation. A notice adds length and digest of the one
encoded Offer call, including origin, mode and inputs. Reconstruct
the exact packet at each receiver. Hold the source until terminal
results, including absence. Challenge cancellation, delayed access,
reuse, changed body, higher term and policy. Do not reuse a read
confirmation, revive discarded authority or forget an acceptance.

Record the compact traffic independently of the logical trace.
Check the same selected records, reads, authorization, delivery,
all prefixes and retries before and after restart. Count first
and later windows separately; keep all timings. Charge preparation
and receiver work as well as the live through-drain interval.
This is not a measured remote transport, independent storage or a
timing qualification. Stop on changed semantics or unpaid work.
Prefer push on equivalence. Do not train if even free choice between
the measured alternatives cannot cover the deficit.
