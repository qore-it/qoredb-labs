# Ingress 021 — when is the last necessary fact available?

Freeze before implementation. [Profile](ingress-plan.json) SHA-256
`666964a7bbf268fde6b016e266f910a2766c4d3571483c26651d6d6bd1901fe2`.
Generated material and verified 017, 019 and 020 artifacts only.
Keep the [contract](../contract.md), distinct outcomes, external
choices, eight-position recovery control and uncompressed useful rate.
No local CPU result proves independent durability.

## Admission

In [Prefix 020](prefix-020.md) State case 190 required **13,896 ns**
per 100,000-byte bulk preparation before reserve, across two bursts.
Even the best whole-body coordinator dispatch took 22,044 ns; the
fastest issuer expectation took 42,576 ns. Do not optimize that
queue. Change where the work starts and who must learn the result.
If the identity is unknown until receipt, authorizing a digest at
time zero silently gives the publisher information it cannot have.
If only the hash is known, the body and exact posting still need
protection. Neither a quorum of unbound storage receipts nor a
digest of an incomplete projection is an accepted transaction.

**Prediction.** Simultaneous issuer and owner processing can hide
all but the final piece of independent checking. An issuer round
trip can still dominate. Owner-local conditional acceptance and an
equally pipelined log with the same conditional entry should have
the same prerequisite depth. Previously verified, pinned objects
can change the critical path, but not the lifetime byte obligation
or the timing of an external client's choice.

## Fixed graph and stopping tests

Three trusted processing sites: issuer I and two required live
owners A and B, with no useful third vote before takeover. Each
owner independently retains a complete version. In every arm the
actual irreversible shared step **still costs 32 µs before reserve**
and begins no earlier than readiness at both owners. It includes
selection, proof exchange, application and durable closure. Estimate
required pre-step propagation separately; don't present a measured
RPC or amortize required proofs over unrelated requests. Check even
the best case where persistent work through assembly is fully
hidden. No node may serve from that alone.

For `k` = 4, 8, 16 or 32 parallel stripes, split each into 1, 5 or
25 equal pieces. On each path the assumed byte rate is 1 GB/s,
requiring separate parallel paths at the source and **both** owners.
Source availability of piece `j` (one-based) is `j × bytes` ns;
add 0 or 1,000 ns to only the very last piece of the last stripe.
An owner receives that same stream one propagation `L` later
via optimistic cut-through duplication. A worker is serialized
within each stripe. After a piece arrives it costs `ceil(bytes/2)
+ 32` ns to hash and summarize, 128 ns to finalize after the last
piece. Reduce adjacent summaries over a balanced binary tree, 128 ns
per level, parallel pairs. Pay 160 ns for the binding check at the
end of each arm. Nominal CPU rates are deliberately favorable
hypotheses. Test `L` = 0, 250, 1,000 and 5,000 ns and solve for the
largest tolerable integer `L` with a causal witness or a zero-delay
counterexample. At eight stripes, 25 pieces and no skew the
unmeasured owner cost before propagation is 13,454 ns: the
one-way allowance is only **442 ns**.

| Arm | Dependency before the common step |
|---|---|
| Serial | Give a single late issuer an optimistic 50,000 ns minimum for its 100 KB scan from time zero, also wait for actual last source bytes. Send its permission one hop; require both streamed owner roots. |
| Joined | Stream at I, A and B. Only **compact** completed roots from the owners travel to I. After comparison send the matching permission to both owners. The extra path is two flights, not a serial publisher rescan. |
| Log | Equally capable ordered log: distribute a conditional entry and compare the streamed issuer root at each owner after one hop. |
| Local | Same late issuer stream and predicates as Log, with owner-local conditional state. No reply or vote on behalf of an absent owner. |
| Known | Only the expected root is available at zero. Still transfer and check every owner byte. Charge earlier issuance separately. |
| Resident | Pinned immutable copies and checked indexes already present at both owners. Rebind against the present policy, generation and order. Charge one flight, three 64 B summaries at 1 GB/s and the same 160 ns. Report the full Local work required beforehand. Not eligible for newly supplied bytes. |

These are separate origin contracts. Earlier stages of Known and
Resident must be funded by real earlier availability. Require a
prior frame for the Resident cache: charge a full additional frame
of replicated bulk bodies while waiting, bound the staging time
against that frame and deny credit on a changed generation. Don't
give early identity or a retained copy to a client who doesn't
have it. Keep the occupied worker, transferable bytes, receipt
fan-out and parallel lanes visible. Charge a 64 B summary for
each leaf and reduction node at each of three sites. Debit three
roots per pending bulk request and one reusable non-root workspace
against the original megabyte. For storage interference add a
read and a write of each owner summary per bulk to the 019
shared pool and the extra rate to the busiest source and target.
The existing per-position metadata must cover the selected digest.
Also report how much traffic/working memory the issuer needs.

For each release graph, independently verify that no alternative
can reach the sink with a mandatory evidence node withheld, even
on a slower route. Challenge a bypass, missing final piece,
substituted root, expired grant and one surviving owner. Verify
the sensitivity boundaries with separate service arithmetic.
Compare the 48 primary State and 64 earlier transfer calendars
using Pipeline, Mixed and Turn, the same release barriers and
worker reservation as Prefix 020. Check the exact largest bulk
price for each new memory debit, using forward search and separate
reverse feasibility. Check the causal Fill rule on Pipeline. Join
the primary prices to their own Array8 uniform rows for raw and
Blend, full and throttled link, at both 2 and 10 PB. Count the
eligibility of the physical topology separately. These joins do
not qualify an eight-site deployment or a thirty-two-path machine.

## Content, placement and observation

Use a bounded literal posting: count **all overlapping occurrences**
of the three bytes `aba` in one exact ordered version. Fully
independent of the value generator, compare merged answers with a
direct whole-body scan. Include seam-only matches, overlaps,
one-byte inputs, every split of short strings and different chunk
boundaries. Bind immutable object, generation, exact interval,
content and projection; activation separately binds actor, policy,
order, retry and predecessor. No result for a missing packet or
withdrawn version masquerades as a search miss. This is not
general text indexing.

1. Measure **one** preposted local CPU trial with independent issuer
   and owner copies. Use 8 and 16 stripes, 1 and 25 pieces per stripe,
   one warmup then 31 generations per combination in rotating order.
   Make source and both owner inputs unusable to each worker until
   their scheduled availability (zero propagation and zero skew).
   Pre-create workers. Time from the common origin, including late
   starts, every update, reduction and final checks. Record the
   issuer root, each owner completion and both local comparisons;
   check the central compact-root control on the same arrivals.
   Include an independently timed current binding of already
   verified roots and price the earlier issuance and owner work.
   Retain raw chronology; no reruns to improve it. Negative data
   controls are separate from timed frames. Neither adding the
   modeled transfer duration again nor subtracting a late wake-up
   is justified. Compare observed readiness and readiness with
   the 160 ns binding debit against the earlier bound.
2. On disk, test Joined, Local and Resident. Use real checked bytes,
   postings and current authorization. Interrupt assembly, readiness
   before votes, one acceptance, both acceptances, and uncertain
   reply. Retire an owner, recover with a blank reserve, interrupt
   that recovery and retire the original survivor. A chosen outcome
   or reachable external reply must remain available from complete
   protected evidence. Show what happens when the surviving record
   is a single ambiguous vote and when it is only staged data. Never
   count a missing voter as a rejection. Exercise incomplete, corrupt,
   duplicate, foreign, stale and late contributions, wrong index
   coverage even when rehashed, a private cut, stale authorization,
   changed retry, and a second interruption. Recheck commitments
   before installing and before trusting a negative. Charge all
   required reconstruction and record physical work. No vote,
   private output or expected-history oracle may fabricate bytes.

**Stop** on a lost exposed result, illegal early evidence, false
negative, unjustified overlap or uncharged mandatory work. Reject
a universal speed claim on any required miss. If the strongest
log can use the same protocol, keep it as a control. No predictor
can manufacture a missing fact; no training on these synthetic
labels. Reopen the architecture if a different origin or verified
topology can change the critical bound, not on a faster average.
