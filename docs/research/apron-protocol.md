# Apron: place the work on the two online storage profiles

Labs `aac957d4`, 2026-12-31. [Welt](welt.md) missed by 1.85 MB/s
with separate minima. At 29 slots, not scanning one suffix could
remove 2.16 MB/s; replacing one record instead of two could remove
more. Check that the old minimum has somewhere to go. [Tenon](tenon-protocol.md)
tests the representation, [Lintel](lintel-protocol.md) and
[Rake](rake-protocol.md) count positions and movement.

* Reuse [Fret](fret.md), [Notch](notch.md) and [Folio](folio-service.md).
  Keep the same old and weekly populations, clock and audit, reserve,
  loss classes, hot authority, 96 B answers, 3× ranges and checked
  replacement. Try 4…64 slots, radius 1…6, 0…64 high bits, 48/64-bit
  ordinals. Compare duplicated cut, dedicated pivot, a free derived
  route and a position reachable by one extra access. Screen
  isolated and grouped publication, direct and degraded probes,
  old stock, cut renewal and hit demand. Include per-geometry memory
  tests and an adjacent transfer threshold. Do not combine unrelated
  worst cases into a single price.
* Map the [two target profiles](../scale-model.md#storage-profiles)
  independently. In each, NVMe may accelerate verified reads, never
  supply the only ACK evidence. Require protected synchronous hot
  authority and mutable index on EBS (AWS) or SSD (local). Plan
  immutable online history on S3 (AWS) or RustFS (local). Preserve
  logical identity, selection, replay and erasure during migration.
  Keep original duties when the new placement cannot replace them.
  No physical tape or HDD. No cloud action or paid resource.
* Give a reproducible tier-specific request, transfer and capacity
  budget. Show the effect of grouping, a missed cache, block rounding,
  immutable object writes, checked reads, and lost-role replacement.
  Compare stated hypothetical units, including 512 B and 4 KiB,
  without claiming either one is a provider minimum. Keep storage,
  operation, byte-transfer, IOPS, throughput and monetary assumptions
  distinct. Expose missing inputs instead of inventing measured
  performance or prices. Verify totals against the control.

Prediction: promoting one member cannot be priced like erasing a
cut on every update. Stop on a failed optimistic price or coverage
gap, not a missing tuning knob. Emit `QOREDB_APRON`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized` false. Require
identical compact bytes across profiles. Planning only.
