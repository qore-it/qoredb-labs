# Keep point reads and retry misses from failing together

**Keep the placement principle. Stop the whole-run archive.** Separating
which storage losses make reads expensive bought a real difference
in the model. It did not pay for maintaining exact retry coverage as
the history grew. At 2 PB the best full pages left 105.18 MB/s.
Even a compactor with perfect foresight and free source reads needed
111.97 MB/s more than the static service.

[Comparison](folio-protocol.md) · [Service ledger](folio-service.md) ·
[Growth challenge](folio-growth-protocol.md) · [Replay](folio-replay.md)

## Which work moved?

The [previous design](triad.md) left the entire historical directory
at each serving home. Here a home needs the current selected binding,
recent protected decisions and an address rule. The historical
selector, values and exact retry evidence are in immutable storage.
There is no change to ordering, the fresh body and outcome obligation
or the [physical gate](protection-077.md). In particular, the archive
cannot protect a decision before it has been made.

Every **new** opaque request ID also needs an authoritative negative
before accepting an independent action. A retry lookup is not just a
cost on a small fraction of clients who lost replies. Price 180,100
such checks/s alongside 200,000 successful historical point answers/s.
Give [archived metadata](repair-018.md), [checked generation
selection](directory-order.md) and [temporal columns](column-order.md)
the benefit of the same packing and placement. There is no comparison
of a cold challenger against an artificially slow scan.

[Parity declustering](https://www.pdl.cmu.edu/PDL-FTP/Declustering/ASPLOS.abstract.shtml)
uses block designs to balance reconstruction over surviving disks.
Here the distinction is the **intersection** of two kinds of query
exposure. Reducing that intersection can concentrate repair. Charge
both effects on the same pair of unavailable sites.

## One pair can make at most one stream expensive

Place sixteen hypothetical independent storage sites on a four by
four grid. Use the lines `y = ax+b` over the four-element field plus
the verticals. Each of the five directions partitions the sites into
four lines. Each pair belongs to exactly one line in one direction.
This is not a count of independent facilities on the test host.

Use a [triangle](triad.md#how-much-storage-does-a-direct-read-require)
on each line. A symbol sits at two endpoints. Only losing **both**
endpoints requires three raw reads instead of one. Rotate parity.

* A point uses one selector and two 512 B halves. Place those
  three symbols in separate triangles on the same line with the
  same parity site. If all use the same endpoints, losing those
  endpoints costs **nine** reads. Cycle the omitted vertex instead:
  the three direct pairs are distinct, so the worst is **five**.
  A receipt costs one or three. This stronger cyclic control is
  available to both placements.
* Let P be the directions holding selectors and bodies; R those
  holding receipt pages. Sharing all directions lets one pair force
  both maxima, on separately chosen queries. Disjoint sets allow
  `(5,1)` or `(3,3)` but not `(5,3)`. No averaging of maxima over
  independent failures. The price of this arrangement includes
  more repair work on the directions with fewer helpers.
* The [sector check](../../crates/reference/tests/folio/coverage.rs)
  tried all 120 pairs on **every address**, including unused slots,
  in both layouts with aligned and cyclic packing. All 1,416,960
  sector answers matched their source. Exactly one pair per symbol
  forced reconstruction. The [independent incidence check](../../crates/goals/tests/folio_price/geometry.rs)
  also found 24 pairs per direction.

With 3× range reads and fully packed selectors and receipts at 2 PB,
the cyclic shared control took **8,077,635,472 B/s**, the best
four-P/one-R split **7,894,820,443 B/s**, against 8 GB/s usable.
105 of 961 assignments covered every loss, all disjoint. **None**
did at 90% occupancy. The first common occupancy passing the model
was 918,299 ppm. This is the cost of packed static pages before
address advice, ongoing compaction, search, protection latency,
operator costs and physical transfer amplification.

## What the files actually prove

The [file trial](../../crates/reference/tests/folio.rs) uses the
ordinary guarded history: 33,210 logical payload bytes, 133 versions,
52 decisions. The credential in this test is an in-process fence, not
a signature or consensus implementation. An independently supplied
current binding names the domains, business heads, fork, decision
coverage, two seeds, layout and sixteen file sizes and digests.
Whole-file verification, trusted construction and unmodified files
are required. No resident per-key map, per-sector digests, or
application payloads are supplied to the reopened reader.

For this fixed fixture only, all versions of one seven-byte key,
including the private and inherited choices, must fit together.
One seed and the key select a page of six 80 B entries. Select
lineage and recorded visibility first, then the maximum eligible
`(event time, recorded sequence)` for event-time queries. Read
both halves of the winning value, verifying its exact length and
digest. A tombstone competes normally. A separate receipt page
holds four 128 B decisions including branch order when present,
outcome, intent binding and decision position. Branches can use
the same request ID without sharing the outcome.

Install through decision 51 at A+B. A main retry miss for `rq/0036`
and a private hit are both correct. Install the read-only decision
52 at B+C; **neither business head moves**. The former miss is no
longer usable. Remove B and storage file 0. Withhold site 4, then
site 1 in separate reopenings, changing which direction lost two.
The withheld file has no reader. Repeat with shared and split placement.

Each of four passes matched the ordinary store:

* 6,858 latest probes, including 4,702 misses, 400 inherited answers,
  13 tombstone and seven restore observations. 162 range predicates,
  58 empty, were checked over the complete fixture key universe.
  This is not an indexed range benchmark.
* 1,296 event-time probes, 648 exact and 162 oldest probes on two
  changing keys and an absent one. In 256 cases the effective winner
  existed and differed from the latest. A separate equal-time case
  tests recorded ties, full 1,000 B bodies and corruption of either half.
* 74 receipt probes, including all 52 outcomes, eight non-writes
  and distinctions from all 52 changed intents. The ordinary sample
  alone never forced three receipt reads. A second set of absent
  caller IDs exercised every receipt bucket. Exactly two needed
  three reads on each R-exposed pair and none on a P-only pair.
* All 52 positions were directly covered. Charging position 52 as
  unresolved instead leaves nine positions with the next full group,
  not eight. This is the [takeover accounting](delivery.md), not an
  experiment accepting new transactions while the replacement runs.

Changing the pilot invalidated admission. With version 27 removed
and **all file seals recomputed**, the weakened installer selected
18. Comparison against the complete original input refused it.
Stale roots, missing or damaged roles, a policy change during a
read and re-grant after revocation could not authorize delivery.

| File charge | Shared | Split |
|---|---:|---:|
| Selector / receipt pages | 240 / 240 | 192 / 48 |
| Entries used / possible, selectors | 133 / 1,440 | 133 / 1,152 |
| Entries used / possible, receipts | 51 / 960 | 51 / 192 |
| Uncoded bytes, including empty body slots | 1,720,320 | 1,302,528 |
| Encoded bytes written and separately read back | 4,014,080 | 3,039,232 |
| Additional admission reads | 8,028,160 | 6,078,464 |
| Reacquire fourteen roles and selected home, bytes | 3,513,142 | 2,660,150 |

Both layouts used the first seed for each table. The home writes
were 1,388 B then 1,644 B **across the two copies**, with two
readbacks each. The fixture's line rounding changes its empty space.
These sparse files do **not** demonstrate the modeled density or
constant-cost remount. A full verification scan every time a reader
moves would be another unpriced dependency.

Actual 512 B reads, excluding acquisition and the additional absent-ID
challenge. Both files cost the same per-sector bandwidth here; the
case with the best worst-pair price need not be cheapest on the sample.

| Placement and unavailable sites | Latest | Temporal, exact and oldest | Receipts |
|---|---:|---:|---:|
| Shared 0,4 | 11,212 | 4,190 | 74 |
| Shared 0,1 | 11,574 | 4,190 | 74 |
| Split 0,4 | 11,512 | 6,566 | 74 |
| Split 0,1 | 11,170 | 4,190 | 74 |

## A bounded root cannot hide all the addresses

The [pilot test](../../crates/goals/tests/folio_pilot.rs) grants
arbitrary static advice mapping each identifier to one page. Compare
[non-minimal k-perfect hashing](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.ESA.2026.20):
slack can greatly reduce the information needed for a static map.
Do not transfer a different bin size, load or construction cost.
Here the question is worst-case advice for independent sets of
128-bit singleton keys, **not** the fixture distribution. Grant
the same page capacities even for wider IDs.

For `N` independent draws and `M` pages of capacity `b`, one fixed
address rule succeeds most often at uniform page probabilities.
Condition on the total sent to any two pages. Both must fit; the
binomial count on the first must be in a central interval. Its
probability increases up to equal division and falls thereafter
(differentiate the sum; only the two boundary terms remain).
Repeated averaging therefore gives an upper bound. The uniform
success probability is

`N! M^(-N) [x^N] (sum(i=0..b) x^i/i!)^M`.

Multiply the bounds for the two independent namespaces. Conditioning
on distinct IDs within each costs less than one bit by the union
bound. With `a` advice bits at most `2^a` address rules are possible.
The upper bound times `2^(a+1)` must reach one to cover every input.
The test uses the reversed polynomial, directed integer logarithms
and a coefficient bound at a positive argument, not a fitted collision
rate. Small exact checks enumerate counts and compare imbalanced rules.

At full packing the combined lower bound is **362.64 GB** at 2 PB
and **1,819.49 GB** at 10 PB per complete pilot. Four at 10 PB
exceed the entire 2,048 GB allowance even at 90% packing. At 75%,
four are not excluded. One copy is not excluded on this grid.
These are not sufficient sizes. The file rule separately rejects
the **seventh version** of one key regardless of the seed.

## The weekly bill for proving a miss

Give the best 2 PB stress case its full 105,179,557 B/s margin.
Ignore the old index, growth of already billed stock, all extra
point work and all search work. Every day 15,560,640,000 new
receipts leave hot service. Keep them in independently searched
immutable runs, or replace runs to consolidate them. In either
case the original write is already paid. No assumption that a
caller knows a generation. See the [exact rules](folio-growth-protocol.md).

The [offline comparison](../../crates/goals/tests/folio_price/growth.rs)
allows any partition of daily cohorts, not just chronological runs.
Before each day's addition, charge one direct 512 B read per request
for each run beyond the first. At publication, charge only old
members of changed runs for rewriting and checking at `2 × 7/3`
times 128 B each. Grant free source reads. The same result follows
from 877 labelled end partitions or 15 size partitions: keep as
many equal-sized runs unchanged as possible and repack the rest.

| Maximum simultaneous runs | Minimum extra B/s, pooling the week |
|---:|---:|
| 1 | 322,739,200 |
| 2 | 147,098,820 |
| 3 | 116,361,753 |
| 4 through 7 | 111,970,743 |

The cheapest trade paid for five additional run-days of lookups
and three rewritten cohort equivalents. It exceeded the margin
by **6,791,186 B/s**. An oracle avoiding 103,108 ppm of those
extra probes would just change this decision; 103,107 ppm would
not. Neither provides a filter, maintenance budget or search service.

The weekly comparison assumes directly usable evidence throughout.
The separate [FILES check](../../crates/reference/tests/folio/compare.rs)
charges the takeover cost in positions, not bandwidth: one unresolved
old receipt reduces the next admissible group from eight to seven.
The eighth new position would take the union to nine and must wait.
No spare byte rate or delayed compaction can make that admission safe.

**Decision:** retain the failure separation. Do not refine whole-run
merge schedules or train a model to guess negatives. Test a paid,
incrementally maintained coverage mechanism instead. The bound
does not apply to different update units, safe exclusion evidence,
mutable directories or all storage layouts. The comparisons establish
neither continuous service nor a qualified database.
