# Ballast: what remains affordable with dense membership?

**A wider ordered answer can be cheaper to serve than a corrected
narrow one.** At 2 PB, paying for simple locators, seals and a
fully populated correction file gives **8,002,936,625 B/s** for the
88 B answer and **7,998,280,590** for 96 B with no correction. Both
exceed the cap if retry and reverse demand each reach just 1% of the
fresh check rate in the charged worst-access model. These are
controls, not a claim that every lookup takes its worst path.

[Protocol](ballast-protocol.md) · [Price code](../../crates/goals/tests/ballast/dense.rs) ·
[Forced growth](ballast.md) · [Hint pressure](vise.md) · [Replay](rivet-replay.md)

## Which probes can share protection?

Assume equal left/right inventories of fully occupied endpoint pages,
balanced new placements and dense writes. E.g. disjoint saturated
complete cores give balanced final sets. Grant fractional balance
within the last rotation and no stripe padding. Pay a whole last
membership sector. Keep [all the same duties](ballast.md#price-the-same-week)
but archive **all** `T` incoming names. Grant free addresses and
verification first. Use one fixed placement for all five loss
classes, then choose its minimum worst rate.

* Try all 31 point masks and 44 codes on each receipt plane. Compare
  free, two or three direct (one sector each), one exposed read and
  two reads on the same code exposed separately. One lookup does
  not generally cover a miss on two endpoints.
* For a pair use one triangle mask for both sides. In every chosen
  [Folio direction](folio.md) assign two of its four parallel lines
  to left tokens and two to right tokens. Rotate symbols **within**
  those lines. No lost pair can remove both direct copies for a
  left page and both copies for a right page. Unlike a parent/child
  [Dogleg](dogleg.md), the two tokens need not be related in advance.
  Charge four sectors in an exposed class, two elsewhere. There are
  17,280 loss/edge-pair checks per representative direction, and
  `31 × 31 × 44 = 42,284` paired layouts. This does not give balanced
  repair at the same price for arbitrary side skew, mixed-side pages
  or an additional arbitrary directory probe.

| 2 PB B/s | 28 slots, 88 B | 36 slots, 88 B | 36 slots, 96 B |
|---|---:|---:|---:|
| Free probes | 7,723,793,135 | 7,697,165,254 | 7,749,588,895 |
| Two direct | 7,908,215,535 | 7,881,587,654 | 7,934,011,295 |
| Two exposed | 8,048,196,054 | 8,019,864,537 | 8,072,288,178 |
| Paired | 7,922,685,040 | 7,894,604,527 | 7,947,028,168 |
| Paired + direct | 8,014,896,240 | 7,986,815,727 | 8,039,239,368 |
| Paired + exposed | 8,140,407,254 | 8,112,075,737 | 8,164,499,378 |
| Paired + metadata | 7,974,143,129 | 7,943,265,534 | 7,998,280,590 |
| Same + full corrections | 8,033,814,220 | 8,002,936,625 | 7,998,280,590 |
| Same + 1% each | 8,066,437,460 | 8,035,559,865 | 8,028,672,220 |

The 28/88 paired row reproduces [Crowding](crowding.md). For 36/88
the paired minimum uses point mask 30, membership mask 1 and a
ten-spoke tape. The 105,395,473 B/s margin is **before** locator
renewal, hits, proof and discovery. At 10 PB the corresponding
paired rate is 26,419,038,505 B/s. Lower pressure on a proportionally
larger installation does not recover the 2 PB margin.

## Locator, correction and replay sensitivities

For `n` old or new positions, charge 51 B per endpoint page (one
byte each for scope, side and count, eight each for token and
address, 32 for seal), 32 B per 512 B of tape rounded up, and one
correction bit per narrow position. The filled case adds a 512 B
page and 32 B seal per 63 positions rounded up. Give these streams
the membership code, dense storage and dense first writes. This
accounts for **bytes**, not the ability to discover, authenticate
and refresh them for free. The 36/88 case needs 25,254,510,493,356 B
of old metadata plus 30,968,619,235,616 B for a full correction
plane. Neither would fit resident; almost-empty tokens could cost
more. A spare bit is not proof of a negative.

Start again at the paired row without metadata to isolate read
pressure. A reverse answer takes up to two degraded tape sectors and,
when narrow, one degraded membership or correction sector. If the
reader must check a correction page **before** checking membership,
charge both. A retry checks both endpoints, up to two tape sectors
and, when narrow, a correction. At 36/88 the maximum additional rates
are 39,528 reverse/s with free choice, **29,646** with the adaptive
check, 23,717 retries/s or 106,943 additional degraded membership
probes/s. Each is maximized separately at one layout covering every
loss; the next request/s fails. Do not add these capacities. At 1,801
retries **and** 1,801 adaptive reverses/s the rate is 7,927,227,767
without metadata, at 18,010 each 8,026,295,278. Foreground latency,
search, spill, authority, per-link load and installation still matter.

## Change the history: actually reveal a suffix this week

Take [Vise's](vise.md) 36-slot interleaved trace at 2 PB, **not**
the saturated-leaf population. Start with narrow answers and no
prepaid exceptions. Even if all moves are done in one batch, some
suffix needs 25,286,038,704 correction sectors after hot relief.
That is 12,946,451,816,448 B before coding, or 88,682,706 B/s at
the cheapest checked output price. A different suffix can force at
least 38,901,598,272 tape sectors if rewriting the original token
instead. Count only these independent affected sectors, not a full
input read, and do not charge corrections twice.

| Optimistic 36-slot B/s | 2 PB |
|---|---:|
| Dense stock, final hot day, free probes | 7,685,105,141 |
| Add affected correction sectors | 7,773,787,847 |
| Also two direct fresh probes | 7,958,210,247 |
| Rewrite tape instead, free probes | 7,821,540,074 |
| Start wide everywhere, free probes | 7,736,584,948 |
| Give only known game prefix wide answers, free probes | 7,686,513,256 |

Here even stock and growth codes can differ for free. The last
row grants hindsight and ignores mixed-width addressing. It is
not a learned predictor. Restore the full week's duty and fixed
paired menu instead: the dense 36/88 control plus **drained**
correction writes costs 8,055,974,122 B/s, versus 8,087,415,008 for
rewriting tape. This gives away the old membership moves themselves,
but assumes every check incurs the paired loss charge. It is a
sensitivity, not a proof that the dispersed input demands that exact
probe stream. The [separate exclusion](ballast.md) needs no probe
assumption. All screens are synthetic; none measures a device.
