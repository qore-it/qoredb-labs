# Weft: can changed Keel paths share durable publication?

Labs `183b7d11`. Keep [Keel](./keel.md) as the engine and legacy file
control, the ordinary store as semantic oracle and all previous
positions and branch and retry rules. No existing store conversion,
production or provider change. One exclusive Linux owner, disposable
generated histories, sync-honoring filesystem, no hostile rollback.

## Admission

The first run used 3,837 changed index files and about 15 MB of
metadata for 771 decisions, before readback. Even perfect sharing
of those file syncs cannot alone meet the [joint price](selvedge.md).
At most one index-file force per touched extent would remove thousands
of serial file installations while keeping path-local updates. Test
that dependency and actual bytes, not a conjectured latency ratio.
Separate a denser encoding from the storage mechanism by giving
the loose control the identical page codec.

[Indexed checkpoints](../indexed-checkpoints.md) shared unchanged
paths but retained older generation files. [Fused publication](../fused-publication.md)
still paid for a full image at rotation. [Page-specific leases](path-lease.md)
needed authority outside the files. Use an upsert-only tree in
which replacements never reduce the number of live pages. For each
changed old page give its first successor the unselected half of
that page's pair. Allocate a fresh pair on splits and root growth.
One path switch selects every holder explicitly. Unlike the
[abandoned attempt](anchor-rank.md#a-crash-before-the-first-vote),
never search a slot by latest or matching generation alone.
Shadow paging is a control, not an invention claim.

## Required checks

* Build opt-in compact and paired engines alongside unmodified v1
  access. Use identical declared intent, conditions, group size,
  commit/abort decisions, feeds, fork semantics and durable consumer
  positions. Preserve two checked payload copies and one atomic
  selection point. No physical reader escapes its call. Check
  malformed and maximum-size codecs, offsets, bank identities,
  allocation exhaustion and first new extent. Refuse before overflow.
* Repeat Keel's 771 real writes in 257 packs with a lagging cursor,
  typed retries and changed-intent refusal, movement and format
  changes. Compare all three layouts and the ordinary-store
  comparison. Also hold the page population fixed over many
  switches and show bounded address and file growth. An eight-entry
  group is not permission to expose a ninth unresolved decision.
* Interrupt publication and movement in actual child processes,
  before and after the index force, visibility and cleanup. Reuse
  abandoned revision numbers with different inputs. Check selected
  missing, damaged and stale evidence, retained neighbors, retired
  payloads and rollback across an extent boundary. Require the
  selected side to check all changed paths, including a non-tip
  modification, before retiring anything. Do not scan old history
  or maintain an unpriced global free map. Charge every new byte,
  verification, sync and retained bank separately.
* Count logical calls, index and control bytes, data copies, index
  file syncs, directory work, readback, address span, actual
  filesystem allocation and recovery work. Compare repeated
  publications, first and last lookups, mutable and cold paths.
  Explain device amplification, limits and both target profiles.
  Do not count a file call as a device operation or a site. Stop
  on an invalid switch, stale result, unbounded debt, uncovered
  write or no structural advantage. No optimizer training.

Emit `QOREDB_WEFT` compact JSON with `schema`, `protocol_sha256`,
`synthetic:true` and false `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized`. Require debug/release identity
for structural counts; keep random-ID-dependent byte totals and
filesystem measurements separate. Preserve earlier pins.
