# Can arbitrary page grouping evade a route or a rewrite?

Labs `bff20b5b`, 2026-12-30. Companion to [Shoal](shoal-protocol.md).
Grant even an offline algorithm permission to mix homes, choose every
page and rewrite selected members. Unlike [Run Labels](run-labels.md),
there is **no requirement to recover the arrival day**. Unlike
[Slot](slot.md), there is no global rank order. Compare against the
[static k-perfect page floor](folio.md) and a free unordered directory.

Take distinct opaque names arriving in equal cohorts, with a checkpoint
after each cohort. At most one cohort's worth of outcomes may remain
outside the cold index at each checkpoint. End on a drained cut.
First publication requires a sector output and every subsequent
replacement containing the member counts, even if it stays at the
same address. A name written only once must have waited at least
until the youngest member of its final page arrived. Assume cold
lookups name one logical page before consulting storage, coverage
is exact and no hidden channel supplies locations. Give the reader
the unordered set of names free in one relaxation.

* For fixed routing advice, count chronological assignments using
  the youngest age per page. Derive a conservative rewrite floor
  using the shared pending-name budget at all checkpoints and
  compare to immediate drain. Include full pages and state exactly
  what slack, adaptive probes or an overlay would change.
* Check independent exact small histories and the counting
  inequalities, including a member delayed across a boundary and
  a full-buffer schedule. Distinguish an optimal decoder from a
  necessary bound, and validate directed rounding on large counts.
* Use full equal days from the same 2/10 PB [model](slot.md),
  21 slots per page. Price one and four copies of the resident
  program, any history-dependent state included. Compare the
  implied cumulative output traffic to a levelized 180,100/s
  reference and the one-week shard-specific result. Do not charge
  all historical work to the last week. Show how constraints scale
  past the checkpoints. A weak or inconclusive bound is a result.

Prediction: even a free reordering inside pages cannot make both
resident advice and historical rewrite traffic vanish. Stop if the
bound fails a small counterexample or cannot discriminate; never
turn a cumulative bound into a deployment verdict. Emit a compact
`QOREDB_YOUNGEST` with schema, protocol SHA-256, `synthetic:true`,
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false. Check debug/release equality.
