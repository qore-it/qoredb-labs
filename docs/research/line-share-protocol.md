# May the slot planner choose any field layout?

Post-screen diagnostic, not a blind holdout. The ongoing
[Slot comparison](slot-protocol.md) reports that one arbitrary
32 B transfer per role fits the 2 PB screen with a separate
temporal read and audit, but contiguous 24 B slots on aligned
32 B lines do not. That is not yet a bound on other packing.
[Edge](edge-023.md) studied shifted reads of a known value;
[standby readback](readback-061.json) studied publication scheduling.
Here the change is **which update touches which transfer units**.

* Allow a free planner to place independent, disjoint, uncompressed
  pieces of each of `r` complete 24 B slots anywhere in sixteen 32 B
  lines. Even allow bit-level packing. One slot changes at a time;
  require every line holding its pieces. Charge only one touch per
  line in that update. No cross-update batching. Derive and attain
  the minimum total touches for one such update per slot for every
  possible occupancy. Check using an independent search with smaller
  row/line counts and actual byte layouts at 512 B.
* Weight page fills by slot count. Give **any mixture** to the
  planner so long as the retained stock and isolated update stream
  have the same proportions. Reprice in the 2 PB Slot model with
  a direct temporal navigation sector and one audit of those pages.
  Hold placement fixed across the five losses. Use only raw sector
  storage, a known empty slot, two copies and one parity, three
  writes with readback plus reading the old parity. Include the
  [star option](spoke-protocol.md). No extra search or root cost.
  Check whether occupancy optimization changes admission. Separate
  charging seven transfers from an ideal bulk write or a waived read.

Prediction: flexible field placement cannot remove the aligned-line
shortfall for this fixed record width. Stop if even arbitrary mixtures
fail. Exclude compression, cross-slot coding, sub-line writes, changing
stock versus update mixes and coalesced batches from this conclusion.
Record within `QOREDB_SLOT_PRICE` with `line_protocol_sha256` and
a distinct report. No hardware, implementation or timing claim.
