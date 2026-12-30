# One XOR map encodes a prefix code for recent and permanent targets

Labs `4f6b2e64`, 2026-12-30. [Protocol](prefix-route-protocol.md) ·
[main test](../../crates/reference/tests/prefix_route.rs) ·
[checks](../../crates/reference/tests/prefix_route/checks.rs) ·
[route](../../crates/reference/tests/prefix_route/route.rs) ·
[files](../../crates/reference/tests/prefix_route/files.rs) ·
[install](../../crates/reference/tests/prefix_route/install.rs) ·
[compare](../../crates/reference/tests/prefix_route/compare.rs).

**The shorter code lost to a simpler map.** Two bounded regions hold three-cell
XOR maps keyed by `(16 B scoped name, depth)`. A member follows its prefix
codeword to a recent-page leaf or permanent cohort leaf; nonmembers reach an
arbitrary valid leaf and fail the full scoped-name check. Lookup checks the
protected front first, then the region map and one page. An explicit, verified
empty-region bit can skip a cold membership probe. All hits, even those in
the front, require the sealed capsule. No index scan, second membership
probe or oracle feeds a fresh-name lookup.

## Files, front and transitions

The test uses the branched 52-decision fixture plus 55 generated hot submissions:
107 capsules, 8 nonwrites, 16 shared main/side IDs, 107 exact retries and 107
changed intents refused. Recent pages hold 32 names in arrival order;
`base + slot + 1` gives the ordinal. Two 32-member batches settle to four
immutable permanent pages (21 + 11 entries each), chosen by a paid two-page
pilot map. Settlement 2 empties and reclaims the third recent page entirely;
**3 recent pages remain** (75 occupied slots with 32 stale entries from settled
members), with 4 permanent pages. Final route leaves are `[4, 2]`; route
**179 B** (71 map, 98 tree incl. 52 pilot, 10 headers), root **1,231 B**, page
seals 224 B, capsule seals 704 B ([codec](../../crates/reference/tests/prefix_route/codec.rs)).

Cold reopen retains the original trusted selector and reads only the root. The 107
cold hits read **107 page sectors and 127 capsule sectors**; 76 fresh misses
read **76 page sectors and 0 capsule sectors**; all 107 changed intents were
refused. **1,079 live replays** across cuts use a separate oracle meter. The
read-only decision at position 52 checks a nonempty front and unchanged
business head, invalidates an old miss and replays a lost front reply.
Both homes stage in the **inactive** slot. After one rename, and even after
both before selection, neither home releases the staged root. An old reader
cannot release its result after a page is withdrawn. Re-sealed misdirection
and omission fail the coverage check. The test also refuses revoked
requests, stale owners, a ninth position, a missing route and damaged
pages or capsules. A missing front capsule blocks replay; changed bytes
also block flush. With 30 slots used, the publisher accepts two more
names, not eight, before requiring a flush. A blocked second permanent
page leaves the blocker untouched and cleans up the first.

## Balanced versus skewed labels

On the 81 region-0 names; permanent pages are `ceil(count/21)` and every
total includes page seals (128 B balanced; 224 B skewed):

| Population | Pages | Fixed prefix | Variable prefix | Fixed label | Flat page | Directory |
|---|---:|---|---|---|---|---|
| 20/20/20/21 | 4 | 162 eq, 93 route, 221 total | 162 eq, 93, 221 | 49 map, 32 target, 209 | 49 map, 16 ids, **193** | 1,539 |
| 78/1/1/1 | 4+1+1+1 | 162 eq, 153 route, 377 | **86 eq**, 140 route, 364 | 49 map, 92 target, 365 | 63 map, 28 ids, **315** | 1,695 |

Skewed variable prefix has 36 map B, 99 tree B (48 pilot), 140 route B and wins
equations against fixed, but the **single flat page-label map wins overall**:
3-bit labels in a 63 B map + seven 4 B page IDs + 224 B seals = 315 B, versus 364 B
variable and 365 B fixed-label. It drops tree and pilot by naming one of seven
physical pages directly. Balanced flat also wins (193 B). These are encoded-byte
counts, not a weighted speedup or a timing claim.

## Work and meter semantics

`work` snapshots the service meter after the main transitions and replay checks;
it includes failed-plan staging, published pages, failed validations and
abandoned/retired work. `fault_work` is the cumulative meter after later fault
probes, not a delta. `oracle` is separate. The **full index is revalidated
linearly on every flush and settle**: the transition proof reads all old pages
and the known front and resolves every old member in every region, while `Root`
encoding/decoding also checks the complete directory and rewrites all routes.
`page_read_sectors` (work 1,725) includes validation and compiler reads.
`verify_read` (769,648 B: append readback plus completed transition page
checks) overlaps this counter; `rebuild_input_bytes` (40,960 B: last page
and region reads) is a subset. Work also includes 137 capsule sector reads,
108 writes of 104 B including the interrupted append, 30 region rebuilds
and 251,260 B each of home writes and readback. Of 25 pages written, 12
were retired, six abandoned and seven selected. Peak: eight live pages,
1,838 B for one root and **3,540 B for an old/new pair** per home.
These are file bytes, not process memory. Cold work including changed
retries reads 292 page/256 capsule sectors; the oracle adds 1,315
page/1,281 capsule sectors ([access](../../crates/reference/tests/prefix_route/access.rs),
[root](../../crates/reference/tests/prefix_route/root.rs)).

## Limits and assumptions

This is a trusted serial log and in-process gate, not consensus, authority or
power-loss safety. Gate denial/stale epochs are synthetic and create **no
lasting permission or authorization**. Old copies are kept: recent pages retain
32 stale entries, capsules are never erased, and retirement removes only
unselected page files, not backups. Regions are fixed by
`shard(name) & 1`; limits are 512 region members, 64 leaves, depth 16, u8 labels,
2^24 map cells, u16 recent labels and u32 physical IDs. The key codec
embeds one of two scopes and seven printable bytes, not arbitrary 128-bit
caller names. No takeover after losing the trusted selector, atomic vote
or guaranteed progress past map refusal is shown. Root serialization
on append and the global recheck on flush or settlement stop this static
compiler as a renewal design. The file batches are not the whole-day
calendars of [Ferry](ferry.md) and [Landing](landing.md).

[Replay and pins](ferry-replay.md). No hardware, qualification or release claim.
