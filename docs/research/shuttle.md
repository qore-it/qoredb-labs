# Shuttle: moving boundaries without rewriting the whole leaf

**One exact name lane sufficed for a miss.** All 107 ordinary
decisions were recoverable by name and position after reopening.
In a separate test, eight updates that each moved two old members
wrote just 576 B of existing slot data. But the selector and undo
journal alone wrote **13,200 B** for those eight updates. A small
change to the data is not yet a small verified publication.

[Protocol](shuttle-protocol.md) · [File test](../../crates/reference/tests/shuttle.rs) ·
[Growth](pitch.md) · [Memory](cleft.md) · [Rate](thimble.md) ·
[Joint decision](clamp.md) · [Replay](shuttle-replay.md)

## What's different

No fixed pair of [Rivet](rivet.md) addresses, no ever-growing list
of daily runs, no rewrite of a sorted [Slot](slot.md) leaf. In each
scope assign an ID to the last range starting at or below it, default
first. Each cut is the current minimum of a nonempty leaf. The
selector binds the count, both lane digests and physical ID. The
eight 16 B names in a leaf need not be sorted. The other lane holds
their eight-byte absolute positions. A miss checks a 32 B header,
128 B of names and 256 B of cell seals against the live selector,
not the ordinal lane or tape. A hit verifies the ordinal lane and
the full 96 B answer: 16 B ID and [Recompose](recompose.md)'s 80 B
remaining fields. Scope is independent of all 128 name bits. A
position read needs only the selected tape and proof.

On insertion [pass one boundary member](../../crates/reference/tests/shuttle/route.rs)
toward the nearest vacancy up to two leaves away, right on ties.
If none exists, create an immediate right sibling. Write the two
changed fields and their seals at their actual offsets, not a new
copy of an existing leaf. A new leaf **is** allocated and checked
in full (736 B). No leaf compaction, deletion or free reserve assumed.
The original outcome is never moved when a name changes location.

## What is trusted and what is verified

The writer is serialized. The in-process [gate](../../crates/reference/tests/shuttle/gate.rs)
holds the selected digest, pending journal digest, path and shared
policy generation. Reopening drops the builder, **not** this authority.
The two-way checks use the selected files, not a shadow map. A
revoked then regranted handle cannot release old work. The selector
binds groups of 16 tape seals: append extends just the final partial
group, and a point read checks its own group. No full old tape read
on append or reopen. This does not audit every inactive byte.

Before changing the selected state, independently derive the plan
again from the predecessor and authoritative input, then compare
[the affected sets](../../crates/reference/tests/shuttle/interval.rs)
by ordinal, full name and scope without using carry logic. Check the
cut selected for every changed member, require all untouched
descriptors unchanged and verify the new tape record. A withheld
far leaf did not prevent an unrelated update. A missing selected
candidate blocked both a hit and a negative. Independent ordered
replay still worked with its membership file absent.

Sync and read back the [before-image journal](../../crates/reference/tests/shuttle/journal.rs)
before changing files. Fence service while dirty. Check affected
bytes, append the tape record and seal, then publish the selector.
An interruption before selection restored 88 B of cells and proofs,
discarded a staged leaf and selector, and truncated 128 B of tape
and seal. After selection the recovery path instead checked committed
bytes; lost-reply replay added nothing. Damaged committed cells kept
the store fenced. Missing or re-sealed journals, selector rollback,
re-sealed tape substitution and staged wrong names, ordinals and
routes were refused. A plain checksum supplied with a replacement
does not authorize it.

## Generated files

The 107 decisions include eight non-writes and 16 names used on both
branches. A genuine miss for main `rq/0036` at 51 was stale at 52,
even though the read-only decision left both feed heads at 32/20.
The final selector covers 14 leaves, seven physically unsorted.
The separate edge cases include all-zero and all-one IDs in both
scopes, creating the lower scope second.

| Bytes written, before equal readback | Ordinary through 107 | Eight long carries |
|---|---:|---:|
| Existing slot data | 2,592 | 576 |
| Existing cell seals | 6,912 | 1,536 |
| New leaves including seals and header | 10,304 | 0 |
| Tape and record seals | 13,696 | 1,024 |
| Selector including digest | 94,098 | 5,912 |
| Journal including digest | 53,173 | 7,288 |
| **Total** | **180,775** | **16,336** |

The ordinary update meter also records 112,384 B of plan reads
and 199,968 B of transition verification. It includes initial
creation and the check across 52. Final audit and query exercises
are not in those write totals. `work` covers the ordinary, forced
and fault scenarios; `edge_cases` has separate meters. In the
[two-step path](../../crates/reference/tests/shuttle/edges.rs)
start at `[8,1,8,8,8,1]`. Seven right ties fill the right vacancy.
The next member shifts two left. Recheck all earlier decisions in
both directions after each move (308 pairs). Data writes count
name and ordinal as separate cells. File bytes are not sectors,
physical durability or network transfers.

## Stop conditions

Each successful new position is covered immediately. At eight
outstanding reservations, both another reservation and a new
submission were refused even after reopen; releasing one allowed
one in-flight submission. This is a local admission guard, not
multi-writer recovery. Caps: 64 leaves, 1,024 nominal positions,
16 changed fields, 8,192 selector and 4,096 journal payload bytes
plus digests. Even with full leaves the trial stops at **512**
positions. In files, position 513 was refused before journal, tape
or selector writes; both ends of the history remained readable.

The selector still grows with leaf count and tape seal groups and is
rewritten in full. No device timing, interrupted syscall, power loss,
distributed election, parity service or ACK change was tested. Keep
the exact negative, independent replay and bounded carry as controls.
An actual expansion must pay for new address and proof coverage,
replace the selected generation without changing ordinals and
retire the old copy. The file limit is a refusal, not that solution.
