# Rivet: arrival-time endpoints and bounded relocation

Labs `08732f73`, 2026-12-30. [Protocol](rivet-protocol.md) ·
[Main test](../../crates/reference/tests/rivet.rs) ·
[Format](../../crates/reference/tests/rivet/format.rs) ·
[Placement](../../crates/reference/tests/rivet/placement.rs) ·
[Lookup](../../crates/reference/tests/rivet/lookup.rs) ·
[Checks](../../crates/reference/tests/rivet/checks.rs) ·
[Collision trial](../../crates/reference/tests/rivet/collision.rs) ·
[Replay and pins](rivet-replay.md).

**An eight-byte hint can be issued without knowing the eventual member
set.** All 107 ordinary decisions remained retrievable after moves
without changing the old answer bytes. Prefer a vacant endpoint before
moving an earlier member: this saved 60,264 written bytes on the same
fixture. Neither rule avoided [forced corrections](vise.md). This is a
single-writer file exercise, not a service fit or a production format.

## Representation

One domain identifies `(scope, full 128-bit name)`.  The name splits into two
64-bit halves; each endpoint is `(scope, side, value)`. A 512 B membership
page has an 8 B page tag and 36 slots of `(opposite 8 B, six-byte ordinal)`.
The checked selector holds each page's full owner, tag, count, digest and link.
The tag is not identity evidence. The [ordinary fixture](../../crates/reference/tests/shoal/fixture.rs)
has short, padded IDs. Other trials use the full width including zero
and maximal halves, equal halves and the same name in two scopes.
The 88 B tape record is Recompose's 80 B fields with the side in conflict
bit 7 plus the chosen 64-bit half. The original conflict tags 0–2
leave this bit available. Use a bounded breadth-first search from the
chosen side to an endpoint with room. Move a member to its opposite
endpoint along each edge of the path. If one side exhausts its budget,
try the other. Failure to finish the search is not proof of infeasibility.

A correction is a 512 B page at `(position-1)/63`: bits 0..62 are presence
and 63 fields hold missing halves.  The first move sets that ordinal's slot;
later moves verify it and never change it, including a move back.  Old
ordinal replay reads tape and checks the correction block when present.
If the bit is clear it must **also** read the chosen endpoint page
and match the unique ordinal. Forward lookup tries both endpoints
on a miss; a hit binds the tape and applicable correction, even with
a front entry. Before release recheck policy, selected root and all
consulted evidence. This doubles actual blob reads here, not in
[Ballast's optimistic controls](ballast-service.md).

## Observed file trial

Both [matched arms](../../crates/reference/tests/rivet/challenge.rs)
use capacity 36, 16 full endpoint expansions **per side** and an
eight-position front. Issue one decision per switch; settle after
each eight and the final three. Use the same 107 submissions, including
eight non-writes and 16 IDs on both branches. Left-first tries a
path from the left even if the right has room. Spare-first consults
the selected counts and chooses the right immediately if the left is
full and the right isn't. Neither uses later IDs.

| Clean work | Left first | Spare first |
|---|---:|---:|
| Right at issue / relocations | 0 / 55 | 55 / 0 |
| Endpoint / tape / correction sector writes | 162 / 124 / 55 | 107 / 124 / 0 |
| Blob writes B | 174,592 | 118,272 |
| Selector writes B | 238,102 | 234,598 |
| Allocator writes B | 1,368 | 928 |
| Total B, read back again | 414,062 | 353,798 |
| Independent transition validation reads B | 658,432 | 516,096 |
| Selector/allocator reads B outside readback | 705,562 | 695,242 |
| Peak simultaneous staged file contents B | 55,096 | 52,760 |
| Final selector B | 4,374 | 4,278 |
| Final audit bytes, separate | 39,936 | 38,912 |
| Lookup exercise blob reads B | 1,172,480 | 900,096 |
| Lookup exercise selector reads B | 1,740,852 | 1,702,644 |

The peak counts old and new live blobs, both selector files, the
staged selector and the four-byte allocator, not filesystem overhead
or process memory. Both finish with 57 endpoint pages and 19 tape
sectors. Left-first additionally needs two correction sectors with
55 set bits. The 14.6% saving **isn't** a dense-packing result: only
107 of 2,052 membership slots are used. Each reopen matched 107 name
and 107 position lookups, rejected 107 changed intents and served 76
misses with 152 page reads including release and no tape or correction
reads. The audit and fixture are not available as a lookup map.

## Publication and counterexamples

The [gate](../../crates/reference/tests/rivet/gate.rs) is a single
in-process authority. Check the actual selected slot and predecessor,
issue fresh file IDs, sync and read back staged files. The independent
[delta check](../../crates/reference/tests/rivet/delta.rs) compares
the complete affected old and new sets by ordinal and scoped name.
Only the supplied decision may be added. Reconstruct correction
additions from the original tapes of moved members. Compare the
partial tape sector byte-for-byte except the one append, verify
unchanged links and exact retirement sets. A valid new digest alone
cannot authorize an identity change. Recheck both orders for the
bounded front before dropping its authority.

The left-first hazard run rechecked 4,400 decisions both ways across
moves and compared all earlier tape bytes and correction slots.
A pending miss became stale at the read-only decision 52 with event
heads still 32 and 20. Revocation then regrant invalidated both pending
lookups and the old reader. A physically withheld unrelated page
stayed byte-identical across an update: seven page reads including
validation and two page writes among 30 pages. A missing second
candidate blocked a miss and installation, not just hits.

Before selection two abandoned blobs (1,024 B) and a 351 B staged
selector were discarded. After selection fence the next installation
until the old root matching `prev` supplies the retirement difference.
Reopen reclaimed two files and an exact lost-reply retry wrote nothing.
Of 343 blobs written, 263 were retired, two abandoned and 78 still
selected. Release refused damage, missing evidence and selector rollback.
Challenge staging with re-sealed old and new identities, old and new
tape content and old and new correction slots. All six failed, as did
aliasing, omitted retirement, allocator rollback, stale proposals,
settling damaged data and a ninth unresolved decision.

The arbitrary-128-bit cap-1 collision trial exercised multi-hop movement
(four relocations, one repeated and one back move on five capsules), a
six-edge saturated component refused as infeasible before writes without
forgetting members, a reserve-budget-1 refusal and a budget-2 success with
back movement. The [file witnesses](../../crates/reference/tests/rivet/graphs.rs)
also ran all six Vise continuations from identical sealed prefixes at
each of capacities 1 and 2 under both policies. Every run actually
changed exactly 2/4 or 8/16 old endpoints. At capacity 2 spare-first
still made 16 moves including new members versus 22–24 left-first.
With [Ballast's](ballast.md) 36-edge saturated core at capacity 3,
four new offers to two-member leaves each forced a separate page
write, without a single relocation.

## Limits

Caps are explicit: positions 1,024, pages 128, tape sectors 64, correction
sectors 8, correction slots 63 per sector, page cap 1..36 and BFS
budget 1..64. The tape cap actually stops growth by position 373;
other limits can bind sooner. File IDs are 32-bit and ordinals in
slots 48-bit. Neither can wrap or be reinterpreted at another width.
Tape appends use immutable copy-on-write sector files and never alter old
record bytes; root metadata and tape sector files are copied per append.
No full-history page scan occurs on a normal update, but the selector encodes
all page/tape/correction descriptors and grows within its caps. The
interruption model keeps the trusted digest, policy and cleanup flag
alive, not a process restart. Refusal at capacity protects earlier data
but cannot serve indefinite growth. A real expansion needs a checked
switch to new custody while old ordinals and both lookups still work,
including issued corrections, readback and reclamation. No power-loss, crash,
concurrency, election, physical latency, qualification, promotion or
production claim.
