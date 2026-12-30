# Recompose: can freed receipt bytes pay for a checked update?

Labs `630bd140`, 2026-12-30. The [Slot](slot-protocol.md) bill kept
128 B per cold decision. Its own codec stores the name and ordinal
twice. Test [Bobbin's](bobbin-protocol.md) reversible representation,
not a better assumed compression ratio on arbitrary application data.
Keep 128 B in the hot ledger. The changed price is conditional on
the exact fields in this history; unrelated reserved bytes are not
free. Include an unreduced control.

* Keep [Slot's bill](slot.md#charge-both-planes-once), all 31 point
  masks and 44 triangle/star codes for each other independent plane.
  Evaluate the worst of five loss classes before minimizing. Full
  2 and 10 decimal PB old stock, 20% reserve, one hot day, one home
  and two cold losses, growth and target readback, seven-day repair,
  monthly audit, cyclic points, 3× ranges, the extra temporal sector
  and its audit. Show sensitivity without that separate duty.
* Compare 24 B membership slots and 104 B answers with 96 B implicit
  ordinal, 88 B reversible handle, and even 80 B with **free reverse
  lookup**. Charge a joined control the same field savings where
  compatible; distinguish sector rounding from ideal dense storage.
  Contrast one direct probe, one exposed probe and a second paid
  directory access. Include hit and reverse-query demand, capsule
  straddles, route and seal allowances, recovery and placement
  limits. State which cases undercharge the files and what remains.
* Dense steady growth pays a full week. In the [Toll](toll-protocol.md)
  stress grant the last day still hot, free routing and search, and
  waive separate fresh probes. Add only the joint refresh floor, not
  the same membership writes again. Price the actual frozen widths
  and check both sides of break-even. Separate partial validation
  from full input. Compare with [smooth renewal](landing.md), not
  just an expensive sorted control. Expose growth, finite handles,
  expansion and simultaneous replacement. No hardware timing.

Prediction: recovering 16 B per cold name could change the affordability
of a directory access. A paid lookup alone is not a funded update.
Stop on an unpaid resource, semantic loss or absent construction.
Emit `QOREDB_RECOMPOSE` with `schema`, `protocol_sha256`, `synthetic:true`
and `hardware_timing`, `qualification_evidence`, `promotion`,
`deployment_authorized` false. Compare compact bytes in both profiles.
