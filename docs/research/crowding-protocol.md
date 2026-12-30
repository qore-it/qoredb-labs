# Crowding: two live pages per owner, arbitrary sharing

Labs `d3fce331`, 2026-12-30. [Dogleg](dogleg.md) assumed one
independent output pair for each touched owner. Here a sector can
hold any collection of entries for any owners. Unlike [Toll](toll.md)
give away all old input, validation and state. Keep exact disjoint
entries bound to unique ordinals. Every old name stays cold, and
each original owner may use at most two selected 512 B pages at
once. No entry for a new name may exist before its arrival. The
planner can move every old name, choose any page boundaries and
leave any `H=15,560,640,000` new decisions hot out of `T=7H`.

* Test [Inlay's](inlay-protocol.md) 28 records per page against
  21 full records. Construct an initial load near three halves of
  one page per owner. Check old stock, residual space, namespace
  and all future offers. Show when a new name **by itself forces**
  a majority of its page to belong to this owner even with perfect
  prepacking. Compare the adjacent occupancy. Exercise a fixed trace
  against an offline scheduler and separately give the input feedback
  about which owners have pending names. Check small cases by
  independent enumeration of placements and schedules; include a
  low-load counterexample. Do not infer this for all key distributions.
* Allow some original owners to escape the limit through free
  repartitioning. Bound the number needed before the argument
  stops excluding the design. Do not call necessary splits sufficient.
  Expose the per-owner address budget and next rollover. Include a
  steady matched control with charged lookups where sharing is ideal.
* Reuse [Recompose](recompose.md), 88 B capsules, 2/10 decimal PB,
  one hot day, 20% reserve, one home and two cold losses, cyclic
  points, 3× ranges, temporal read and audit, growth, monthly audit,
  replacement and target readback. Keep one placement across losses
  and try every compatible triangle/star option. For the exclusion
  waive fresh probes, search, routing and split traffic. Do not
  add independent worst-case demands. Show sensitivity to the
  temporal duty, one or two reads and final hot allowance. Check
  both sides of each service threshold and state excluded costs.

Prediction: coalescence works on thin owners but may collapse even
before an owner is full. Stop a predictor or scheduling search on a
failing hindsight floor. No timing, qualification, release or deployment.
Emit `QOREDB_CROWDING` with `schema`, `protocol_sha256`, `synthetic:true`
and `hardware_timing`, `qualification_evidence`, `promotion`,
`deployment_authorized` false. Match compact bytes across profiles.
