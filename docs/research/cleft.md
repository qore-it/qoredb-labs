# Cleft: how much must a resident sorted route remember?

**Narrow leaves exhaust the routing budget even with perfect physical numbering.**
At 2 PB (`n=3,586,439,360,000`), `r=1, b=4` needs at least **7,529,046,446,354 B**
of one-copy route state by this information bound, over three times the whole
2,048 GB allowance. The last excluded capacity at `r=1` is `b=16`
(2,167,866,724,616 B); `b=17` first drops the lower bound to 2,045,375,895,911 B.
All capacities/occupancies here are lower bounds, not implementations or
hardware measurements.

[Protocol](cleft-protocol.md) · [Bound advice](../../crates/goals/tests/cleft/advice.rs) ·
[Scale/control rows](../../crates/goals/tests/cleft/report.rs) ·
[Finite checks](../../crates/goals/tests/cleft/finite.rs) ·
[Test/JSON entry](../../crates/goals/tests/cleft.rs) · [Shuttle](shuttle.md) ·
[Same-history bound](clamp.md) · [Replay](shuttle-replay.md)

## Count clusters that a fixed monotone route cannot distinguish

Put `n` distinct names in one 128-bit ordered space. Fix `w=r*b+1`, `g=floor(n/w)`
disjoint clusters, and `L=n−g*w` fixed leftover names. Reserve `L` keys and
partition the rest into `N=floor((2^128−L)/w)` disjoint `w`-key blocks.
Each cluster `i` receives `c_i` blocks in a dedicated subrange; a complete input
chooses one block per cluster and places its `w` consecutive names there.
The number of complete inputs is `∏c_i`. Under `sum(c_i)=N`, the integer
maximum is at capacities differing by at most one (`q` or `q+1`), so we use
that equalized family. All `g` clusters together contain `g*w` names and the
leftovers are outside every candidate block.

A fixed advice string gives a nondecreasing first logical page `p(x)`. The
logical pages are dense and there are at most `m≤n` nonempty leaves, so `p`
has at most `m−1≤n−1` strict increases even with arbitrary empty keys or
multi-page jumps between clusters. Any selected `w=rb+1` block contains `w`
hits; an `r`-page window from one first page holds at most `rb` names. Thus a
covered input must contain a strict increase inside its selected block.
A route with at most `n−1` increases can mark at most `n−1` blocks. If `k_i`
marked blocks lie in cluster `i`, the route covers at most `∏k_i` complete
inputs with `sum(k_i)≤n−1`; the cap-free maximum is again the equalized
integer product, with `k_i∈{floor((n−1)/g),ceil((n−1)/g)}`. At the reported
scale the block capacities are far above these `k_i`, so the caps are
nonbinding (asserted in every row).

Therefore distinct advice strings are at least `ceil(F/K)`, where `F=∏c_i`
and `K≤∏k_i`, and required one-copy state bytes are at least
`ceil(log2(F/K)/8)`. The proof charges one joint history, not a worst-case
cluster added to a different history.

`crates/goals/tests/cleft/advice.rs` exposes only
`pub fn bytes(n,b,r)->u128`, using the existing directed `folio_pilot/logs.rs`
intervals. It splits arguments above `2^70` around `q*2^k≤x<(q+1)*2^k` before
calling `logs::ln` (whose intermediate multiplication otherwise overflows
`u128` at these capacity sizes). Family logarithms use lower bounds; route
coverage uses upper bounds; division to bits and bytes rounds outward. Capacities
and `address_blocks` are exact decimal strings in JSON.

## Scale and neighbouring thresholds

The `rows` array is sorted by `pb` (2, 10) with `old_names`; `one_page` gives
all 29 `r=1` byte results for `b=4..32` at each scale. The 32 `(r,b)` cases per
scale (`r=1,2,3,4`, `b=4,8,16,21,24,32,36,64`) are in the compact JSON. Selected
one-copy lower bytes at 2 PB:

| b | r=1 | r=2 | r=3 | r=4 |
|---:|---:|---:|---:|---:|
| 4 | 7,529,046,446,354 | 4,140,563,449,600 | 2,848,249,129,905 | 2,167,866,724,616 |
| 16 | 2,167,866,724,616 | 1,103,779,918,741 | 738,144,121,901 | 553,635,490,761 |
| 21 | 1,667,589,949,343 | 843,105,647,293 | 562,442,726,572 | 421,327,088,582 |
| 24 | 1,464,172,017,718 | 738,144,121,901 | 491,934,728,996 | 368,323,614,654 |
| 32 | 1,103,779,918,741 | 553,635,490,761 | 368,323,614,654 | 275,527,103,455 |
| 64 | 553,635,490,761 | 275,527,103,455 | 182,810,508,679 | 136,564,992,783 |

Adjacent `b` thresholds (scan `1..2048`) for one and four complete copies
sharing 2,048 GB; `last` exceeds the budget and `first` does not:

| pb | copies | r=1 last/first | r=2 last/first | r=3 last/first | r=4 last/first |
|---:|---:|---:|---:|---:|---:|
| 2 | 1 | 16 / 17 | 8 / 9 | 5 / 6 | 4 / 5 |
| 2 | 4 | 69 / 70 | 34 / 35 | 23 / 24 | 17 / 18 |
| 10 | 1 | 84 / 85 | 42 / 43 | 28 / 29 | 21 / 22 |
| 10 | 4 | 331 / 332 | 165 / 166 | 110 / 111 | 82 / 83 |

The JSON also records adjacent `r` thresholds for every listed `b`. For
example at 10 PB, `b=64`, one copy last fails at `r=1` and first passes at
`r=2`; four copies first pass at `r=6`. These are lower-bound crossings, not
feasibility boundaries. Splitting into `s=2` or `4` independent scopes (each
charged separately on an equal split of names) moves the first non-excluded
`b` only to 18/18 at 2 PB `r=1` one copy and 71/71 four copies; a shared-advice
multi-scope calculation is different and is not claimed.

The packed-separator **upper control** assumes full leaves up to `b`, omits the
first-leaf cut, stores one full 128-bit separator for each remaining leaf in a
dense page address space (dense numbering, physical addresses and inverse free,
no alignment or headers). Its one-copy bytes are
`16*(ceil(n/b)−1)`, and it always sits above the lower bound for the listed
grid. Its own adjacent thresholds are much wider: at 2 PB `b=28/29` for one
copy and `112/113` for four; at 10 PB `140/141` and `562/563`. Thus the control
also fails the budget for narrow leaves, and full separators are only an upper
construction, not an optimal encoding.

Give the upper control [packed monotone cuts](../../crates/goals/tests/cleft/packed.rs)
as well, following the Elias–Fano references in [Select](select-024.json).
Group `r` full pages per window. For `m=ceil(n/(rb))−1` cuts, keep
`128−k` low bits each, `k=ceil(log₂ m)`. Mark bit `high(xᵢ)+i` in
`2^k+m−1` bits for zero-based cut `i`. Select the `i`th set bit and
subtract `i` to recover the high bits. The toy decoder checks 18,711
boundary queries including extremes and repeated high parts. Grant
unlimited decode time and known counts; no faster select structure,
online renewal, safety metadata or excess leaves are paid for.
At 2 PB `r=1`, 20 slots need 2,074,147,124,357 B and 21 need
1,977,014,391,694 B. Four copies first fit this representation at
83. At 10 PB the corresponding thresholds are 102 and 416. A static
directory fitting under those grants does not mean the store fits.

## Exact small exhaustion and controls

`finite::verify()` checks 120 ordered capacity tuples (93 unbalanced;
all strictly below the equalized product), 578 cap/budget interactions, and
seven exhaustive unknown-route subset cases over marked `w`-blocks with `n−1`
breakpoints, including unequal capacities, leftovers, `r=2`, and three clusters.
The marked-block relaxation attains the capped maximum, never exceeding
the cap-free upper product. It need not give a realizable placement.
Monotonicity and window controls enumerate all `2^6` two-page routes on three
two-name blocks (and `2^8` with an empty gap coordinate): monotone routes cover
at most one block, nonmonotone routes cover all three by oscillating between two
page indices, and allowing a `(r+1)`-page window lets a constant route cover all
blocks. Capacity cost depends on the `r`-page limit `rb`, not on consecutive
numbering alone. Arbitrary block ordering and empty separator gaps do not change
the count; page jumps still consume one strict increase.

## Limits

The theorem is only for monotone first-page maps with an `r`-page window and
one ordered scope. It is a necessary information count, not a construction,
existence result, adaptive-read cost or correctness claim, and we prove nothing
for nonmonotone maps. Do not give away the unordered set or sum this with a
different Pitch history. Compact JSON is deterministic and is checked in both
debug and release; synthetic is true and no qualification or deployment is authorized.
