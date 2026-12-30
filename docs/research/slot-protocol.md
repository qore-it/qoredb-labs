# Can a narrow mutable key pay for a dense immutable answer?

Labs planning cut `c66e4420`, 2026-12-30. [Keyspace](keyspace.md)
ruled out four-wide ordered replacement even with free lookups.
Do **not** repeat that scheduling problem. Move only the key and
ordinal. Compare a packed immutable log of outcome capsules and an
exact mutable directory with sorted whole receipts, the [checked
filter and base-plus-delta controls](run-labels.md) and ideal
membership. Keep the ordinary protected append, one domain and
current permission; no promise of a known ID age or reliable routing
information from the client.

* [WiscKey](https://www.usenix.org/conference/fast16/technical-sessions/presentation/lu)
  motivates the separated log. Charge the extra hit and the index
  itself; do not assume an overwrite-heavy value log or free GC.
* [SILT](https://doi.org/10.1145/2043556.2043558) motivates a mutable
  front with immutable conversions. A truncated tag is not an exact
  opaque name. Keep the full comparison and checked coverage.
* [Iacono and Pătraşcu](https://doi.org/10.1137/1.9781611973099.48)
  motivate granting buffered insertions. A transfer expectation does
  not qualify a failure schedule. Give an offline planner even the
  choice of which one-day capacity to withhold in each interval.

## File boundary

Use the previous generated 52 ordered ordinary decisions (including
eight non-writes) and two scopes. Map seven-byte fixture names
injectively into 16 bytes for the model; also exercise a pair
differing only late in the full-width name. Use branch-homogeneous
512 B leaves with up to 21 **24 B** entries (name, u64 ordinal).
Append fixed **104 B** capsules at logical ordinals. A capsule can
carry one scope byte, 16 ID bytes, the complete intent binding as
32 binary bytes rather than 64 hexadecimal characters, the five
eight-byte outcome/order fields, eight-byte decision position,
two-byte event count and five conflict bytes. Verify that split
and reassembly preserve every field. No projection may release a
different intent or allow a stale negative.

* Actually persist the two planes, stage, validate against ordered
  input, publish under a trusted local fence, drop the builder and
  reopen. Reroute a leaf without rewriting an earlier capsule. Pay
  for lookup, installation, verification, metadata, retirement and
  cold startup. Isolate bytes consumed by the oracle. Charge padding
  or two-sector straddles. No all-ID side map at query time.
* Cross the read-only 52nd decision while a previous split or lookup
  is pending. Preserve the protected tail. Test a lost reply, exact
  retry, changed intent, repeated IDs across branches, old cuts,
  arbitrary absent requests, split overflow, missing or truncated
  evidence, policy change, stale owner, a re-sealed omitted member
  and a valid pointer to the wrong outcome. Test admission at
  eight versus nine unresolved positions. Refuse before wrap.
* Use a generated local file trial. Test loss of a home plus missing
  files explicitly. Refusal is not an availability result. Separate
  [coded retention tests](spoke-protocol.md) do not turn this model
  into an integrated protected store. No ordinary engine changes.

## Shared price and adverse history

Reuse [Folio](folio-service.md), cycle point symbols, 3× ranges,
2/10 decimal PB, one hot day, 20% reserve, lost home and two cold
sites unavailable. Keep **all** hot work, restoration with readback,
audit and movement. The 128 B per incoming decision is split, not
deleted. Compare 24 + 104 with a favourable 16 + 112 (even perfect
encoding) and the 128 B control. Grant zero-cost routing to the right
directory sector. Price one exact sector for a new name and separately
give away even that sector. Also charge the worst hit, including
straddles, under the same failure. No rebate for future deduplication.

1. Grant dense packing at rest and free arbitrary split scheduling.
   Over seven days let intervals contain arbitrary new distinct names.
   At most one day's arrivals can remain outside the cold index at
   each boundary. Keep the original cold keys in it. Prove how many
   different output pages can be forced for 21/32-way **ordered**
   packing. Compare one and several intervals; allow a very large
   menu of predeclared orders chosen with hindsight. Bound the number
   of new keys separated by enough old keys in each interval. Validate
   the reasoning exhaustively on small sets, including omission of
   arbitrary buffered keys. Show the limit of the result for unordered
   or fully adaptive layouts. Do not generalize the four-slot result.
2. Reprice the directory and immutable capsule planes separately. Vary
   whole output granule, independently changed slots and contingent
   hit demand. Include the [alternative repair group](spoke-protocol.md),
   with the **same** optimisation for any compatible joined control.
   Re-optimize placement across the same outage, not by stitching
   favorable failures. Give even a free predictor the best case.
   Check the failing neighbor, including sensitivity to the separate
   [temporal read and audit](clock-page.md). Report unpriced work.

Prediction: a checked directory can avoid capsule reads on negatives,
but reducing entry width alone need not reduce the independently
changed transfer enough. Stop on false absence, stale release,
hidden full-history work, ninth recovery position or an unfunded
gate. A conditional fit is a requirement on a different update unit,
not evidence of a device. Emit `QOREDB_SLOT` and `QOREDB_SLOT_PRICE`
compact JSON with schema, exact protocol SHA-256, `synthetic:true`,
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false. Require identical debug/release bytes.
