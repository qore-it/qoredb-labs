# One-page routing must encode the effective page map

R4 with R2. [Protocol](page-colours-protocol.md) · [Marker](../../crates/goals/tests/page_colours.rs) ·
[Bound](../../crates/goals/tests/page_colours/bound.rs) ·
[Route/page reads](../../crates/goals/tests/page_colours/route.rs) ·
[Exhaustion](../../crates/goals/tests/page_colours/model.rs) ·
[Histories](../../crates/goals/tests/page_colours/history.rs)

For one key, `d` recorded positions carry a permutation of `d` effective
ranks. Let `f(i)` be the page answer for recorded pin `i` and `g(r)` the
page answer for effective rank `r`, including all advice available to the
route. A permutation `π` can be covered only when `f(i)=g(π(i))` for every
`i`: otherwise one of the two lookups names a page without its winner. The
evidence is synthetic; `QOREDB_PAGE_COLOURS` carries the schema, frozen
protocol digest and all false timing, qualification, promotion and
deployment flags.

## Proof and scope

For a fixed pair `(f,g)`, matching answer classes have sizes `c_p ≤ b`, the
page capacity. The compatible permutations are exactly the bijections that
map each `f` class onto the same-labelled `g` class, so their count is
`∏ c_p!`. Concentrating versions into full groups of `b` maximises this
product at `M=(b!)^floor(d/b)·(d%b)!`. Hence answer pairs (and therefore
advice states) must number at least

```
A = d! / M = multinomial(d; b,...,b,r),  r=d%b
floor_bits = floor(log2 A) = floor(log2(d!/M))
```

Offline regrouping does not escape this: the bound is per fixed `(f,g)`
pair, independent of how the layout was chosen after seeing the order. A
fixed recording layout attains `A` distinct `g` maps; a fixed effective
layout attains `A` distinct `f` maps. The number is a conservative
information floor, not an achievable schedule for every history, and does
not exclude adaptive routing or extra durable copies.

## Measured small exhaustion (`d=6`, `b=2`)

The pair enumerator counts the matched-cut condition `f(i)=g(π(i))` for
all six positions across 720 permutations, 15 full-page pairings, 90
labeled partitions and 8,100 answer pairs (5,832,000 pair-permutation
checks). Every pair covered exactly 8 permutations (`min=max=8`, total
64,800), requiring 90 pairs and `floor_bits=6`. Fixed recording and fixed
effective layouts each use 90 answer pairs covering 8; all 10,800
`(permutation, pairing)` offline-regrouping cases produce 1,350 pairs
covering 8.

A separate cross-cut sweep checks every one of the 36 `(recorded pin,
effective bound)` cuts per permutation, not just matched cuts: fixed
recording and fixed effective each check 25,920 cuts with 4,320
same-winner agreements; the offline all-pairing sweep checks 388,800 cuts
with 64,800 same-winner agreements, verifying page containment for both
axis winners.

Counterexamples: swapping two versions across pages rejects the reused
answer pair in both axis-preserving directions (2 rejections,
`cross_page_pair_covered=false`). At `d=7, b=6`, the seventh version separates
the recorded winner page (1) from the effective winner page (0); the floor
is 2 bits, versus 0 bits for `d=6, b=6`.

## Immutable-version model checks

Following `query-semantics.md` §§1–3, 5–6, the fixture appends a **new
immutable version** for every put, delete, restore and late correction,
with predecessor links. Tombstones compete in both selectors: `latest` is
the newest visible version including deletes and reports `Deleted` rather
than resurrecting an older live version; an effective bound uses the
declared `(effective, versionId)` tie profile with the same tombstone
competition. A branch inherits its parent snapshot through the fork
immutably; a private branch delete or late correction appends locally and
never rewrites the parent snapshot (asserted against the pre-branch clone).

The route is a real sorted temporal separator index built from the
snapshot, plus a recorded-order separator list; it is queried before the
independent full-scan oracle and never receives the oracle winner. A
lookup names a page, then actually reads that page's selector entries under
the visible read context and selection rules. Outcomes distinguish
`Selected` (live or deleted), `Absent`, `Missing`, `Denied` and `Revoked`.
Missing-page, denied-data and revoked-view probes must return those
distinct outcomes, never absence. Deliberate negative controls reject an
empty-index false negative and reject a skip-deleted resurrecting selector
on deleted-latest lookups; all rejected counts are reported. The logical
price includes 64 clock bits plus `ceil(log2 pages)` addressing bits
per version. This is not the actual RAM of the test: it constructs
both sorted vectors with explicit IDs and a visible-ID list per
snapshot. No application gets those lists for free.

Measured across 3 histories and 17 created versions (21 snapshots: 18 base,
3 inherited; 1 immutable-parent check): 512 snapshot/bound pairs, 1,024
axis lookups, 702 selected page reads, 107 axis agreements, 154
disagreements, 48 ties (9 involving late corrections), 123 deleted winners,
251 no-eligible pairs, 4 deletes, 2 restores and 3 late corrections. All
702 missing-page checks returned `Missing`, all 702 denied checks returned
`Denied`, and all 1,024 revoked checks returned `Revoked`. Negative controls
rejected 702 false negatives and 123 resurrecting older-live results. The
21 snapshot route indexes charged 55 separator entries / 3,587 bits.

## Lower-bound table (capacity 6)

`F` is `1,991,360,000` at 2 PB and `9,991,360,000` at 10 PB; independent
keys are `floor(901·F/d)`. Bits are exact integers from
`bits_per_key(d,6)`. Copies multiply the whole per-key total independently.

| d | floor bits/key | keys 2 PB | 2 PB bits, 1 copy | 2 PB bits, 4 copies | keys 10 PB | 10 PB bits, 1 copy | 10 PB bits, 4 copies |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 | 0 | 299,035,893,333 | 0 | 0 | 1,500,369,226,666 | 0 | 0 |
| 7 | 2 | 256,316,480,000 | 512,632,960,000 | 2,050,531,840,000 | 1,286,030,765,714 | 2,572,061,531,428 | 10,288,246,125,712 |
| 12 | 9 | 149,517,946,666 | 1,345,661,519,994 | 5,382,646,079,976 | 750,184,613,333 | 6,751,661,519,997 | 27,006,646,079,988 |
| 24 | 41 | 74,758,973,333 | 3,065,117,906,653 | 12,260,471,626,612 | 375,092,306,666 | 15,378,784,573,306 | 61,515,138,293,224 |
| 96 | 346 | 18,689,743,333 | 6,466,651,193,218 | 25,866,604,772,872 | 93,773,076,666 | 32,445,484,526,436 | 129,781,938,105,744 |
| 384 | 2,140 | 4,672,435,833 | 9,999,012,682,620 | 39,996,050,730,480 | 23,443,269,166 | 50,168,596,015,240 | 200,674,384,060,960 |
| 1,536 | 11,619 | 1,168,108,958 | 13,572,257,983,002 | 54,289,031,932,008 | 5,860,817,291 | 68,096,836,104,129 | 272,387,344,416,516 |

The version-ordered control pays a full exact 64-bit clock vector **plus
charged page-separator metadata** `d·(64+ceil(log2 ceil(d/6)))` bits/key:
384, 455, 780, 1,584, 6,528, 26,880 and 110,592 for the same rows. At
`d=1,536`, 10 PB one copy, that is 648,159,505,846,272 bits against
68,096,836,104,129 lower-bound bits. At `d=6, b=6` the floor is zero
because one page holds all six versions.

Separate escapes (not credited in the table): increasing page capacity to
12 gives floors 0, 0, 0, 21, 267, 1,825, 10,358; capacity 24 gives 0, 0, 0,
0, 182, 1,483, 8,990. A second paid probe is also outside the one-probe
model. No hardware timing, performance, qualification or deployment claim
is made; the floor assumes independent complete keys with no shared-history
double counting. The finite fixture checks the declared tie profile and
semantics on small histories; it is not a flat QoreDB engine proof.
