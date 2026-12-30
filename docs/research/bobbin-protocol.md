# Bobbin: a local switch between two lookup orders

Labs `630bd140`, 2026-12-30. [Prefix Route](prefix-route.md) read all
regions to prove a local change. [Shoal](shoal-files.md) kept a growing
root; [Keyspace](keyspace.md) changed a single sorted path but paid
scattered full receipts. Combine path reuse as in [Rollover](rollover.md)
with unordered 21-slot membership pages and a **reverse** link to
the exact name. No global list of seals at open or publish. Do not
repeat a sorted leaf search. Hold the protected decision fixed.

* Reuse the ordinary 107 branched decisions and the 16 B scoped fixture
  names. Keep `name -> ordinal` at an immutable logical slot within
  an identity region. Given ordinal, recover the name without scanning:
  in a dense 88 B capsule keep scope, 32 intent bytes, all 40 original
  outcome/order bytes, event count, conflict and an 8 B `(region,slot)`
  handle. The ordinal is the address. Verify the two directions agree.
  Compare with the 104 B control and its 96 B implicit-position variant.
  No truncation, names from the caller as evidence or oracle in lookup.
* Persist and reopen actual files. Use a bounded protected front, a
  small trusted selected root, separate sealed paths for the ordered
  tape and identities, flat XOR page labels per changed region and
  exact comparisons after routing. A small number of fixed regions
  with a shallow persistent directory suffices. Pay the path reads,
  region compiles and seals. Refuse before wrap or loss of coverage.
  A malformed candidate with fresh digests must not change a sibling,
  omit a member, swap ordinals or redirect a handle. Reuse byte-identical
  off-path subtrees. No uncharged all-name or all-page lookup.
* Cross a read-only receipt at the same event heads, reused IDs on
  distinct branches, conflicts, revoked policy, lost reply, changed
  intent, stale owner, stopped handoff, old reader, retirement, a
  ninth outstanding decision, and one lost root home. Prove locality
  with an untouched region deliberately inaccessible during an update;
  missing selected evidence for a queried region must refuse. Exercise
  a hot burst and a change of representation or relocation of an old
  region without changing logical slot, cursor or tape. Compare every
  old and new outcome to the oracle at switches and after reopen in
  **both** directions, plus exact negatives. Keep service, audit and
  faults separate. Bound reachable and staged bytes, readback, root
  size, changed and untouched work; name the first refusal.

Prediction: the switch can avoid global readback, but not a scan of
the changed owner for a static map. Stop on a wrong or stale result,
hidden global rebuild, unavailable handle or unfunded renewal. Related
[pressure](toll-protocol.md) and [shared price](recompose-protocol.md)
give away expensive dependencies before excluding a design. This is a
trusted local serial publisher, not a change to consensus, retention,
the ordinary format or production. Emit `QOREDB_BOBBIN` with `schema`,
`protocol_sha256`, `synthetic:true` and `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized` false.
Require byte-identical compact JSON in debug and release.
