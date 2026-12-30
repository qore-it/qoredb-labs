# Can a single route encode placement and destination?

Labs `4f6b2e64`, 2026-12-30. Together with [Ferry](ferry-protocol.md).
[Compressed static functions](https://doi.org/10.1137/1.9781611973105.17)
motivate exploiting unequal symbol probabilities.
[SicHash](https://doi.org/10.1137/1.9781611977561.ch15) motivates paying
for the actual choice of location. Neither supplies publication,
authority or recovery here. [Run Labels](run-labels.md) retrieves a
fixed-width label. Instead describe a single **prefix code** over
recent pages and permanent cohort targets. Use the existing
three-cell XOR retrieval primitive to answer a bit for each
`(scoped ID, depth)` along a member's codeword. Stop only at a
valid leaf. Nonmembers get arbitrary in-range candidates; always
check the full scoped ID and actual outcome.

* Implement the lookup and the recent-to-permanent transition, not
  just code lengths. Use generated ordinary branched decisions with
  real conflict, read-only, lost-reply and changed-intent cases.
  A 512 B recent page holds 32 scoped 16 B names in arrival order;
  derive ordinal from its slot. Settle at least two different batches
  to immutable unordered pages of up to 21 `(name,u64 ordinal)` slots.
  A paid per-cohort pilot can choose a page within the target. No
  uncharged all-name lookup, scan on miss or oracle at query time.
  Reuse [Slot's](slot-files.md) 104 B capsule boundary; no rewrite of
  old outcomes just to settle a batch. Keep the upstream protected
  tail and order. A missing or changed route is not evidence of absence.
* Test actual serialized selections reopened without the builder.
  Independently verify coverage and re-check every old and new member
  after switches. Challenge a validly re-sealed misdirection, omission,
  changed capsule, lost selected file, stale or revoked in-flight miss,
  stale owner, unselected attempt, retry at unchanged event head and
  the eight-position limit. Keep an old pin or reader through withdrawal.
  State the protected-log, gate, membership and failure assumptions.
* Compare a skewed and balanced label population to fixed-width and
  explicit directory controls. Count encoded map, tree, pilots, seals,
  rebuild input and readback, queries, retirement and peak coexisting
  state. An update may rebuild a bounded route region, not silently
  rebuild all history. Expose what would grow or force refusal. A
  static compiler with linear rebuilds is **not** a viable renewal
  mechanism. No CPU, timing or availability inference.

Prediction: variable labels can reduce equations on skewed inputs,
but may lose after metadata, update and verification costs. Stop on
a wrong release, unpaid work, capacity refusal or no joint margin.
Emit `QOREDB_PREFIX_ROUTE` with schema, `protocol_sha256`,
`synthetic:true`, `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized` false. Pair debug and release.
