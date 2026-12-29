# One history for many applications: before measuring the verdict circuit

**Labs decision, 2026-12-29.** Start from the [contract](../contract.md),
not the last indexing result. DB2–3/VF1, G02/G03/G08. This is a
correctness and dependency experiment, not a persistence, timing or
release trial. Do not reopen the [physical gate](protection-077.md).

## Architecture choice

Consider a checkout that reserves inventory, records payment authority,
creates an order and makes it visible to shipping. Four private service
databases plus compensations are not the control: they do not guarantee
one indivisible result. Keep application-specific ownership, permissions
and views **inside** a single ordered domain. Unrelated organisations
share neither history nor observations. Compare at equal semantics:

| Organisation of truth | What could leave the foreground | Risk to the whole service |
|---|---|---|
| Partitioned transactional state plus a common closed feed | Most checks stay with their owners | Cross-owner predicates, stalled participants, closing holes, exact retries and handover still need coordination. |
| Joined indexed append with versioned views | Prepare bodies and overlap independent validation; derive secondary views from a recoverable log | A hot ordered validator or incomplete view can block service. This is the strongest existing control. |
| Preallocated rights and local consumption | Disjoint rights can authorize some writes without a shared counter | Not general for interactive choices, cross-owner absence and arbitrary version predicates. Transfers and the domain feed still need closure. |
| Compile the effects of possible **decisions**, not copies of database state | Compute both possible consequences of a contested earlier request privately. Resolve many later decisions by composing small interval tables. | Too many distinguishable effects, stale observations or expensive compilation. No change to external-choice, durability or application barriers. Give the joined append this compiler too. |

The last design is a hypothesis about execution. The prefix and live
text index remain a **read-path control**, not an answer to the write
question. For all designs require automatic management and durable
identity during renewal (G01), guarded interactive and read-only
decisions with the original acknowledgements (G02–03), versioned
shared roots and private forks (G04), permission-checked temporal,
range and exact ranked views at the selected cut (G05–07), one complete
transaction feed (G08), and paid projection, repair, erasure, training
and safe fallback costs (G09). No role gets to infer absence from
missing coverage or make a right durable by prediction.

## What changed relative to the controls

* [Earlier compilation](preorder.md) encoded owner states before the
  order was known. It still walked the chosen order, and independent
  local vetoes were wrong. Here fix a legal order of **closed** requests,
  after any external choices. Vary who must wait for whose verdict.
* [Escrow](https://cs.umb.edu/~poneil/EscrowTM.pdf) and
  [Doppel §§4, 5.6](https://pdos.csail.mit.edu/papers/doppel:osdi14.pdf)
  make specialised operations strong controls; do not assume that
  arbitrary guarded effects commute. [Epic §§3.2–3.3](https://www.usenix.org/system/files/osdi24-qian.pdf)
  motivates giving every control parallel version numbering. Assigning
  a number is not deciding which requests survive.
* [Parallel greedy MIS, Algorithm 2](https://jshun.csail.mit.edu/mis.pdf)
  already resolves independent local minima and their neighbours in
  parallel. Include that exact control. Do **not** randomise a required
  order or transfer a random-order depth bound. [Boolean-width](https://jatelle.github.io/bib/BTV11.pdf)
  motivates counting distinct unions of neighbourhoods across a cut.
  Neither graph idea is claimed as new. Test the combination with
  ordered, atomic guards, conflict priority and original receipts.

## Frozen model

At a single authorised parent, use valid fresh request IDs and ordinary
guarded puts, up to 64 closed requests. A bit names a **request slot**,
not a feed position. For each explicit condition and implicit write
check, give every arm the same (a) initial failure flag and (b) complete
set of earlier slots whose successful writes would invalidate the check.
This requires monotone invalidation at a fixed base. Reject self, later,
read-only and unknown dependencies. Do not guess a footprint or use this
for arbitrary predicates whose truth can be restored by another write.

For each contiguous half-window, enumerate the distinct unions of
blocked slots caused by **possible** earlier winners. Compute the
winning slots and their outgoing effects for each union. Join left to
right using one lookup in each child; only the root gets the true
empty exterior. Recover the first failing condition, then first failing
write, from the actual winners, **not** from a coalesced bit. Recover
checked-through and commit positions from preceding successful writers
only. Do not drop denied or read-only receipts.

Limit every table to 64 rows. On discovering a 65th distinct mask, stop
building that plan and use exact ordered validation for the entire
window. Charge failed work. No silent truncation. Count dependency edges,
boundary construction attempts, rows, logical table bytes and decision
depth; these are not time, actual memory usage or a parallel execution.

## Distinguishing cases and stopping rules

1. Independently interpret every forward conflict graph and every
   initial failure mask for lengths 1 through 5. Include a case where
   identical blocked sets conceal different first conflicts. Exercise
   malformed inputs, read-only requests and counter exhaustion.
   Check a multi-entity business history in all 24 orders, plus a
   width overflow, against the **ordinary durable engine**, including
   returned reasons, audited feed contents, reopen and retry. The
   compiler must not receive the engine's decisions. Stop on mismatch.
2. For 8, 16, 32 and 64 slots compare independent, all contending,
   predecessor path, sliding veto, nested ranges and paired crossings.
   Run each with no initial veto and with positions `i % 7 == 2`
   initially denied (zero-based). On the sliding case each odd request
   observes the preceding even one; each even request observes the odd
   positions in `[i/2, i)`. Nested second-half requests observe increasing
   prefixes of the first half. Crossings observe individual paired
   first-half positions. Keep every result.
3. Compare ordered validation, a bitset that skips already defeated
   requests, parallel greedy peeling and fixed chunks of 2, 4, 8 and
   16 with the **same** boundary compression. Give paths the known
   unary-function scan. For an optimistic decision-depth screen, count
   one per ordered decision, one per selected winner for skip, one per
   peeling round, `k + n/k − 1` for simultaneous k-slot chunk tables
   followed by ordered lookups, and one leaf plus **two dependent
   lookups per level** for the tree. Exclude identical final explanation
   and numbering work from all depths; disclose setup separately.
   A table plan must use ≤8n decision-row evaluations (charge k per
   direct chunk row) to count as a depth alternative. This is a
   structural discriminator, not a field SLO.
4. Predict a narrower decision path than the best applicable control
   on the unperturbed 64-slot sliding case, **not** on every graph.
   Expect exponential crossing pressure and require exact fallback.
   If the screening result disappears at eight positions, do not
   claim relief for the current eight-position takeover bound. Even
   success only reopens a question about charging setup and useful
   concurrency. Never count 64 private decisions as 64 durable ACKs.
