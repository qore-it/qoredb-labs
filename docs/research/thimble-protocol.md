# Thimble: price isolated cell changes in the same service

Labs `36c60c4e`, 2026-12-30. [Ballast](ballast.md) excluded public
endpoints even with free reorientation. [Line Share](line-share.md)
kept fixed fills and paid one 512 B lookup and 104 B answers.
[Shuttle](shuttle-protocol.md) replaces that with movable cuts,
separate name/position lanes and a self-contained 96 B tape.
Test whether independently checked updates can buy the entire gap.

* Price [Pitch](pitch-protocol.md)'s reachable sparse/long-carry
  history and the separate dense one-slot control. Vary `b=4…32`,
  `d=1…6` and independently paid granules 8, 16, 32, 64 and 512 B.
  Keep at least all 128 name bits and full eight-byte ordinals in
  the file-format arm. Distinguish alignment, packing and warm
  reserve from ideal logical bytes and alternative factored widths.
  Compare one row to a separate name lane: a fresh miss need not
  touch the ordinal. Include [Rivet](rivet.md)'s 14 B and 88 B
  concessions only as labeled sensitivities, not free exact encodings.
* Keep Folio service with the clock and audit, one lost home and two
  cold sites, 3× ranges, reserve, monthly audit and checked weekly
  replacement and growth. Use [Slot](slot.md)'s fixed 31×44×44
  menu over five losses before optimizing. Recheck previous prices.
  Model isolated updates to two copies and parity with readback and
  old parity; contrast independent cheap bulk prices and free probes,
  perfect coalescing where applicable, hot slack and full drain. No
  credit for retiring the cold position plane. Bound and price old
  member inputs, route metadata, proof and selected read duties,
  hit/reverse work, protection, extra parity and alignment separately.
* Distinguish necessary exclusions from sensitivities, especially
  lost-site updates and what a device might actually transfer. Include
  adjacent budget thresholds, the memory constraint from
  [Cleft](cleft-protocol.md) and order/coverage limitations. Never
  combine unrelated stress populations or claim that missing a price
  with one layout proves impossibility for other custody rules.

Prediction: small transfers can change the update-only result, not
necessarily pay for the route and service. Stop on any failed joint
gate before tuning a controller. Emit `QOREDB_THIMBLE`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized` false. Match compact
bytes across debug and release. No hardware or production change.
