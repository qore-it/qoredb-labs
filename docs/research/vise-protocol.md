# Vise: can a feasible final assignment avoid correcting early hints?

Labs `08732f73`, 2026-12-30. [Rivet](rivet-protocol.md) with
irrevocable left/right hints, not unlimited addresses. Each distinct
ordered pair can live at either endpoint of its edge in a simple
bipartite graph. Capacity `b` members per endpoint. Any old hint
whose endpoint must change needs a correction, an answer rewrite or
some other paid representation. Count independently of the byte
encoding. [Thinnest](thinnest.md) only priced the first placement.

* Give every controller the same prefix of four disjoint complete
  `b` by `b` components. Reveal two indices out of four. Join the
  left sides of the two to the right sides of the other two with a
  complete bipartite suffix. No repeated name. Give the entire suffix
  and free rearrangement at revelation. Compare the minimum worst
  number of old decisions needing correction with a controller knowing
  the choice at the start. Include a policy witness, an averaging
  argument independent of a predictor, and adversarial and oblivious
  interpretations. Test small cases by exact enumeration and actual
  final assignments including capacities; include `b=28,36`.
* Separate correction count from rewrite traffic. For a sealed prefix
  among old names, put two offers from different gadgets in a
  chronological correction sector, other positions unrelated.
  Compare packed and separated orders. Bound worst touched sectors
  even against a free layout planner for the endpoint pages. State
  when the correction layout is fixed. Check small assignments and
  adjacent cuts. Account for an allowance to defer new placements,
  previously issued wide answers and exceptions; do not charge
  historical corrections as a weekly rate without a weekly witness.
* Scale using `H=15,560,640,000` pending and `T=7H` new names at
  2 and 10 decimal PB. Verify population and 128-bit namespace.
  Bind counts into [Ballast](ballast-protocol.md) without adding
  unrelated adverse cases. Compare with a third read or rewritten
  tape only where that service is charged.

Prediction: future feasibility cannot promise no corrections to
early hints. Stop training a chooser on this action set if even
optimal choices need a fallback. No general lower bound against
arbitrary handle codes, forecasts on a different distribution or
mutable logical addresses. Emit `QOREDB_VISE`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized` false. Require
byte-identical compact JSON in both profiles.
