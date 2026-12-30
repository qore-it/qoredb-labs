# Heddle: fit names and positions in nine lines

Labs `db19041f`, 2026-12-30. [Line Share](line-share.md) charged
24 B records in 32 B units. Here the scoped route supplies **exactly**
the high 32 bits, leaving a 12 B suffix and six-byte ordinal. A
four-slot tile needs nine 8 B lines. No overlapping bits, cross-record
coding or free advice. Permit arbitrary fragmentation within a tile.

* A name miss reads every line containing name bits, but not lines
  that carry only position bits. An isolated change touches every
  line with any part of that slot. Bound the tradeoff under perfect
  packing of a multiple of four slots, including extra incidence over
  the three-line minimum. Compare contiguous rows and separate lanes.
* Test this layout: four 8 B main name fragments; one line with
  the remaining 4+4 B for slots 0,1; two lines with the remaining
  name 4 B and position low 4 B for slots 2,3; two position-only
  lines pairing 6 B for slots 0,1 with high 2 B for 2,3 respectively.
  Check actual reads, writes, byte round trips, retained neighbors,
  alignment and a position wider than the short format. Show what
  the same promise costs if a whole tile's positions widen to 8 B.
* Verify small cases independently of the general proof, including
  edge counts, slack or nonuniform visits and the lower screen's
  limits. The weekly [Pitch](pitch.md) witness does not update slot
  zero in every leaf. Do not charge a uniform-visits bound to that
  trace. Only price the constructed layout there.

Prediction: mixed lines can keep three touches but cannot also give
the minimum possible scan at full density. Stop on a cross-slot
mutation, missing comparison bit or inconsistent bound. Emit
`QOREDB_HEDDLE`, `schema`, `protocol_sha256`, `synthetic:true`,
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false. Require identical debug/release JSON.
