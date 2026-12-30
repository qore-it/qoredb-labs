# Heddle: names and positions in nine 8 B lines

**At three touches per slot, the name miss still reads seven lines; the
capacity minimum of six name lines needs at least two extra touches per
four slots.** The constructed nine-line layout mixes the two fields
without overlapping bits. It charges 72 B per four slots, 56 B for a name
miss, and 24 B for an isolated change. The 24 B change touches every line
holding any part of the changed slot, including lines shared with a
neighbor. Small exact placement checks are in
[`heddle/`](../../crates/goals/tests/heddle.rs).

## Bound for perfect packing

A slot is a 12 B big-endian name suffix and a six-byte little-endian
ordinal: 18 B, or fractional lines of 8 B. For `b` multiple of four,
`L = 9b/4` full lines hold `18b` bytes exactly. Let `T` be the sum over
slots of the number of lines containing any bit of that slot, and write
`T = 3b + E`. Each slot needs at least three lines because `18 > 2*8`, so
`E >= 0`.

Let `U` be the number of name lines: lines holding any name bit. A name
miss must read each of them; position-only lines are not read. Two
independent floors apply.

1. **Capacity.** The `12b` name bytes occupy 8 B lines, so
   `8U >= 12b`, hence `U >= 3b/2`.
2. **Incidence.** Each slot's 12 B name spans at least two lines, giving
   at least `2b` slot-name-line incidences. On the `L-U` position-only
   lines, perfect packing fills all 8 B; no slot has more than 6 position
   bytes, so each such line contains at least two slots. Thus
   `T >= 2b + 2(L-U)`. Substituting `L = 9b/4` and `T = 3b+E` gives
   `U >= ceil((7b/2 - E)/2)`.

Therefore

```
U >= max(3b/2, ceil((7b/2 - E)/2)).
```

At `E=0` this is `7b/4` lines (56 B for `b=4`). At `E=b/2` the capacity
floor, `3b/2` lines (48 B), takes over.

## Tight mixtures and limits

Partition into four-slot blocks. The **constructed Heddle block** has
`U=7`, three touches per slot (`T=12`, `E=0`). A **pure-column block**
stores 48 B of contiguous suffixes (six name-only lines) then 24 B of
contiguous ordinals (three position-only lines): `U=6`, `T=14`, `E=2`.
The ordinal column has two slots straddling boundaries, giving exactly
the two extra touches. Mixing `t` pure-column blocks with `b/4 - t`
constructed blocks gives

```
E = 2t,   U = 7b/4 - t = (7b/2 - E)/2,
```

matching the bound for every even `E` from 0 through `b/2`. For an odd
**allowance** use the preceding even `E`: the ceiling is the same.
For `E > b/2` the capacity floor `3b/2` is already attained
at `E=b/2`. The finite check records 44 grid cases for `b=4,8,12,16`,
14 tight mixtures, 20 odd-`E` ceiling cases and 24 saturated-cap cases.

## Exact 72 B layout

Lines are 8 B, 8 B aligned. A slot has suffix bytes `s[0..12]` and
six-byte ordinal `o[0..6]` little-endian.

```
line 0   s0[0..8]
line 1   s1[0..8]
line 2   s2[0..8]
line 3   s3[0..8]
line 4   s0[8..12] || s1[8..12]
line 5   s2[8..12] || o2[0..4]
line 6   s3[8..12] || o3[0..4]
line 7   o0[0..6]  || o2[4..6]
line 8   o1[0..6]  || o3[4..6]
```

The two position-only lines pair slot 0 with slot 2's high two bytes and
slot 1 with slot 3's. Slot lines are therefore `{0,4,7}`, `{1,4,8}`,
`{2,5,7}`, `{3,6,8}`: each slot has three line touches, two name-bearing
lines, and one or two position-bearing lines. A miss reads lines 0–6
(56 B) and never lines 7–8. An isolated change writes 24 B, including
the shared line 4/5/6/7/8 bytes of its neighbor unchanged.

The wide layout keeps the same three-touch promise but stores 48 B of
separate suffixes followed by four little-endian `u64` positions:
80 B, ten lines. Each suffix spans two lines and each position occupies
one, so an isolated change is still 24 B and a miss reads 48 B. The tile
costs 8 B more per four slots. Because an 8 B position fills a
position-only line by itself, the short-layout two-incidence step fails:
`U=6` with `E=0` is legal in the wide layout even though the short screen
requires `U>=7`. Narrow positions run from 1 through `2^48-1`.
Both layouts reject zero. Wide positions round-trip `2^48` through
the tested `u64::MAX` boundary without overwriting neighboring fields.

## Unequal demand, padding and partial visits

The derivation assumes equal 12 B suffix and 6 B position demand, full
lines, and `4 | b`. With unequal slot demand, replace the per-slot
minima by the actual `ceil((name_i+position_i)/8)`, `ceil(name_i/8)`,
and total name bytes; the simple `2b` and `3b` terms no longer apply.
With `b` not a multiple of four, `ceil(9b/4)` lines include padding: a
position-only line can then hold one slot plus padding. The explicit
`b=2` five-line check has `U=3, T=6, E=0` and four padding bytes, below
the unqualified screen's `U>=4`; two position-only lines have single
incidence. That is why the main bound requires exact packing.

For nonuniform visits, charge only changed slots. If slot 0 is unchanged
and `b-1` slots update, each updated slot still needs three line touches,
so total touches are at least `3(b-1)`, and changed lines are at least
`ceil(18(b-1)/8) = 9b/4 - 2` (for `4|b`). On the constructed `b=4`
layout, updating slots 1–3 touches 8 of 9 lines and 9 incidences; the
bound itself is 7 lines and 9 touches. Do not charge `3b` touches to a
leaf that changed only some slots. In particular the [Pitch](pitch.md)
weekly witness leaves slot 0 unchanged in some leaves and changes three
slots per arrival; only the constructed layout's actual 24 B isolated
change (or the union of its changed lines) is priced there, with no
uniform-visits credit.

The [independent byte allocation](../../crates/goals/tests/heddle/check.rs)
fills each line by arbitrary fragments. Keep the minimum touches
for each sorted residual-capacity vector; future allocations depend
only on that vector. At a six-line scan there is no room to mix,
so optimize both lanes separately. Across 574,340 transitions,
minimum name and position touches are 8 and 6 for all four slots,
but **6 and 3** when slot zero does not change. Spread zero's
ordinal two bytes at a time across the three lines for the other
ordinals. This sacrifices slot zero's isolated update bound. See
[Welt](welt.md) for the general nonuniform test.

For a partial last tile omit every unused line in increasing line
order, keeping the same masks on those retained. One, two and three
slots respectively need 24, 40 and 56 B. Miss scans take 16, 24 and
40 B. This rounds the last group without assuming nonexistent
members, or giving away the cost of a shared line.

## Verification and output

The Rust test exercises real byte changes and retained neighbors for
every slot in both layouts, verifies all 12 stored/query name bytes
against misses, checks line alignment and exact raw offsets, rejects
zero and, in the short layout, `>48-bit` ordinals (also on update), and
uses little-endian ordinals and the first 8/last 4 bytes of each
big-endian suffix. The finite module checks block mixtures, all 15
nonempty update masks for one constructed block, the 7-line/9-touch
`b-1` bound, Pitch's three-slot nonuniform case, and the padding and
wide-layout screen counterexamples.

The test emits `QOREDB_HEDDLE` with schema `qoredb-goals/heddle/v1`,
the protocol SHA-256, `tile_bytes:72`, `scan_bytes:56`,
`changed_bytes:24`, `wide_tile_bytes:80`, and `synthetic:true`,
`hardware_timing:false`, `qualification_evidence:false`,
`promotion:false`, `deployment_authorized:false`. Debug and release
emit identical compact JSON. No cross-slot mutation appears; bit
comparisons cover every suffix byte. Limits: this is a logical byte
layout and synthetic finite proof, not a device transfer test or
qualification evidence; unequal demand and padded tiles require their
own bound. [Notch](notch.md) prices these mappings. [Replay](spool-replay.md).
