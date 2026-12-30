# Does one additional page resolve a deep temporal key?

An adaptive path puts exact recorded/effective clocks in a separately
addressed 512 B navigation page in recording order, reads at most 16
such pages, chooses one six-entry selector page by ordinals, and then
the body. On modest keys this removes the need for a resident page map,
but at 2 PB with 3× ranges even one direct sector leaves only
**2,779,557 B/s** of the named P-loss margin. One monthly audit lower
bound is **14,767,205 B/s**, so the audit-only screen has residual
**-11,987,647 B/s** and zero full-occupancy fits across all 961 cyclic
mask pairs. No strict placement survives the 2 PB cyclic range-3
audit-only screen. The 10 PB screen fits under the optimistic split
(audit-only residual 12,738,181,164 B/s), but that is conditional
arithmetic, not qualification.

[Protocol](clock-page-protocol.md) ·
[Marker](../../crates/goals/tests/clock_page.rs) ·
[Page model](../../crates/goals/tests/clock_page/page.rs) ·
[Range](../../crates/goals/tests/clock_page/range.rs) ·
[Histories and damage](../../crates/goals/tests/clock_page/fixtures.rs) ·
[Layout](../../crates/goals/tests/clock_page/layout.rs) ·
[Cuts](../../crates/goals/tests/clock_page/cuts.rs) ·
[Price](../../crates/goals/tests/clock_page/price.rs)

## Protocol and flags

The test pins `clock-page-protocol.md` to `4bb06fc7…5fee4` and carries
the second-growth, page-colours and Folio digests. One compact JSON line
with marker `QOREDB_CLOCK_PAGE` has schema `qoredb-goals/clock-page/v1`,
`synthetic:true`, `hardware_timing:false`, `qualification_evidence:false`,
`promotion:false`, `deployment_authorized:false`. Debug output is
deterministic; release byte matching is checked separately. No engine,
deployment, installation, real fault injection or production change is
included.

## Bounded page model, trusted counts and semantics

Sparse layout: a 32 B page header stores kind, format, count, generation,
key, page index, total pages and checksum. A 16 B navigation entry stores
an unsigned sparse recorded position and a signed effective clock;
`floor((512-32)/16)=30` entries fit one page. A selector entry is 80 B,
so `floor((512-32)/80)=6` fit, matching Folio's version slots. The body
is counted as two 512 B sectors when live and allowed; a tombstone selects
without a body. Dense contiguous recorded IDs store only the 8 B effective
clock (base implicit), giving 60 entries/page and zero navigation reads
for recorded pins; effective bounds still read the clock page. Lookup
reads navigation pages only, chooses `selector_page = rank / 6` (cheap
ordinal addressing), then reads that selector page and verifies clocks.
The trusted cut descriptor supplies the expected entry count; every
navigation and selector page read checks its count against the trusted
count for that page. A resealed empty or incomplete page therefore
returns `Incomplete`, never false `Absent`. The independent full scan is
test-only and is never called by lookup or range; range reconstructs
versions from selector entries and does not consult `pages.versions`.

Histories cover sparse global transaction positions, distinct signed
effective times (including negatives), ties by `(effective, recorded)`,
late corrections with older times, tombstones, restores, a sibling branch
diverging from an old fork, and a 34-version two-page snapshot. Measured
validation across 3 cases, 4 branches, 54 created versions and 58
snapshots (54 base, 4 inherited; 1 immutable-parent check, 1
sibling-divergence check):

* 3,706 lookups against the separate scan: 3,419 selected, 2,891 live,
  528 deleted, 287 absent, 254 ties, 58 late-correction ties, 2,488 pins
  inside history, 19 old-fork lookups, 596 multi-page lookups; all exact.
* 10 damage probes: missing/corrupted/stale navigation each 10;
  missing/corrupted/stale selector each 10; denied navigation and
  selector 10 each; revoked 10; all return distinct failure/revoked
  outcomes. 10 resealed-empty lookups return `Incomplete` (10
  `incomplete_nav_checks`; false negatives rejected 10), 3 resurrection
  controls and 3 older-live resurrection controls are rejected.
* 10 reopen and 10 move checks agree; 3 histories receive later appends
  (6 append checks) and 3 old navigation pages are stale for new
  generations. Range: 3 checks agree, 3 sparse-gap ranges return
  `Empty`, 2 over-budget ranges refuse, missing/corrupted/incomplete page
  ranges fail 3 each (`range_incomplete_checks=3`). Resealing a
  selector with a different clock from its navigation entry also
  fails on all three ranges. These checks assume trusted installation:
  counts alone cannot exclude a coordinated rewrite preserving both
  counts and checksums.

## Exact bytes and deeper histories

All bytes are exact integer page accounting; nav and selector totals
include headers, entries and padding separately. Resident clocks are
16 B/version (sparse) or 8 B/version + 8 B base (dense).

| d | nav pages | nav hdr/entry/pad | selector pages | selector hdr/entry/pad | resident | dense pages | dense total | dense resident | floor bits | control bits |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 6 | 1 | 32/96/384 | 1 | 32/480/0 | 96 | 1 | 512 | 56 | 0 | 384 |
| 24 | 1 | 32/384/96 | 4 | 128/1920/0 | 384 | 1 | 512 | 200 | 41 | 1,584 |
| 30 | 1 | 32/480/0 | 5 | 160/2400/0 | 480 | 1 | 512 | 248 | 60 | 2,010 |
| 31 | 2 | 64/496/464 | 6 | 192/2480/400 | 496 | 1 | 512 | 256 | 65 | 2,077 |
| 32 | 2 | 64/512/448 | 6 | 192/2560/320 | 512 | 1 | 512 | 264 | 69 | 2,144 |
| 384 | 13 | 416/6144/96 | 64 | 2048/30720/0 | 6,144 | 7 | 3,584 | 3,080 | 2,140 | 26,880 |
| 1,536 | 52 | 1,664/24,576/384 | 256 | 8,192/122,880/0 | 24,576 | 26 | 13,312 | 12,296 | 11,619 | 110,592 |

Depth 24 fits one navigation page; first overflow is **31** (two pages,
bounded multi-page reads). Depth 384 needs 13 pages and reads all 13 for
an effective bound; 13 sectors = 6,656 B per lookup. Depths above 16
pages refuse: depth 1,536 needs 52 pages, reads one page, reports
`TooDeep`, and does not traverse. Dense recorded pins take zero navigation
reads versus one sparse; effective bounds still read one page on modest
keys. The page-colours floor is a control only (41 bits at d=24, 2,140
at d=384; control vector 384·(64+6)=26,880 bits). The floor names a
selector page before the first read; the adaptive path pays a page read
then uses `rank/6`, with the winning rank unknown until clocks are read.
Repeated clocks are not assumed; fixtures use arbitrary signed clocks and
ties.

Page-colours floor bits are aggregated **across all keys first**, then
rounded up once to bytes (`div_ceil(8)`), not per key. At `901·F`
versions (`F=1,991,360,000` at 2 PB, 9,991,360,000 at 10 PB), navigation
auxiliary pages are still large: depth 24 has 74,758,973,333 keys and
38,276,594,346,496 B one copy (four copies 153,106,377,385,984 B); depth
384 has 31,099,732,904,448 B one copy; depth 1,536 has
31,099,732,897,792 B one copy. All exceed the 2,048 GB resident
allowance, as does the sparse resident clock vector (28,707,445,759,872 B
at 2 PB). Aggregated page-colours floor at d=24 is 3,065,117,906,653
bits = **383,139,738,332 B** one copy at 2 PB (four copies
1,532,558,953,327 B fit 2,048 GB), and 15,378,784,573,306 bits =
**1,922,348,071,664 B** one copy at 10 PB (under 2,048 GB, so not
excluded one copy; four copies 7,689,392,286,653 B exceed). At 10 PB
d=31 one copy is 2,359,451,606,444 B, d=32 2,426,378,358,750 B, d=384
6,271,074,501,905 B and d=1,536 8,512,104,513,017 B, all excluded. At
2 PB four-copy d=384 is 4,999,506,341,310 B and d=1,536
6,786,128,991,501 B, both excluded.

## Scan, resident clocks and D054-inspired cuts

These are **D054-inspired logical controls, not a replay**. Each cut volume
clock vector is materialized once per snapshot: 32 B header plus 16 B
per exact sparse `(recorded, effective)` entry. The first rank lives
in the header; later ranks follow from the offset.
Each volume's exact bytes are rounded up to whole 512 B sectors; every
volume access is charged all its sectors. No per-query scan of an
unpriced all-clocks oracle is used, and no column compression is modeled.
The resident clock vector is likewise materialized once at 16 B/entry;
queries scan that materialized vector, not a freshly built copy. Complete
cut reads both volume vectors every query; partial cut reads the current
volume vector and probes the older one only when the current leaf does
not settle the answer. All 1,268 queries (94 at d=24, 1,174 at d=384)
agree with the independent scan and each other.

| d | queries | volume exact B / sectors / sector B | scan total/max | resident total/max (B/key) | adaptive total/max | complete total/max | partial total/max |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 24 | 94 | 448 / 2 / 1,024 | 536 / 6 | 251 / 3 (384) | 345 / 4 | 439 / 5 | 395 / 5 |
| 384 | 1,174 | 6,208 / 14 / 7,168 | 77,216 / 66 | 3,251 / 3 (6,144) | 11,493 / 16 | 19,687 / 17 | 15,550 / 17 |

The single-page adaptive read costs one extra sector over resident clocks.
At depth 384 the 13-page bounded fallback costs 16 sectors maximum
(13 navigation + selector + body), below a 64-selector scan but far above
resident or a single materialized cut. Partial cuts save the older-volume
vector read when the current volume settles the query; both cuts remain
priced and exact.

## Service demand, placement and strict loss classes

The original Folio ledger and 20% reserve are reused unchanged. One extra
direct navigation sector per successful lookup is
`200,000 × 512 = 102,400,000 B/s`. Retry under loss is charged as two
sectors (204,800,000 B/s); fallback scan adds `selector_pages−1` sectors
(307,200,000 B/s at d=24; 6,451,200,000 B/s at d=384). One-copy
installation/repair weekly charges are **stress scenario** values, not a
necessary lower bound; the decisive lower bound is **audit only** (Folio
base + one direct read + one monthly audit, `nav_bytes/month`). `urgent_450gb`
is checked from the shared ledger (2 PB cold 665,978,802 B/s passes,
home needs 480,568,458 B/s top-up; 10 PB cold 3,341,452,053 B/s).

All five GF(4) parallel classes are evaluated per mask pair; link checks
use the queried occupancy, never a fixed full-load probe, and full-fit
counts include links. Placement search considered all 961 `(P,R)` pairs
for cyclic/aligned bodies and 1×/3× ranges:

* **2 PB cyclic range 3 named split `p=15,r=16`**: base peak 7,894,820,443
  B/s (residual 105,179,557); one direct sector raises peak to 7,997,220,443
  (residual **2,779,557**; first common ppm 997,655; only 5 of 961 pairs
  fit full occupancy direct-only). Adding only the monthly audit lower
  bound 14,767,205 B/s raises peak to **8,011,987,647**, residual
  **-11,987,647 B/s**, first common ppm none. Across all 961 cyclic
  range-3 pairs the audit-only screen has **0** full fits (best remains
  `p=15,r=16`); the stress install+repair screen is separately labelled
  and also has 0 full fits (peak 8,201,851,707, residual -201,851,707).
* At 2 PB direct residual a one-sector retry allows only **5,428 lookups/s**
  and four-selector scan 1,809/s; after the audit-only residual is
  negative, degraded retry capacity is **0**. All 200,000 degraded probes
  cannot reconstruct at once. This is a rate screen, not a schedule.
* **10 PB cyclic range 3 named split**: base peak 27,085,326,529 (residual
  12,914,673,471); direct peak 27,187,726,529 (residual 12,812,273,471;
  first ppm 299,374); audit-only peak 27,261,818,836 (residual
  12,738,181,164; first ppm 300,586); stress peak 28,214,434,218 (residual
  11,785,565,782; first ppm 317,093). All 961 pairs fit on all four 10 PB
  screens under audit-only and stress; none fit the 2 PB cyclic range-3
  audit-only screen. Audit-only degraded retry capacity at 10 PB is
  24,879,260/s arithmetic only; stress is a labelled stress case, not a
  lower bound.
* **Deep fallback**: 13 navigation sectors = 1,331,200,000 B/s; even
  direct-only exceeds the 2 PB remnant. The 13-page audit-only screen has
  zero full fits at 2 PB (best peak 9,238,018,796, residual
  -1,238,018,796) and 961 conditional 10 PB full fits (peak 28,476,726,529,
  residual 11,523,273,471, first ppm 321,961) before any physical test.
  Installation/repair figures are stress rows only.
* **Dense versus sparse**: dense recorded pins remove the navigation read
  and halve navigation entry bytes, not the header (first dense overflow 61, not
  31), but effective bounds and loss-class endpoints remain. Neither
  navigation pages nor resident clock vectors fit 2,048 GB; only the
  page-colours floor at d=24 one copy fits 10 PB (1.922 TB) and four
  copies fit 2 PB through d=32, while at 10 PB d≥31 one copy and at both
  sizes four-copy d=384/1,536 exceed.

## Residual assumptions and limits

Trusted cut counts, exact 16 B sparse clock entries, 32 B volume headers,
512 B per-volume sector rounding and materialized resident/volume vectors
are explicit assumptions; no column encoding, compression, cache reuse,
per-query free oracle or hidden resident map is assumed. No false absence,
unbounded traversal or unpriced lookup survived: damage paths return
missing/corrupted/stale/denied/revoked/incomplete, depth above 16 pages
refuses, multi-page fallback is bounded and priced, and the scan oracle is
test-only. The 2 PB cyclic range-3 audit-only lower bound is negative, so
the family stops at the 2 PB gate without relaxing it. The 10 PB rate fit
and all controls remain conditional; a complete installation, independent
fault inventory, authorised physical tests, engine integration and any
deployment decision are still missing. No hardware timing, production,
training or qualification claim is made.
