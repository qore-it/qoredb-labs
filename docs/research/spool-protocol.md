# Spool: can the prefix be part of the exact answer?

Labs `db19041f`, 2026-12-30. [Clamp](clamp.md) allowed only 22 B
per transfer at its best surviving geometry, before any membership
stock or read reduction. [Thimble](thimble.md) gave away a 12 B
name. Supply the missing 4 B from a real scoped route. [Inlay](inlay.md)
had at most two slices per owner; here let a prefix grow across
ordered leaves. No alternate public endpoint needs to be vacant.

* Use one domain, two scopes, exact 128-bit names and the 96 B
  [Shuttle](shuttle.md) answer at the same ordinal. Within each
  (scope, high 32 bits) use Shuttle `b=8,d=2`, unsorted slots,
  greatest minimum not above the suffix, first leaf by default.
  Move toward the nearest vacancy, right tie, new immediate right
  leaf if none in range. Use [Heddle](heddle-protocol.md)'s mixed
  72 B four-slot tiles, extending to 80 B tiles with separate lanes
  on expansion. Never compare a suffix outside its checked owner.
* Test actual temporary files with a bounded serial trusted selector,
  sparse owner discovery, authenticated per-owner descriptors and
  no global descriptor rewrite or history scan per change. A touched
  owner alone may be rebuilt as a measured control. Charge actual
  bytes, lookup projections, tape, proof, validation, replacement
  overlap, retirement and helper state. Distinguish full-file COW
  from isolated changes. No claim of persistence of trusted state.
* Reuse the 107 ordinary generated decisions and separately exercise
  full-width extremes, equal suffixes across owners and scopes, a
  third leaf and a two-step carry. Check forward lookup, changed
  intents, exact retries, tape-only replay, empty and populated
  negatives, stale reader, decision 52 at unchanged heads, permission
  revocation/regrant, missing and damaged selected data, and re-sealed
  wrong prefix, omitted member and wrong position. Validate the old
  and new sets before selection rather than trusting a proposed seal.
  Reject a ninth unresolved position. Reopen without builder state.
* Recode at least one owner from 48-bit to 64-bit positions while
  another remains narrow and unavailable. Verify no change to earlier
  tape bytes, fail closed before and after an interrupted switch,
  and check old pins cannot release. Test the actual numeric boundary
  separately without pretending to have built that many decisions.
  Report all caps. No changed transaction, durability or privacy rule.

Prediction: factored cells can preserve exact local carry semantics,
not necessarily pay for authenticated discovery. Stop on any wrong
release or hidden history scan. Emit `QOREDB_SPOOL`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized` false.
Match compact bytes across debug and release.
