# Tenon: one membership copy of a boundary

Labs `aac957d4`, 2026-12-31. [Spool](spool.md) kept both a
minimum and every member in the leaf. Put that minimum **and its
ordinal** in the directory. One resident pivot can avoid the leaf
probe on equality. At 29 members it also removes one scanned suffix;
12 B at 180,100 checks/s is 2.16 MB/s before exposure. Even with
that saving, account for every demotion. This tests correctness of
a proposed alternative, not performance of the current device.

* Use the ordinary 107 generated decisions, independent scope and
  full 128-bit ID, 32-bit prefix and exact 96-bit suffix. Retain
  immutable 96 B ordered answers and full current policy. For each
  leaf use one selected pivot and up to seven unordered residuals.
  The pivot is the true minimum, never present in its residuals.
  Use the [Shuttle](shuttle.md) placement rule at `b=8,d=2`, right
  tie, immediate right birth if no nearby space. Use full ordinals.
  Negative answers must have complete checked coverage; no fingerprint.
* Test actual temporary files and checked serial selection, separate
  pivot and leaf paths. Reuse existing code if safe. Do not rewrite
  an unchanged owner or every residual file on a carry. Bind
  each selection to its predecessor and exact input set. Verify
  just the affected interval and unchanged outside references, count
  discovery and proof, all reads/writes/readback, retirement,
  temporary copies and trusted state. No domain-wide page or old
  answer scan on an ordinary change. Expose any growing metadata.
* Check ordinary answers by name and position after reopen, exact
  retry and changed intent, fresh negatives, stale miss across
  read-only decision 52, denied/regranted readers, stale installs,
  missing/damaged files, validly re-sealed omission, duplicate,
  wrong position and misplaced boundary. Withhold a residual and
  separately a pivot. Keep ordered replay independent. Reject a
  ninth unresolved position. Demonstrate rollback and post-switch
  recovery or fenced refusal. No change to the authority of the
  durable original log, no new engine format.
* Exercise zero, maximum and colliding suffixes across scopes and
  prefixes, head-minimum change, repeated births, both directions
  and a tie. Replay [Pitch](pitch.md)'s `[8,1,8,8,8,1]` schedule,
  distinguishing the eight one-at-a-time changes from a checked
  grouped final image of seven rightward moves. Verify the number
  of changed membership records independently of file write bytes.
  Compare with the strongest duplicate-minimum control. Stop at
  the first invalid release, unsafe reuse or capacity limit.

Bounded generated trial only. [Lintel](lintel-protocol.md),
[Rake](rake-protocol.md) and [Apron](apron-protocol.md) price
different dependencies. Emit `QOREDB_TENON`, `schema`,
`protocol_sha256`, `synthetic:true`, `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized` false. Require
identical compact bytes in both profiles.
