# What does it cost to replace a home and a cold zone together?

**None of 156 modeled cases fits with readback of all replacement
targets.** Without readback, 27 fit the shared pool and 23 also fit
the independent link and endpoint screens. At 2 PB with two helpers,
even choosing an ideal balanced cold code and waiving readback
cannot cover the joint loss. This is not a timing replay.

[Protocol](triad-protocol.md) · [Floor protocol](triad-floor-protocol.md) ·
[Inputs](../../crates/goals/tests/triad_cost/plans.rs) · [Model](../../crates/goals/tests/triad_cost/model.rs) ·
[Checks](../../crates/goals/tests/triad_cost/checks.rs) · [Floor test](../../crates/goals/tests/triad_floor.rs) ·
[Decision](triad.md) · [Replay](triad-replay.md)

## Terms and the 156-row COST ledger

Use decimal bytes and B/s. `P` is retained payload at 2 or 10 PB,
`D = 8.64 × 10¹² B` one hot day, `C = P−D`, and `M` all metadata.
Control keeps four complete copies (`H = P+M`) with no separate
archive and loses one home. Three, Edge and Triad keep four homes
(`H = D+M`) and four cold zones for `C`. They lose a home and a cold
zone simultaneously. Control has 12 rows. Each detached layout has
48: two helper counts × two locator widths × six mix and privacy
combinations × two sizes. No spare and no audit overlap.

The [Mix plan](mix-plan.json) has 100 frames/s, each carrying
1 MB useful. `(small,bulk)` is `(200,9)`, `(1000,5)` or `(1800,1)`.
Half of small requests commit a 1,000 B update; a bulk write commits
100,000 B. Let `u = small/2+bulk` be committed updates per frame.
The metadata bill `m` is 128 B per position including failures and
read-only outcomes, 32 B per committed update and, on the private
arm, 128 B per private insertion (`small/4`). The paid locator adds
`48u` B per frame. Control and the free-locator arm add zero.
Then `M = mP/1,000,000` and `g = 100,000,000+100m` B/s.

Use the [Mix ledger](../../tools/mix-cost.nu) with no hot-key,
spill or staging surcharge:

```
reloc      = ceil((P+M)/86,400,000)
live_read  = 200,000,000 + 6400*(small+bulk) + 6*g + reloc
live_write = 4*g + reloc + 200*small*250
```

Charge 0.1% movement daily, 64 B first read per request, two tail
transfers and four times growth for a subscriber catching up on
30 days in ten, four home writes and two copies of discarded input.
Detached archive read is 100 MB/s; write is **four times**
`ceil(100,000,000*z)`. Both are zero for Control.

Take zone fraction `z` and repair read fraction `r` from the
[packet comparison](triad.md#how-much-storage-does-a-direct-read-require),
both zero for Control. Use `T = 604,800 s` and `A = 2,592,000 s`.
There are two home helpers and `k` cold helpers, where applicable.

```
cold_zone        = ceil(C*z)
cold_repair_read = ceil(C*r)
home_helper      = ceil(H/2)
cold_helper      = ceil(cold_repair_read/k) or zero for Control
home_restore     = ceil(H/T)
cold_restore     = ceil(cold_zone/T)
restore_incoming = home_restore + ceil(cold_repair_read/T)
restore_target   = home_restore + cold_restore
audit            = ceil((4*H+4*cold_zone)/A)
S0 = live_read + live_write + archive_read + archive_write
     + audit + restore_incoming + restore_target
S1 = S0 + restore_target
```

Assign the urgent 450 GB to **one** target: the cold replacement
or the Control home. Its weekly rate alone exceeds 500 MB/s in
every row. No top-up was necessary for this rate test; it does
not demonstrate the first unit actually arrives in 900 seconds.
The [repair plan](repair-plan.json) provides 5 GB/s per PB before
reserve, 4 GB/s per PB usable. `S0` waives target readback; `S1`
charges it. Both omit readback of new archive growth.

Price each helper rate as `ceil(helper/T)`. On a shared route sum
the two rates; on independent routes take the larger. The cap per
link is 0.8 GB/s per PB. For the separate endpoint sensitivity,
assume balanced sources, all point payload on the older tier when
present, and independent replacements. Let `Q` be 200 MB/s there,
zero for Control. Check the larger of each pair of rates below
against the usable cap per PB. Omit nonexistent cold endpoints.

| Endpoint | Home | Cold | GB/s per PB |
|---|---|---|---:|
| Source reads | helper rate + `ceil(H/A) + ceil((live_read+archive_read−Q)/2)` | helper rate + `ceil(cold_zone/A) + ceil(Q/k)` | 1.28 |
| Ingress | `home_restore` | `ceil(cold_repair_read/T)` | 1.80 |
| Target writes | `home_restore+g` | `cold_restore+archive_write_per_zone` | 1.92 |

### Minima by layout (minimum `S0 / S1`, B/s)

| Layout | 2 PB | 10 PB |
|---|---:|---:|
| Control | 11,282,783,599 / 14,689,661,906 | 51,447,607,585 / 68,481,999,120 |
| Three | 9,268,215,700 / 11,851,945,860 | 39,732,863,319 / 52,637,228,400 |
| Edge | 7,759,474,959 / 9,849,316,230 | 32,404,016,758 / 42,830,365,966 |
| Triad | 8,140,602,534 / 10,175,567,262 | 34,343,051,446 / 44,494,065,557 |

### Which layouts fit the limited screens (rows passing)

| Layout (rows) | `S0<=cap` | `S1<=cap` | co-link | indep-link | endpoint | `S0`+indep+endpoint |
|---|---:|---:|---:|---:|---:|---:|
| Control (12) | 0 | 0 | 0 | 0 | 0 | 0 |
| Three (48) | 4 | 0 | 40 | 48 | 48 | 4 |
| Edge (48) | 15 | 0 | 24 | 24 | 48 | 11 |
| Triad (48) | 8 | 0 | 32 | 48 | 48 | 8 |
| **All (156)** | **27** | **0** | **96** | **120** | **144** | **23** |

Of the 23 rows in the final column, only four pass at 2 PB, all
Edge with three helpers. At 10 PB, seven are Edge with three helpers,
four Three and eight Triad. With two helpers Edge misses both link
screens; Three and Triad pass independent links but lose 8 and 16
of their 24 rows respectively when co-routed. An extra 200 MB/s
stream reduces the pool-only `S0` passes from 27 to 22.

## Continuous 8-case FLOOR

Use the lightest `200+9/shared` frame (30,240 B/frame), with no
locator, padding or spare. Relax the fixed code and per-zone
rounding. Each balanced zone contains independent information `f`
per original byte. Rebuilding its contents needs at least `f`.
Given one helper's entire state, the other `k−1` helpers together
must supply at least `1−f`: that state and the restored zone must
reconstruct everything. Sum over the `k` choices. Hence for direct
helper transfers use `rho = max(f, k*(1−f)/(k−1))`.
With `d = 86,400`, `U = 100,000,000` and `live = live_read + live_write`:

```
B = live + U + 4*f*U + 4*(H+f*C)/(30*d) + (2*H+(f+rho)*C)/(7*d)
R = (H+f*C)/(7*d)
```

Relaxed allows `1/2 ≤ f ≤ 1`; direct uses the necessary condition
`f ≥ 7/12`. Each rate is affine on either side of `f = k/(2k−1)`.
Minimize `B` and `B+R` **separately** using both endpoints and
this breakpoint. On each piece `(cap−B)/R` is monotone or constant;
check the largest affordable whole ppm and its successor. The
corner column shows `120f` for exact arithmetic, not a sampling grid.

| PB | k | rule | corners `120f` | min `B` | min `B+R` | max readback (ppm) |
|---:|---:|---|---:|---:|---:|---:|
| 2 | 2 | relaxed | 60/80/120 | 8,399,944,093 | 10,160,526,103 | none |
| 2 | 2 | direct | 70/80/120 | 8,414,985,245 | 10,449,949,971 | none |
| 2 | 3 | relaxed | 60/72/120 | 7,576,795,944 | 9,337,377,955 | 240,377 |
| 2 | 3 | direct | 70/72/120 | 7,729,028,455 | 9,763,993,181 | 133,157 |
| 10 | 2 | relaxed | 60/80/120 | 35,661,281,893 | 44,552,510,582 | 481,156 |
| 10 | 2 | direct | 70/80/120 | 35,661,281,893 | 45,870,741,034 | 421,659 |
| 10 | 3 | relaxed | 60/72/120 | 31,648,145,502 | 40,422,484,127 | 951,850 |
| 10 | 3 | direct | 70/72/120 | 32,278,038,212 | 42,429,052,322 | 760,708 |

`none` means `B` already exceeds the cap. Even with three helpers,
no direct-read requirement and the best case at 10 PB, only
95.185% of readback fits. The remaining work cannot be assumed free.

## Comparison and limits

[D018](repair-018.md) also archived metadata; these homes retain
it all. [D019](topology-019.md) showed that switching to individual
point reads could push an eight-site case from 7.852 to 8.106 GB/s.
Here the query term gives one read byte per useful byte, without
pricing search, extra lookups, misses or amplification. We have
not replayed the 192 Mix calendars. The results also omit physical
timing, CPU, trusted placement, skew, cleanup, correlated failures,
growing audit stock and pricing of extra equipment. A lower bound
below capacity is not a feasible schedule or a qualified deployment.
