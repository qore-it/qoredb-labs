# Welt finite controls

Labs `db19041f`, 2026-12-30. Bounded independent verification for
[Welt](welt-protocol.md). Source:
[`welt_finite.rs`](../../crates/goals/tests/notch/welt_finite.rs).
Generated placements only; no device, population or promotion claim.

## Lower bound

Let `U` lines contain name bits, `z=L-U` be position-only, and
`slack=gL-b(s+o)`. A visited slot needs at least `ceil((s+o)/g)` lines
and at least `ceil(s/g)` name lines. Split each visited slot's lines
into name-bearing and position-only lines. For position-only line `j`,
let `n_j` be the number of visited slots present, `m_j` in `{0,1}` the
unvisited slot presence, `q_j=g-p_j` padding and `r_j` unvisited
position bits. Define deficit `d_j=2-n_j`.

For positive deficit:

| line | `d_j` | charged | at least |
|---|---:|---|---|
| empty (`n=0,m=0`) | 2 | `q_j=g` | `2(g-o)` |
| unvisited only (`n=0,m=1`) | 2 | `q_j+r_j=g` | `2(g-o)` |
| one visited (`n=1,m=0`) | 1 | `q_j` | `g-o` |
| one visited + unvisited (`n=1,m=1`) | 1 | `q_j+r_j=g-v` | `g-o` |

The last row uses visited position bits `v<=o`. Lines with `n_j>=2`
have `d_j<=0`; dropping those negative terms still gives an upper
bound on total deficit. Since `g/2<=o<g` implies `g>=2(g-o)`, every positive deficit
times `(g-o)` is covered by charged `q_j+r_j`. Summing over
position-only lines gives positive deficits at most
`floor((slack+o)/(g-o))`, because total position-only padding is at
most `slack` and total unvisited position bits are at most `o`.
Therefore

```
T >= max((b-1)ceil((s+o)/g),
         (b-1)ceil(s/g) + max(0, 2z - floor((slack+o)/(g-o))))
```

for `g/2<=o<g`. At `o=g` the denominator vanishes; a position line is
full alone, so use the first bound only.

The `+o` credit is essential. With `b=3,s=1,o=2,g=3,L=3,U=1,z=2`,
`slack=0`, put all three names in line 0, split unvisited slot 0's
positions one bit into line 1 and one into line 2, and give each
visited slot its two positions in one position-only line. Then `T=4`
and the bound is 4; omitting the unvisited credit gives the false
bound 6.

## Finite placement enumeration

Each generated placement assigns every slot's name and position bits
to named lines with capacity `g`, derives `U,z,slack`, checks each
rotation of the unvisited slot, and compares `T` against the
bound. All 20 configurations checked below have zero violations; for
every row the minimum `T` is identical across all unvisited-slot
rotations. Totals: 78,918 placements, 232,920 rotation checks, 5,250
tight checks (180 at zero slack, 5,070 at positive slack), 227,670
strictly above-bound checks, and maximum tile slack 7.

| `b` | `s` | `o` | `g` | `L` | slack | placements | checks | min `T` | tight | strict |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 2 | 1 | 1 | 2 | 2 | 0 | 6 | 12 | 1 | 8 | 4 |
| 2 | 1 | 1 | 2 | 3 | 2 | 54 | 108 | 1 | 48 | 60 |
| 3 | 1 | 1 | 2 | 3 | 0 | 90 | 270 | 2 | 54 | 216 |
| 3 | 1 | 1 | 2 | 4 | 2 | 1,440 | 4,320 | 2 | 432 | 3,888 |
| 2 | 1 | 2 | 3 | 2 | 0 | 10 | 20 | 1 | 4 | 16 |
| 2 | 1 | 2 | 3 | 3 | 3 | 207 | 414 | 1 | 36 | 378 |
| 2 | 1 | 2 | 3 | 4 | 6 | 1,284 | 2,568 | 1 | 144 | 2,424 |
| 3 | 1 | 2 | 3 | 3 | 0 | 417 | 1,251 | 2 | 36 | 1,215 |
| 3 | 1 | 2 | 3 | 4 | 3 | 20,652 | 61,956 | 2 | 216 | 61,740 |
| 2 | 1 | 2 | 4 | 2 | 2 | 26 | 52 | 1 | 12 | 40 |
| 2 | 1 | 2 | 4 | 3 | 6 | 297 | 594 | 1 | 78 | 516 |
| 3 | 1 | 2 | 4 | 3 | 3 | 2,955 | 8,865 | 2 | 450 | 8,415 |
| 3 | 1 | 2 | 4 | 4 | 7 | 48,300 | 144,900 | 2 | 2,988 | 141,912 |
| 2 | 1 | 3 | 4 | 2 | 0 | 14 | 28 | 1 | 4 | 24 |
| 2 | 1 | 3 | 4 | 3 | 4 | 555 | 1,110 | 1 | 48 | 1,062 |
| 3 | 1 | 3 | 4 | 3 | 0 | 1,230 | 3,690 | 2 | 18 | 3,672 |
| 2 | 2 | 2 | 4 | 2 | 0 | 19 | 38 | 1 | 8 | 30 |
| 2 | 2 | 2 | 4 | 3 | 4 | 849 | 1,698 | 1 | 90 | 1,608 |
| 2 | 1 | 2 | 2 | 3 | 0 | 33 | 66 | 2 | 48 | 18 |
| 2 | 1 | 2 | 2 | 4 | 2 | 480 | 960 | 2 | 528 | 432 |

Positive tile slack can coexist with a tight bound: at
`b=2,s=1,o=2,g=4,L=2,U=1`, leaving 2 padding bits gives `T=1`, tight
for `bound=1`. The bound itself can have a gap: at
`b=3,s=1,o=2,g=3,L=3,U=2,z=1,slack=0`, `T=3` while the incidence
bound is 2 (`gap=1`), because the two name lines' capacity forces a
visited position split across the lone position-only line. Thus the
inequality is safe but not always attained.

## Heddle-like partial tiles

Using the exact 12 B name / 6 B position fields in 8 B line units and
retaining only lines touched by slots `0..b-1`:

| slots | lines | name lines | position-only | bytes | scan bytes | slack | `T` | bound |
|---:|---:|---:|---:|---:|---:|---:|---|---:|
| 1 | 3 | 2 | 1 | 24 | 16 | 6 | `[0]` | 0 |
| 2 | 5 | 3 | 2 | 40 | 24 | 4 | `[3,3]` | 3 |
| 3 | 7 | 5 | 2 | 56 | 40 | 2 | `[6,6,6]` | 6 |
| 4 | 9 | 7 | 2 | 72 | 56 | 0 | `[9,9,9,9]` | 9 |

Each row's bound is attained for every unvisited-slot rotation; the
first three rows carry 6, 4 and 2 padding bytes respectively.

## Tight six-line scan at zero padding

A second four-slot placement uses six fully packed 12 B name lines and
three position-only lines. The names are contiguous by slot; lines
6–8 each hold 2 B of slot 0's ordinal plus 6 B of one neighbor
(slots 1, 2, 3 respectively). This gives `L=9,U=6,z=3,slack=0`, slot
touches `[5,3,3,3]`, and with slot 0 unvisited `T=9`. Both bound terms
equal 9, scan is 6 lines (48 B), and active touches are 9 for the
three visited slots even with zero padding. Other unvisited rotations
give `T=[9,11,11,11]`, all at least the bound.

## Verification and limits

`verify()` asserts all field totals, line capacities, disjointness,
rotation checks and witnesses, and returns the formula, all case rows,
slack/spare-credit witnesses, partial-tile rows and tight layout. It
uses only Rust `std` and `serde_json`; the finite module is a logical
bit/byte check, not an integrated price, reachable placement,
population, hardware-timing, qualification or deployment claim.
