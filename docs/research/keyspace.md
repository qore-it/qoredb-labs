# An exact request home can still scatter too many writes

**Keep the checked split as a correctness control, not the cold
layout.** Putting each receipt in request-key order removed the
search over arrival days. It did not remove the need to update
unrelated pages. Under the 2 PB planning assumptions, even giving
away every receipt lookup, page boundary, merge input and routing decision
does not pay for a sufficiently scattered week. This rules out a
class of rank-local layouts, not all dictionaries or all installations.

[Protocol](keyspace-protocol.md) · [Joint assumptions](second-growth-protocol.md) ·
[File probe](../../crates/reference/tests/keyspace.rs) ·
[Cost test](../../crates/goals/tests/keyspace_price.rs) ·
[Replay](second-growth-replay.md)

## What changed

[Run Labels](run-labels.md) tried to remember which immutable run
an opaque ID had entered. Instead make the receipt's **current**
location depend on the ID itself. The ordered log still protects
the outcome immediately. The move is **after** the decision, not a
scattered update in a [voter](anchor-rank.md). Keep event bodies and
transaction order independent of the ID index.

The [file-backed tree](../../crates/reference/tests/keyspace/tree.rs)
packs four complete 128 B receipts into each 512 B leaf. A directory
page holds ten links, each with an eight-byte scoped low key, an
eight-byte address and a 32-byte digest. The root binds the domain
and branch identities. Compare the **full** scoped name on the leaf,
not the digest or the separator. This uses the earlier seven-character
IDs and two branches. The 128-bit workload below is a separate
optimistic model, not a claim that this codec supports it.

An insert reads one path, makes fresh pages, splits overflows and
propagates new separators to a fresh root. A split need not visit the
rest of the history. [The publisher](../../crates/reference/tests/keyspace/authority.rs)
re-reads the selected path and independently repeats the same
deterministic transformation from the oldest protected input. It
checks all staged roles against that result, including padding and
parity. A digest supplied by the builder is insufficient.
The two calculations share code; separate comparisons against
ordinary transactions and all earlier keys check the result.

Newer **hot** coverage may advance while that split is outstanding.
An actual change of cold predecessor or permission generation
invalidates the work. A negative at decision 51 for main `rq/0036`
was correct while the private branch had already decided it.
The main read-only decision 52 arrived during staging. Neither feed
head moved. Releasing the old miss failed; after selection the root
still held 52 in its tail. Treating only the cold cut as covered
would leave nine positions with the next full group. Redelivery
before and after archiving was not admitted as new work.

### What was observed

* The directory reached heights 1, 2 and 3 at decisions **1, 5 and
  30**. Sixteen leaf splits, 68 selected leaf writes and 73 internal
  writes replaced 120 pages. Only the current 21 pages were reachable.
  The writer retained a separate live-slot mask per active stripe.
* [Media](../../crates/reference/tests/keyspace/media.rs) encoded
  groups of up to three pages as seven sectors across four of sixteen
  logical sites, rotating as in [Folio](folio.md). Writes including
  abandoned work: 225,792 B; checked: 215,552 B. Rejected stale
  work did not require full readback. The trial read 369 cold sectors
  for update and admission and another 3,389 for test probes. It
  unlinked 164,864 B, leaving 60,928 B in 17 stripes (peak 64,512 B).
  A stripe cannot be freed on the loss of just one live reference.
* Two-home publications wrote 34,194 B and read back the same
  amount. With the final tail drained, one cold reader opened a
  **97 B** selected header without the builder. Hot capacity in
  this model is four slots, not the one-day workload assumption.
* Remove home B, reject stale A and reopen C. For **all 120 pairs**
  of unavailable storage sites, each pass checked 52 exact outcomes
  (eight non-writes), 52 changed intents and 76 absent requests.
  The 96 P-exposed pairs used 51,840 sectors together; the 24
  R-exposed pairs used 14,040. Maximum sectors per hit **and** miss
  were three and five respectively. Two representative pairs also
  checked 36 pinned branch points each against the ordinary store,
  using a separate unchanged in-memory encoded point plane.
* Re-sealed omission and changed intent bytes, a competing split,
  revocation followed by re-grant, a foreign scope, damaged and
  missing roles, and losing checked bytes before release all failed
  closed. An artificial 255-page budget stopped before allocating
  another stripe; the wider allocator continued at 255 and refused
  `u64` overflow. This is **not** a new wire format.

This is one fenced writer, trusted current selection and immutable
local files. Loss is simulated by withholding access. A probe also
checks file identity at release; it does not establish a distributed
lease. Cold reads grow with tree height, updates copy that path, and
coded padding, the retirement index, allocator high-water mark and
abandoned work all cost space. Serving does not use the retirement
map; restarting a writer safely would require persisting or rebuilding
that map and the allocator. Physical borrows must drain or be fenced
before retirement; see [the separate path test](path-lease.md).
No real site loss, election, crash recovery or protection timing.

## Can foresight rescue sorted packing?

In the [small exact comparison](../../crates/goals/tests/keyspace_price/packing.rs)
two old keys share a page. Three waves add distinct names. A new key
is due by the next boundary; drain all at the third. Keep any unchanged
page from the immediately preceding layout for free. An offline program
chooses which new keys to defer and **every** contiguous partition
into pages of up to four. For each new layout keep the minimum of
previous cost plus pages not reused. This suffices because the layout
and arrived set determine all remaining obligations. Independently
enumerating flush times and cut bits matched all 180 smaller histories.

The causal control sees wave sizes and the relative ranks **so far**.
At each observed prefix minimize the sum over all ways of interleaving
the next names, without seeing their actual ranks. This grants the
exact uniform distribution over schedules, no inference cost and full
repacking freedom. A learned policy with only those inputs cannot do
better in expectation on that distribution. There is no inference
about a customer distribution.

| Page outputs over all schedules | Waves 1/1/2 (180) | Waves 2/2/2 (2,520) |
|---|---:|---:|
| Immediate local splits | 720 | 12,420 |
| Repack from the left, reuse identical pages | 708 | 11,892 |
| Minimize just the current wave's writes | 696 | 11,634 |
| Same, combine waves 1 and 2 | 516 | 9,114 |
| Same, combine waves 2 and 3 | 522 | 7,488 |
| Best of those five **per trace**, with hindsight | 504 | 7,406 |
| Best causal rule over all layouts | 476 | 7,398 |
| Perfect future knowledge over all layouts | 472 | 7,362 |

For old ranks `{3,4}` followed by `{0,1}`, `{2,5}`, `{6,7}`, keep
the old page. Wait, write `{0,1,2}`, then `{5,6,7}`. Even the best
of the five simple rules costs three instead of two. Nevertheless
perfect foreknowledge saves only **36** outputs beyond the best
rank-only causal control across the larger panel. Before pursuing
that opportunity, check whether even perfect placement can fund
the adverse service obligation.

## A week that forces isolated page writes

Use the [same ledger](folio-service.md), one unavailable home and
two unavailable cold sites for a week. Let `D = 180,100 × 86,400
= 15,560,640,000`, `T = 7D` and `N = 1,801 F` old cold members.
Keep those old names in cold coverage; do not charge the initial hot
day. Of the **new** `T` outcomes at least `6D` must be cold at the
end. The planner can choose which day-equivalent stays hot. New
outcomes cannot already exist before the choice. Count only distinct
output pages required at the end, ignoring all intermediate work.

### Even several different orders per layout

Fix `L` orderings of the same `N+T` possible names. Allow each page
to use any of them, even with no fee for consulting all routes.
Require each page's keys to fit within **w consecutive ranks of
the full cold set** in its chosen ordering. At `w=4` this includes
all ordinary sorted four-slot partitions, even with free repartitioning.
Larger `w` grants arbitrary packing inside a wider interval.

Select a new name, then rule out the nearest `w−1` names on
either side in each order as further selections. Repeat. Each step
removes at most `1+2L(w−1)` possibilities. If
`ceil((N+T)/(1+2L(w−1))) ≥ T`, we can assign `T` new names with
at least `w−1` **old** separators between successive new names in
every order. Hot omissions cannot remove those old names. Thus each
new cold member needs its own output page, at least `6D` of them.

At 2 PB this construction works for five orders with width four,
two with width eight, or one up to width **17**. At 10 PB the
corresponding four-wide result is 27 orders. These are sufficient
conditions, not a proof that the next width works.

### What if a predictor picks one global order after seeing all names?

Permit an enormous family of predetermined permutations and use
**one** for the whole final archive, chosen with hindsight. A
[counting argument](../../crates/goals/tests/keyspace_price/gaps.rs)
still excludes four-wide pages. Take a uniform split of a fixed set
of `M=N+T` distinct names into old and new. This is a proof of
existence of an adverse history, not a stochastic workload assumption.

In any fixed order, the numbers of old names before, between and
after the new ones form a uniform weak composition of `N` into
`T+1` parts. Let `X` count internal gaps with at most two old names.
A page with `r` fresh names saves `r−1` outputs versus isolation.
Each saving requires a different near gap: the next new name after
each non-last one on that page is at least as close as the next
member of that page, even if some new names stayed hot. Thus savings
are at most `X`.

For `z=D/8`, choose `z` internal gaps. Restricting all to 0, 1 or 2
allows at most `3^z choose(M−z,T−z)` splits by fixing their values
and distributing the rest. Consequently

```
Pr[X ≥ D] ≤ E[choose(X,z)] / choose(D,z)
          ≤ [3 T² / (M (D−z+1))]^z < (3/4)^z.
```

The ratio in brackets is below 0.708 at 2 PB. Since `2(3/4)^3 < 1`,
even a union over `2^floor(z/3)` choices leaves a split with `X<D`
in every order. That is **648,360,000 bits of order choice**, not a
bit limit on the directory. At least **5D+1** pages must be written.
This second argument does not permit mixing those orders page by page.
The small check enumerated 15,008 splits, 1,554,448 nonempty cold
subsets and 20 moment identities. It found 4,245 tight subset cases.

## One service test, not separate budgets

Use the existing cyclic four/one split, full occupancy and 3× ranges.
For `p` required outputs of `g` bytes each, change the base by
`(14/3) × (pg − 128T) / 604,800` B/s. The subtraction returns **all
seven days** of already budgeted 128 B writes with coding and
readback. Keep the original hot, audit and replacement duties.
Charge no extra source reads, proof, index, padding, search or
transition work. The free-lookup variant also returns every receipt
probe, even though the actual height-three tree needs more than one.

| 2 PB lower screen, B/s | P loss | R loss |
|---|---:|---:|
| Folio baseline, before any extra work | 7,894,820,443 | 7,866,405,990 |
| Six days of isolated 512 B outputs | 8,156,085,509 | 8,127,671,057 |
| At least 5D+1 outputs, one adaptive global order | 8,094,611,376 | 8,066,196,923 |
| Same, granting all receipt probes free | **8,002,400,176** | 7,789,563,323 |

The last row fails the **8 GB/s** gate on P alone. Even giving away
every fresh check permits only 77,195,655,564 sector outputs versus
at least 77,803,200,001. Treating the two losses as simultaneous or
averaging them would both be wrong.

**Re-optimize after the credit.** Free lookups change the best masks!
Allow all 961 Folio mask pairs and ignore even the busiest link.
With no receipt read penalty, spreading both roles over all five
classes now wins. Its worst case still costs **8,000,792,806 B/s**
for `5D+1` sectors. None fit. The 792,806 B/s shortfall is small
and conditional on this bill. The isolated case misses by 62.27 MB/s.
Adding just a direct navigation read and the one-copy monthly
audit for independent depth-24 keys to the `5D+1` case raises the
minimum to **8,117,960,010 B/s** before installing the clock pages.
No other work from the separate models is assumed to fit.

At 10 PB the isolated P screen is 27,346,591,596 B/s against 40 GB/s;
the larger proportional hardware allowance does not buy a pass at
the required floor.

Under P loss with ordinary one-probe pricing, `6D` isolated outputs
allow **295 B** each, not 296. One more direct sector for each of
200,000 [temporal points](clock-page.md) per second reduces that
to **153 B**, not 154. These are transfer thresholds, not feasible
sector formats. No evidence shows that small protected overwrites
would receive the same coding, timing, occupancy or repair price.

**Decision:** do not train a page-boundary or global seed selector
to rescue this model. Reopen for a changed storage dependency:
separate the small mutable exclusion evidence from immutable outcome
bytes, allow genuinely non-local packing, or demonstrate a smaller
independently verifiable update. Pay for the index, adversarial
misses, split fencing, tail custody, replacement and renewal. Neither
the paging nor the counting result excludes those changes.
