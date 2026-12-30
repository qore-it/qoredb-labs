# Pitch: vacancy spacing and the next burst

Labs `36c60c4e`, 2026-12-30. Freeze [Shuttle](shuttle-protocol.md)'s
radius rule. At capacity `b` and distance `d≥1`, test whether partial
leaves are always separated by at least `d` full leaves. Bound
maximum leaves after `n` insertions from empty, including the first
and last partial and exact small integer boundaries. Check tightness
by construction or name any slack. Count changed slots and crossed
cuts, not write commands. Allow arbitrary gaps in opaque key space.

* Use exhaustive small insertion ranks and independent occupancy
  transitions. Check both directional carries, equal-distance ties,
  repeated splits, occupied order, member preservation, exact negative
  routing and the capacity bound. Include a counterexample when a
  full target can ignore an available neighbor. No pricing a structural
  worst case as a workload frequency.
* Combine an old sparse interval with a working region whose
  vacancies are `2d+1` leaves apart. Approach each from `d` steps
  on the left with many distinct names below the first displaced
  maximum. Show which initial states are actually reachable. Price
  only simultaneous witnesses at `N=3,586,439,360,000` and
  `17,994,439,360,000` old names, `T=108,924,480,000` fresh with
  optional `H=T/7` pending. Check the namespace, filler and any
  rounding. Keep partial leaves out of the working paths except
  their chosen destinations. Show when final deferral, reordering
  or combining several writes does or does not weaken the count.
  Bind the scale rows into [Thimble](thimble-protocol.md).

Prediction: bounded displacement does not prevent concurrent pressure
from slack and expensive moves. Stop on a counterexample to the
invariant or an unreachable adverse state. Not a universal result
for unrestricted redistribution. Emit `QOREDB_PITCH`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized` false. Compare
compact bytes in both profiles.
