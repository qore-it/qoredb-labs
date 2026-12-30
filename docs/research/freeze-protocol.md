# One home per lookup after the common replica disappears?

Freeze before measuring. Keep the [contract](../contract.md),
[resident append](resident-protocol.md), current authority, exact
retries, permission, branch pins and the eight-position recovery
union. This is a placement and coverage test, not a new election,
an alternative to matching majority application or a hardware trial.

## Interruption and controls

1. A and B hold an independently checked prefix through F. Withhold A.
   B and C protect complete selected replacements and all outcomes
   in order, including non-writes. No reliance on reaching A. Return A
   and immediately lose B before any catch-up to A. The two survivors
   have a verified selection, not permission to replay an arbitrarily
   long gap. Refuse if a required source is unavailable. Never use
   an absent replica as proof of absence.
2. Compare waiting for fixed A+B, a prepaid complete third prefix at
   C, a target-aware directory (give it direct ordered routing), and
   a bounded list of exceptions to A. Charge movement, rewriting,
   verification and re-fencing for return. Give all the same underlying
   ordered decisions and permit the same background work. The
   [earlier selector](anchor-selector-protocol.md) allowed no copying.
   Change that assumption, not the error tolerance.
3. A common authenticated grant precedes **both** choice of target and
   recorded pin. No private table, forwarding, second probe or
   communication with B after its loss. Count multiple targets for
   ranges. The controls may instead buy a directory, extra contacts,
   reduced service or copies. A known pin, known target or changed
   placement promise can change the answer.

This draws on [hinted handoff](https://doi.org/10.1145/1294261.1294281),
[chain replication](https://www.usenix.org/conference/osdi-04/chain-replication-supporting-high-throughput-and-availability),
[tagged delivery](https://www.foundationdb.org/files/fdb-paper.pdf)
and [copy-on-write snapshots](https://www.cs.ubc.ca/~andy/papers/parallax-eurosys-final.pdf).
No credit for an unreturned hint or a pointer to an inaccessible parent.

## Challenger: choose a switch time, not just a site

For one target, let `f` be the first post-F change, or infinity.
Route earlier pins to A and later ones (including `f`) to C. A full
replacement includes metadata needed for that version. For a coarser
switch time `g`, if `g > f`, A can give a stale answer. If `g < f`,
C must also have the boundary winner, or verified coverage of its
absence, for the interval `[g,f)`. A tombstone counts as a version.
Copying just the boundary winner does not transfer the full history.

* Give a tile of targets one early switch, and optionally override
  individual targets. Test the earliest switch in the tile and an
  offline optimum within the same tile-and-exceptions representation.
  Price 64 common bytes, one byte per tile (255 suffix turns and
  never), three per override (u16 target plus one byte), 2,560 B
  total. No hidden time-to-key map. Verify the optimum against
  exhaustive small cases. Do not give a live allocator future input.
* Establish an independent information bound using arbitrary
  first-change times and independent, equal-size boundary values.
  Test general non-monotone routes on three targets and three suffix
  slots. Solve a small exact covering problem. For 256 possibilities
  use 255 **intervals**, each with as many unrelated fillers as
  needed to equalize the schedule. Give the best code even the full
  hot allowance and separately 256 extra bits. This adversarial
  family is not the 40-update trace below. No inference for coded,
  compressible or shared values, or for all 2 PB histories.
* With 65,536 targets, test 255 turns of forty changed addresses:
  repeated hot, consecutive and bit-reversed. Compare tile widths
  1, 16, 32, 64, 256, 1,024 and 65,536. Charge 472 B per independent
  base transfer. Check the first forced wait with forty additional
  base installs per turn; never use tomorrow's repair. Show the
  consequences of a conditional all-live 2 decimal PB base, separate
  from ordinary history growth. Keep the original repair reservations.
* Use the [reopened fixture](../../crates/reference/tests/crossbar/history.rs)
  and its known decision order. Write local immutable files. Withhold
  A after main@12 and side@12. Check current outcomes including the
  last read-only change, every recorded branch cut, inherited rows,
  overwrites, delete/restore and range absence after losing B.
  Prove that a missing seed, stale route, revoked permission or missing
  source cannot produce a false answer under the stated controls.
  Include a wrong early switch and an unsafe retirement. Account
  separately for bucket collisions, local proof work, retained bytes,
  transfer to the returning home, verification and source retirement.

Predict that one first-change time suffices despite many later
overwrites; grouping can make repair, not metadata, the bottleneck.
Stop on any incorrect exposure. If even the optimistic bound requires
unfunded movement, waiting, or another contact, pivot rather than
tune a threshold or train a selector. A successful projection test
does not price election, power survival, ranked search, erasure,
branch renewal or joint G01–G09 operation.
