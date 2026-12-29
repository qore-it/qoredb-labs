# Does one copy of each event support two direct addresses?

**Freeze before evaluating.** [Resident history](resident-history.md)
needed the window in advance. Remove that knowledge. Preserve one
selected order, all committed mutations, branch identities, exact
outcomes, prerequisites for ACK and protection after one site loss.
This is a Labs routing falsifier, not an alternative election or a
proposal to change the store. Use only generated histories.

## Competing architectures

* Give the [indexed append](protection-077.md) the same resident access
  and storage-side execution. Partition by request, or by entity. Give
  an exact directory or perfect prediction the right addresses for free
  as an **optimistic bound**. A real positive or negative answer needs
  coverage at the chosen cut, not just a correct hint. Include a stale
  hit and a stale miss. [XStore](https://www.usenix.org/system/files/osdi20-wei.pdf)
  checks a predicted leaf; [Minuet](https://arxiv.org/abs/1205.6699)
  shares a versioned tree. Neither removes the cost of current roots.
* Split the durability copies by query as in
  [Replex](https://www.usenix.org/system/files/conference/atc16/atc16_paper-tai.pdf).
  Lose either of two installed sites before repair. Charge the
  surviving site's scatter, not a second healthy copy. Compare separate
  covering placements **within** each survivor, sharing coincident
  bodies. Consider [INSTalytics](https://www.usenix.org/system/files/fast19-sivathanu.pdf)
  as a control for recovery-aware placement, not a transactional proof.
* **Cross the two addresses.** On each site store each event once at
  the intersection of a request row and an entity column. Execute at
  every bank on the specified line, in one logical wave. The caller
  holds a selected vector of roots, not a history-sized offset table.
  Count every contact, not just the number of waves. A balanced
  rectangular index has access to exactly the same operation.
* **Change what the reader needs.** Full committed input retrieval
  by ID is a deliberately strong challenge, not the retry contract.
  A retry already supplies the intent. Give *every* layout a separately
  addressed decision with a binding to the base and complete request.
  Check it against the caller's bytes without fetching events. Preserve
  full event recovery and ordered replay separately. Do not use this
  shortcut to answer an unknown payload, range or arbitrary predicate.

## Predictions and stopping rules

1. Assume one surviving site, uncoded independent equal-sized payloads,
   balanced banks and all request × entity combinations. For disjoint
   layouts test whether the product of worst line widths can be less
   than the bank count. Exhaust 4 × 4 over four equal banks modulo
   renaming. Check sparse support, failures and ideal duplication;
   vary the bank count through 256. Distinguish locating a body from
   proving its absence. Do not generalize to coded or correlated data.
2. Exercise 1 × 4, 2 × 2 and 4 × 1 against the **same** reopened ordinary
   store: 32 main writes and twelve private writes from main@8, guarded
   outcomes including conflict and read-only, reused IDs across owners,
   multi-key transactions, late times, overwrites, deletion and restore.
   Require exact latest and exact-version answers at old and current
   cuts (including inherited versions), outcome, changed-intent refusal,
   absent IDs and keys, complete transaction retrieval and ordered feed.
   Check all relevant banks using file-backed ordered predecessor proofs
   and selected bodies. No fallback to the oracle in the decoder.
3. Assume trusted complete construction and an independently pinned
   current generation, branch lineage and policy. Move the backing
   image; try prior roots, wrong branch, incomplete or changed replies,
   missing holders and revoked access, including a missing negative.
   Require exact results or explicit refusal; count refusals as lost
   service. Never equate a logical tombstone with physical erasure.
4. Predict a smaller worst scatter than either extreme for **full**
   retrieval but no advantage over a rectangular control. Test whether
   entity ownership plus intent verification can instead answer both
   a point and a retry with one bank **each**. Expose where ordered
   reads and publication now pay. Count bodies, roots, construction,
   fanout, local reads, proof and response bytes. Carry duplication,
   rebuild and update obligations to the 2 decimal PB floor as conditional
   arithmetic, not a measured service. G06–G07 still require exact
   secondary coverage and G01/G09 must fund renewal on the same history.
5. Stop on any incorrect exposure. Apply the existing
   [resident reservation](resident-contact-protocol.md), including
   2,000 ns fixed CPU per contact **before** traversals against 3,920 ns
   for replacing a predecessor transfer. Parallel replies do not refund
   aggregate CPU. A necessary failure suffices to stop; do not benchmark
   or tune a failing geometry. This is not a universal point-query SLO.
   A single call that survives this bound does not establish the other
   clocks, cold placement, repair, erasure, live visibility or safety.
