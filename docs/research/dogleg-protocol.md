# Dogleg: a parent and every child need not fail together

Labs `630bd140`, 2026-12-30. Follow-up to [Recompose](recompose-protocol.md)
after the 88 B one-exposed-plus-direct screen showed 35,194,190 B/s
left at 2 PB versus a 90,693,330 B/s deficit for two same-plane exposed
probes. Do **not** tune [full owner refresh](toll-protocol.md).
Here grant a local proof that does not reread the other leaves. Ask
whether its directory could be cold and what its update would have
to cost. No new sort or predictor.

* Put a 512 B route and up to eight 512 B membership pages on the
  same line. Compare equal endpoints and a different endpoint pair
  for every child, holding parity location fixed per matched rotation.
  Cycle triples of regions so the parent and each child use separate
  balanced triangles. Enumerate every pair of 16 missing sites, all
  directions, lines, parity rotations, matched regions and selected
  child labels. Actually reconstruct the bytes including parity.
  Charge both accesses; a damaged or omitted child never certifies
  a miss. This is a static exposure check, not an integrated store.
* Price a 16 B route header, Shoal packed map and `8 B address +
  32 B seal` per child, 21 names per child. Check the first overflowing
  full fanout. Require a separately authenticated parent. Give away
  its selector traffic but count resident per-parent digest bytes.
  On [the same service](recompose-protocol.md) compare a separate
  independently placed directory (all 44 codes), aligned and rotated
  pairs, for 24+104 and 24+88 at 2/10 PB. Keep one layout through
  all losses and charge old directory, growth, audit, replacement
  and readback. Grant full occupancies and no charge for padding
  incomplete physical rotations beyond the specified rounding.
* Distinguish ideal densely streamed first writes, the largest paid
  extra rewrite, and dispersed first outputs. For a fixed owner
  fanout challenge whole-sector replacement using [Thinnest](thinnest.md)
  even with free input and proof, separate from the actual matched
  failure path. Allow the hot day and grant free probes before
  declaring an independent update exclusion. State the load, lookup,
  skew, metadata, replay, seal, pin and recovery assumptions.

Prediction: rotated probes can move the static bill below the 2 PB gate
but may not fund even one independent change. Stop on an incorrect
reconstruction, simultaneous double degradation in the rotated arm
or unpaid duty. Emit `QOREDB_DOGLEG`, `schema`, `protocol_sha256`,
`synthetic:true` and `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized` false. Require byte equality
between profiles. No production change or physical qualification.
