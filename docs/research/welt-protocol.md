# Welt: one unvisited slot changes the packing question

Labs `db19041f`, 2026-12-30. [Notch](notch-protocol.md)'s initial
aligned direct screen with independently cheapest old and growth
prices gives 7,980,523,050 B/s at 29 slots, or 8,010,779,850 B/s
with unaligned literal changed minima. [Heddle](heddle-protocol.md)
counts all slots at perfect packing. Can hiding extra fragments
in unvisited slots or paying for extra lines reverse the latter?

* Retain [Fret](fret-protocol.md)'s two-scope distributions,
  `0…64` prefix bits, `4…64` slots, radius `1…6`, 48/64-bit
  position, 96 B tape and exact-minimum resident routing. Allow
  any fixed uniform count of 8 B lines per leaf, arbitrary disjoint
  bit locations, field mixing and unused bits. Hold the encoding
  of a slot fixed during the week. A fresh query reads the lines
  containing all suffixes on its target. Touch each line of a changed
  member separately. Charge just one direct scan, no other input,
  and all [Clamp](clamp.md) duties. Don't charge for ordinal reads,
  proof, safe switching or finding the right physical address.
* Every complete working path changes slots `1..b−1` in each leaf.
  Spare **any** one slot per leaf from the change-incidence count.
  Bound the visited-slot incidence in position-only lines after
  crediting all padding and the entire omitted ordinal. Test against
  small independent placement enumeration and actual partial controls.
  Show what happens if busy leaves alone can pay for extra lines.
* Sweep or eliminate all candidate line and scan counts by integer
  inequalities. Compare seven isolated transfers with and without
  separate literal suffix cut renewal, variable bit widths versus
  whole-byte and aligned changes, six transfers and one final hot
  day. Verify first adjacent price or capacity changes. No claim
  against jointly encoded fields, implicit cuts, variable slot
  formats or a reachable placement from a passing lower screen.

Prediction: if no arrangement can fund the extra cut, change the
publication or search dependency rather than retune the packer.
Stop on a counterexample or a failed lower screen. Emit
`QOREDB_WELT`, `schema`, `protocol_sha256`, `synthetic:true`,
`hardware_timing`, `promotion`, `qualification_evidence`,
`deployment_authorized` false. Compare both profiles.
