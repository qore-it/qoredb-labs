# Shuttle: one exact range, unordered slots

Labs `36c60c4e`, 2026-12-30. [Keyspace](keyspace.md) and [Slot](slot.md)
paid for whole updated leaves. [Ballast](ballast.md) found a 391 B
optimistic ceiling per forced output even with two legal endpoints.
Change both the rule for finding a member and the independently paid
unit. At radius two, three 24 B changed members are 72 B before
protection, but occupancy, publication, old input and alignment matter.
Test the bounded update assumption, not a device or an ACK change.

* Use the 107 ordinary [Rivet](rivet.md) decisions in one domain
  with two scopes, plus full 128-bit cases. Store a 96 B immutable
  ordered answer (exact 16 B name and Recompose 80 B, position
  implicit). A leaf has `b` full 16 B names and a separate matching
  lane of eight-byte absolute ordinals. Use `b=8,d=2`, and smaller
  cases where helpful. No correction chain. No sorting inside a leaf.
* In each scope route to the greatest lower cut not above the key,
  defaulting to the first leaf. Cuts are current minima. Scan that
  leaf's occupied names; only a hit needs its ordinal and tape. No
  missing or unchecked page may imply absence. On a cold insertion,
  use free room there or the nearest partial leaf within `d` steps
  (right on ties). Carry the maximum toward the right or minimum
  toward the left, replacing just that slot. With none in range
  make a new immediate right sibling and carry to it. First leaf is
  special only when the scope is empty. A carry may pass on the
  incoming member instead of rewriting a slot. Keep old positions.
* Use temporary files, independently updated ranges, readback and
  a fenced local selector. Independently check the actual changed
  interval against prior members plus the accepted decision, adjacent
  cuts, old tape, and unchanged links. Test a re-sealed wrong member,
  position and route, not just a stale checksum. Reopen without the
  builder. Account for partial overwrite recovery (e.g. a bounded
  before-image journal, refusing service while dirty), interrupted
  pre/post selection, damage and missing selected data. Report
  actual directory, tape, data, validation, recovery and proof work
  separately from oracle checks. State every fixed cap and growing
  scan. No privileged device or production format changes.
* Verify both directions through carries and growth, both directions
  of movement, stale pins, lost reply, revocation and regrant, read-only
  decision 52 at unchanged heads, changed intent, same names on two
  branches, fresh negatives, refusal before a ninth unresolved
  position and safe reuse after interruption. Stop on a wrong release,
  hidden fallback, unbounded carry or unpaid growth.

Prediction: one leaf of names can suffice without whole-leaf rewrites.
[Pitch](pitch-protocol.md), [Cleft](cleft-protocol.md) and
[Thimble](thimble-protocol.md) test the separate guarantees. Emit
`QOREDB_SHUTTLE`, `schema`, `protocol_sha256`, `synthetic:true` and
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false. Require identical debug/release JSON.
