# Can silence be verified without sending every decision everywhere?

Freeze before evaluation. Keep the [contract](../contract.md), the
[resident control](resident-protocol.md) and the
[two failures of local evidence](crossbar.md#two-ways-an-apparently-valid-answer-was-wrong).
This is a selective delivery experiment **after** authority has chosen
a decision. It does not replace application by a voting majority, elect
a publisher, attest a device, authorize a caller or relax the eight
position recovery bound. Use generated cases only.

## Competing placements of progress

* Deliver the whole ordered stream to every owner. Alternatively, give
  a transactional copy-on-write directory the last affected decision
  per owner, one tree update over the union of changed paths, and a
  directly available proof to the reader. Give an exact vector the same
  information without proofs. Give a known-target read a personalized
  tail at the fence. Do not force it to pay for a late choice.
* Give an in-path sequencer a stronger alternative: route the query
  behind all prior effects on the owner's ordered stream, or attach
  the latest necessary ordinal in flight. Charge the routing authority
  per target, not a second network round by definition. If it reaches
  the same decision more simply, keep it.
* **Reverse the directory for late readers.** Maintain a list only
  of outstanding installations. A decision atomically advances each
  affected stream's obligation to that decision's ordinal. Coalesce
  same-owner effects. Include a checked link to the previous affected
  position. Remove an obligation only upon a cumulative receipt for
  the exact current tail from its live incarnation. Include the list
  in a common grant *before* the reader knows the target. A trusted
  monotone holder missing from the list has already applied everything
  required. A listed one must show the required prefix, even if its
  return receipt was lost. Omission is not safe after rollback.

The comparison borrows [progress by outstanding work](https://microsoft.com/en-us/research/wp-content/uploads/2013/11/naiad_sosp2013.pdf)
and [log matching](https://raft.github.io/raft.pdf). Neither makes
arbitrary relevance sets complete. Treat ordering, the exact change
set, unforgeable messages and a current independent fence as inputs.
Give every design the same owner-side execution and caller-verified
retries. A cache hit, digest or sequence number alone is not authority.

## Experiments and falsifiers

1. Exhibit two histories for each of a withheld write, conflicting
   request, empty-range invalidation and policy change. Make the
   unnotified owner's observation identical. Require a distinguishing
   grant or refusal. Include private divergence, a pin, movement with
   a delayed receipt, an idle stream, a missing participant and stale
   generations. A policy change must invalidate old permission even at
   an old data cut. Never disclose a partial transaction or range.
2. Cross every nonempty affected subset of three owners over four
   consecutive positions, every delivered local prefix and every
   cumulative acknowledgement prefix of it. Ask about an owner only
   after issuing the grant. Compare with complete ordered application,
   a directory and an in-order marker. Challenge reordered, duplicate,
   omitted and misdirected messages, including a missing interior step.
   Require exact exposure iff coverage holds for a permitted live
   owner. Count refusals, not just successes. Model losing volatile
   delivery evidence at takeover; use a verified installed checkpoint
   plus at most eight distinct selected positions. Refuse a ninth,
   stale or incomplete recovery. Charge restoring the checkpoint.
3. Independently bound common messages when a verified base is followed
   by up to H compulsory touches per owner. Use H=1,2,4 for four owners
   and all sparsity limits. Require exact classification even when
   delivery succeeded but confirmation lagged. Contrast a dirty bit
   with an exact outstanding tail. No general lower bound on a reader
   that can consult a directory or wait for a marker.
4. Use the reopened ordinary [branched fixture](../../crates/reference/tests/crossbar/history.rs).
   Count every submission including conflicts and read-only results.
   Route by actual receipt and event owners. Compare points at pinned
   cuts, retries, misses and a range with authoritative results. Delay
   each affected stream before and after installation. Show that a
   missing projection cannot authorize an old answer at the new cut.
5. Model 256, 4,096 and 65,536 owners. Publish five effects to rotating
   owners, the same hot five, or one stalled owner and four rotating
   peers. Test immediate, 1, 8, 50 position and missing confirmations
   over two passes (twice the owner count divided by five, rounded
   up). Issue a grant per position after that turn's returns. Charge
   64 B for scope, cut and authentication, 10 B per exception or
   confirmation (two-byte owner and eight-byte ordinal), eight-byte
   predecessor links, the exact tail table and all grants. Include the
   directory proof, changed tree nodes, a personalized marker and full
   dissemination. Do not pretend these byte floors include RPCs.
6. Stage one grant separately in the [resident](resident-history.md)
   hot allowance: 65,536 − 62,464 − 512 = 2,560 B. At 16 GB/s the
   earlier 8,096 B zero-extra-service ceiling less the observed 5,351 B
   point leaves at most 2,745 B of combined transfer headroom under
   that price. Check both neighbours and count every overrun. Project
   retained links, return traffic and replacement at 2 PB for the
   earlier five/eight four-value writes per eight submissions, 472 B
   per value. Keep authorization, failure, repair, search and all
   other costs outstanding. These are necessary screens, not timings.

Predict direct late reads with only changed-owner delivery, and less
common evidence than a full vector when outstanding work is sparse.
Expect loss of that advantage under prolonged delayed installation.
Stop on any false exposure. Do not promote a design on header size
alone, or tune the codec if an ordinary routed marker suffices. Keep
the physical and joint G01–G09 gates unchanged.
