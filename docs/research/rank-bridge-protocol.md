# A fixed prefix and a live suffix without a quiet instant

R5 with R4. [Post-ACK reuse](handoff-reuse.md) served position 3 when
the head was 65. Change the read dependency: freeze the prefix once
and index all subsequent changes independently. Do not retry the last
publication race. [Delta and Roots](branches-008.md) already account
for overrides; the question is whether a second independently indexed
suffix can join without scanning its 62 transactions at query time.
Keep the [ordinary semantics](../query-semantics.md).

* Build a generated ordinary store with a prefix through three
  transactions and at least 62 further transactions. Include an edit
  removing a hit, a tombstone, restore, empty live value, ties,
  a nonmatching change that affects an untouched score and multi-term
  conjunction. Check historical pins before, on and after the split.
  Check latest and all retained versions. Compare against the
  ordinary full indexed path and a separate uncovered authority
  scan. Include the eight-examination bounded scan of the tail.
* Materialize postings, supersession and exact corpus totals from the
  two disjoint parts. Do not give the reader a full candidate copy,
  an uncharged corpus scan or a pre-ranked answer. Account for suffix
  construction, invalidations, bytes, query work, page resume and
  recovery. Preserve whole transactions and exact request outcomes.
  Check the merged ranks, identities, bodies, all score components
  and order across page boundaries before and after reopening.
* Deliberately merge independently ranked lists or reuse the old
  totals. Exhibit a wrong answer, not just a cost estimate. Challenge
  a gap, stale suffix, wrong boundary and suppressed old hit. Missing
  coverage must refuse, never answer at an older head. Exercise
  selective and dense postings with small and adequate work limits.
  Compare a late publication to a pin chosen before the change.

**Prediction:** a checked composite can serve a selective request
without visiting every intervening transaction, but merging local
winners is insufficient. Stop on disagreement, hidden scans,
unaccounted recovery or no paid improvement over a covered index.
This is a single-host semantics and logical work test, not a writer
latency test. No production change, general branch, recovery-time,
freshness under concurrent service or deployment claim. Keep measured
file/read counts separate from the [common planning bill](folio-service.md).
