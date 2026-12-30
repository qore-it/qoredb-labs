# Landing page shapes and offset bounds

Companion to [the landing protocol](landing-protocol.md). This is the
bounded codec and page-charge check in
[the landing test](../../crates/goals/tests/landing/codec.rs); it does not price
the whole system or allocate a PB history.

A literal arrival record is a 16 B scoped ID. At `j=0` one 512 B page holds
32 IDs in arrival order and the ordinal is the zero-based slot. For `j=1..5`
each record is `16+j` bytes: the ID followed by a little-endian `j`-byte
relative ordinal. Page capacity is `floor(512/(16+j))`; unused bytes are
charged padding. Within a tile records may occupy any physical slot/page:
offsets are relative to the tile, not the page or physical slot.

Take `D = 15,560,640,000` and `L_j = max(32, 2^(8j))`. A tile is the largest
multiple of page capacity not exceeding `L_j`, capped at `D` for `j=5`.
Full tiles and the separate partial last tile are charged by their own
page counts; a partial tile is not rounded up to a whole tile.

| j | record B | slots/page | tile slots | full tiles | partial slots | day pages |
|---:|---:|---:|---:|---:|---:|---:|
| 0 | 16 | 32 | 32 | 486,270,000 | 0 | 486,270,000 |
| 1 | 17 | 30 | 240 | 64,836,000 | 0 | 518,688,000 |
| 2 | 18 | 28 | 65,520 | 237,494 | 33,120 | 555,737,143 |
| 3 | 19 | 26 | 16,777,202 | 927 | 8,173,746 | 598,486,154 |
| 4 | 20 | 25 | 4,294,967,275 | 3 | 2,675,738,175 | 622,425,600 |
| 5 | 21 | 24 | 15,560,640,000 | 1 | 0 | 648,360,000 |

`D` exceeds `u32::MAX` but is below `2^40`; the whole-day case needs a
five-byte offset. Values `slots` and `tile` in the report are capacity per
page and slots per tile.

## Checked evidence

* Real `[u8; 512]` pages are encoded, decoded and checked for all six
  shapes. The 165 full-page slots use names sharing their first 15
  bytes within each page. All six shapes also accept the all-zero ID
  at position zero: the used count is trusted, not a padding sentinel.
* Each page checks little-endian offsets, arbitrary physical order within a
  tile, trailing padding, partial pages, unused-slot padding, and the
  separate partial last tile.
* Bounds cover first overflow before `L_j`, capacity overflow at `j=0`, the
  first `u32`-crossing absolute ordinal for every shape, `D-1`, and the first
  absolute overflow at `D`; `j=5` also checks distinct values around
  `u32::MAX`, `2^32`, `2*2^32`, and `3*2^32`, plus 40-bit encoding overflow.
* Negative controls use a trusted external `(scope, day, ID -> absolute)`
  binding: wrong tile, shifted binding, wrong scope/day, wrong page,
  corrupted IDs, offsets, padding, unused slots, and truncated/wrapped
  offset bytes are rejected. This is a codec oracle, **not** a directory
  given to the file trial. Ordinals here are zero-based within one day,
  not evidence of an unlimited absolute counter.

The report exposes `rows` with `j`, `slots`, `tile`, `day_pages` and layout
detail, 28 verified page reads, six additional all-zero checks and 124
control checks including 30 wrong bindings and 32 byte corruptions.
No PB allocation, promotion, deployment or timing. The
[service comparison](landing.md) checks all six row shapes independently.
