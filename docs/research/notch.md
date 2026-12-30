# Notch: smaller membership entries still need a route

**Sharing four bytes of each ID with the route helps. It does not
fund this design.** At 2 PB the best priced layout not already
excluded by the resident exact-minimum test needs **8,002,680,506
B/s** against 8 GB/s. That is before renewing even one separator,
serving additional retries or paying for search. It has 29 slots per
leaf, radius two, 32 high bits and six-byte positions. Omitting
movement inputs changes the decision; so does allowing a different
route on misses. Neither concession implements an exact lookup.

[Protocol](notch-protocol.md) · [Prices](../../crates/goals/tests/notch/screen.rs) ·
[Transfers](../../crates/goals/tests/notch/transfer.rs) ·
[Replacement](../../crates/goals/tests/notch/charges.rs) · [Replay](spool-replay.md)

## One fixed geometry, several histories

Use [Fret](fret.md)'s two-scope populations with the [Thimble](thimble.md)
ledger. Keep 100 MB/s useful ingest, 180,100 fresh checks/s, 200,000
successful points/s, the additional clock read and audit, 3×64 MB/s
ranges, movement, one hot day, 20% reserve, a home and two cold sites
missing, seven-day replacement, 30-day audit and checked growth.
Retain `96N` bytes on the ordered tape and archive `96T` new bytes
for `T=108,924,480,000` decisions per week. No rebate for already
protected hot work. Hold each placement fixed over five loss classes.
Each panel reassembles 4,805 Folio reference prices, checks Line Share,
Ballast and the 8/2 [Shuttle](shuttle.md) price, and checks the reduced
price search against all 60,016 placements at the example points.

Sweep `h=0…64` prefix bits, `b=4…64` slots and radius `d=1…6`.
Use `ceil((128−h)/8)` suffix bytes and six- or eight-byte positions.
Only canonical spare bits are allowed. Try contiguous rows, separate
lanes, and, where the suffix uses 12 B and position 6 B, two mixed
layouts. This gives 101,016 choices at each checkpoint. The main screen
uses 8 B transfers. Round each leaf or separate lane independently.

Require a fixed geometry to support **every** tested distribution.
If the exact-minimum advice lower bound on any one exceeds
2,048 GB, exclude it. For the rate use the largest reachable burst
stock for that geometry. The same fresh work is possible on every
population by construction; don't add stock or advice from different
histories. The memory test is a necessary capacity test, not a
claim that the remaining alternatives have a resident implementation.
At 10 PB all 23,790 geometries fail it. With arbitrary gap cuts,
22 layout choices at 10 PB pass the two preliminary screens, but
they get no cut renewal or proof service.

## How a leaf changes

Each working path displaces `d` old members and appends one member.
On visit `j` starting at one, each full leaf changes slot `b−j` and
the destination changes slot `j`. Honor the last partial group in
each scope. Charge each touched line for two copy writes, parity
write, all three readbacks and one old parity input. Every changed
slot is isolated; no unsupported claim that a device can do this,
especially during loss.

* Read all name-bearing lines of the target. For each intervening
  full leaf read the displaced slot's lines, and for the target read
  only its missing position lines. Grant the locations of extrema.
  Read occupied fragments sharing a destination line before overwriting
  it. Empty slots and padding are known. Charge these reads at the
  selected code's [exposed price](spoke.md). This is a service
  sensitivity, not proof that a particular workload hits every
  worst-case loss address.
* [Heddle](heddle.md) packs four 18 B records into nine lines.
  For the last one to three slots keep only used lines. The
  `spare-zero` alternative changes the **first** tile. Use six
  pure name lines, then three lines containing two bytes of slot
  zero's position and six of another position. Slot zero needs
  five touches but does not change on these paths. Other slots
  still need three. A general insert cannot count on sparing slot
  zero. This concession is given to the challenger.

## The 2 PB decision

| Assumptions | Best B/s | Within rate |
|---|---:|---:|
| No memory test, exposed reads | 7,912,767,757 | 2,979 / 101,016 |
| Flexible monotone separators, exposed reads | 7,971,855,066 | 101 / 78,152 |
| Exact cuts, logical widths and direct scan only | 7,943,671,190 | 2,772 / 66,048 |
| Exact cuts, aligned, direct scan only | 7,979,082,250 | 85 / 66,048 |
| Same cheap screen plus literal unaligned cut updates | 8,009,339,050 | 0 / 66,048 |
| Exposed scan, no additional old inputs | 7,995,733,791 | 9 / 66,048 |
| Include movement but grant shared destination input | 8,001,496,991 | 0 / 66,048 |
| Also read the shared lines | 8,002,680,506 | 0 / 66,048 |
| Same, only 64-bit positions | 8,011,454,348 | 0 / 31,154 |
| Renew one aligned cut per distinct boundary | 8,004,121,306 | 0 / 66,048 |
| Renew each changed cut immediately | 8,043,022,906 | 0 / 66,048 |

The direct rows grant the cheapest compatible [stock and growth
codes separately](ballast.md), no additional movement reads and
free verification. The logical row also ignores line alignment.
Keeping the last day's arrivals hot instead of draining lowers that
logical result to 7,920,471,370 B/s. The exposed rows keep the same
code on old and new bytes within each plane. No row credits a fresh
day of backlog every week.

The earlier whole-bit estimate would have admitted 28/2. Directed
counting instead requires 2,057,153,670,838 B on that width at 32
high bits. For 29/2 it requires at least 1,986,303,969,113 B. The
winning data layout has 188,668,304,016 leaves of 528 B and a 400 B
name scan. It changes 7,842,562,560,000 B before protection, reads
3,485,583,360,000 additional movement bytes and 715,789,440,000
shared destination bytes. Point mask 30, membership triangle 1 and
ten spokes on tape win. At 1,801 extra retries and 1,801 independent
reverse requests/s the minimum rises to 8,032,178,840. Grant one
membership leaf for the retry plus two straddling tape reads for
each direction. This is not an arrival forecast.

There are 217,848,960,000 changed minima but 7,780,320,000 distinct
ones. Even the latter charge assumes a way to maintain exact coverage
between changes for free. The literal metadata control uses 88 B per
leaf: 12 B cut, 8 B address, count, format, two 32 B seals and
padding. Charge weekly change of each touched descriptor and a 32 B
seal per tape sector. The resulting extra 38,121,446,913,408 B stock
and 29,409,609,600,000 B new writes before protection put the price
at 8,407,589,242 B/s. A 16 B dispatch record per prefix and scope,
even empty, would add 137,438,953,472 B of stock. Access paths, map
maintenance, transactional publication and search aren't included.

## File geometry and replacement

Hold `b=8,d=2,h=32` fixed. With no RAM screen, mixed data costs
7,936,674,944 B/s; contiguous rows 7,940,997,344, pure columns
7,953,552,886. At 32 B units rows cost 8,069,713,229 and columns
8,179,214,029. Even at 8 B the exact routing count alone needs
6,891,045,492,713 B. The [file control](spool.md) paid for
whole-owner publication and proofs. Its per-answer pins would
need 143,457,574,400,000 B for the old names at 2 PB; this is not
a hidden assumption of the cheaper service.

For a separate transition, concentrate the larger scope in one
prefix and give it perfect density. Moving that owner from 18 to
20 B per slot needs 48,425,892,480,000 B old plus 53,806,547,200,000 B
new at 2 PB (213,688,858,880,000 B with nine- and fourteen-spoke
protection respectively). One direct read of the old bytes and
checked protected output of the new in one week costs 448,642,082
B/s. Even granting a free ordinary membership service beyond basic
stock, the total is 8,208,257,860 B/s. It needs at least two week
equivalents of that generous margin; not a schedule. At 10 PB the
same comparison gives 28,761,450,785 B/s. Neither includes protecting
the overlap for a full audit cycle.

Counting outstanding hot positions, the short field can cover 2,551
more complete weeks at 2 PB, 2,418 at 10 PB at this decision rate.
Even 64 bits are finite. A concentrated prefix needs checked,
incremental subdivision and promotion before exhaustion; a new
generation cannot require changing the original logical source.

**Decision:** keep prefix-based identity reconstruction and the
separate answer tape as controls. Stop relying on a free resident
route or a complete cut rewrite on each move. [Welt](welt.md)
tests whether another bit layout could save the latter duty.
