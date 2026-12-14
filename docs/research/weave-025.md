# Weave 025 — a late event can make an old address necessary

**Keep the full ordered temporal index as the control.** A smaller
band-routing map is possible, but it cannot always maintain itself,
and interleaving can erase all its space advantage. For 128 runs of
late corrections, the full tree meets the conditional 2 PB budget
on logical bytes. Two recorded cuts prove that no mere rearrangement
of those same single-copy nodes can guarantee the cold-line budget.
Change what the search visits and how it is maintained. Do not train
a per-calendar selector on these fixtures.

[Protocol](weave-protocol.md) · [grid](weave-plan.json) ·
[service prices](weave-cost.md) · [choice diagnostic](weave-choice.md) ·
[routing solver](weave-space.md) · [placement bound](weave-lines.md) ·
[decision](weave-025.json)

## What changed from one sealed run?

[Select 024](select-024.md) assumes the key identifies its run.
The four-byte directory left 274,100 B/s in the tightest 2 PB
calendar, just **5.61 B per 4 KiB request**. Adding an ordinary 16 B
comparison per query costs 781,250 B/s. A second cold origin is
much more expensive. Instead of querying one directory per run,
replace those lookups with one authenticated directory per group of
overlapping runs. Keep the same ordered history and data records.

The question is which version has the greatest `(event time,
recorded position)` under both bounds, **not** which physical file
was written last. A fork has a distinct history after the common
prefix even if its local position matches its sibling's. The
[time distinction](https://dl.acm.org/doi/10.1145/318898.318921)
puts a late correction at the end of recorded history but anywhere
on the event axis. A version ordered by event time alone does not
represent what a reader could know at an earlier cut.

Keep the strongest ordinary control. [Multiversion B-trees](https://link.springer.com/article/10.1007/s007780050028)
and [time-split access methods](https://dl.acm.org/doi/10.1145/67544.66956)
motivate version-indexed access rather than independent scans.
[Priority search](https://epubs.siam.org/doi/10.1137/0214021) and
[point location](https://epubs.siam.org/doi/10.1137/0212002)
suggest an augmented **single** index. [Fractional cascading](https://link.springer.com/article/10.1007/BF01840440)
can connect searches but does not certify a missing file.
[Persistence](https://www.cs.cmu.edu/~sleator/papers/Persistence.htm)
is relevant to maintaining old cuts, and [log-structured merge](https://link.springer.com/article/10.1007/s002360050048)
to the cost of rebuilding a merged order. These papers motivate the
controls. We did not benchmark those implementations, assume their
update bounds for authenticated storage or establish novelty.

## The missing old boundary

In a band with event times `[10,20]`, recording just `10→A` is
enough to choose the data record. That record resolves the exact
slot. Append 15 in B. Keeping `10→A,15→B` silently misroutes a
query at 20. **Restore `20→A` as well.** For `[10,30]` the same
original map and same append need `30→A` instead. At 25 those two
answers differ. The small map alone cannot maintain itself.

The [minimum-subset solver](../../crates/goals/src/weave_space.rs)
needs at most two new coordinates per append: its own and the
next higher event's winning coordinate. This is tight. Old marks
stay valid, including when an equal-time append later changes
the band again. The proof applies to original-event subsets that
route absence exactly. It is **not** a lower bound on every index
or on a scheme allowed speculative probes or new groupings.

Compare four layouts over identical keys, positions, and clocks:

* **Ticks** reads the complete visible path's four-byte clocks in
  recorded order; **Marks** retains the minimum subset and one
  two-byte slot mask per nine positions.
* **Order** sorts all coordinates by `(time,position)` and stores
  the minimum recorded position in each implicit balanced subtree.
  **Pruned** gives exactly the same search to the retained subset.
  Both use eight bytes per node. No pointers between nodes.
* During ordered search, skip subtrees with minimum above the cut.
  If the current time is too high go left. Otherwise try the right
  subtree, then this node, then the left. Only one path straddles
  the time bound. Each wholly time-eligible subtree either fails
  immediately on its minimum or contains the answer. At most one
  such subtree needs a successful descent. With at most one failed
  sibling per level on either path, `4·height` visits suffice.
  The study uses actual maxima, not that upper bound.

The [check](../../crates/goals/src/bin/weave-depth/check.rs)
sweeps effective cells independently of insertion order. For each
cut, a transition at t forces a representative of its band at t.
If an older cut already forced a marker there and another band
wins a tie, that band needs a marker too, even if the preceding
cell now has the same band. These obligations matched the online
set. Tiny histories also exhaust all smaller subsets, including
ties at both signed extremes.

## Growth result

There are 16 keys per group. All four paths share nine positions,
then each extends by nine per run, with branch zero using only
the shared band in the first run. One 16-key transaction at each
physical position. There are `576R` distinct versions but
`576R + 432` indexed path coordinates: the common prefix appears
in all four paths. Do not count those extra copies as useful input.

| History | Marks at 2 runs / 1,584 | Old marks restored / from another run | Wrong cells without restorations | Marks at 128 runs / 74,160 |
|---|---:|---:|---:|---:|
| Forward | 176 | 0 / 0 | 0 | 8,240 |
| Weave | 1,584 | 512 / 128 | 12,096 | 74,160 |
| Corrections | 1,354 | 387 / 154 | 8,639 | 74,125 |
| Ties | 842 | 166 / 39 | 272 | 41,162 |

The third and fourth columns describe two runs. The negative
control discards **every** retroactive marker, not just ones in
another run. Across the eight depths, four histories and 64 paths,
**335,345,252** labelled cut/cell comparisons include 5,468,318
wrong results in that control. Identical input vectors reuse
their sweep. These are logical cells, not independent physical
requests or a failure rate for an actual workload.

At 128 runs, the last recorded cut of Weave switches band at
every event. Even though there can be at most two marks per append,
all coordinates are necessary. A history with increasing clocks
needs just one per band. On Corrections, pruning 35 coordinates
saved 280 B in the ordered index, not one allocated index page.
At 32 runs it **increased** worst ordered work from 192 to 200 B
by changing the tree shape.

| Corrections at 128 runs | Packed B | 4 KiB pages | Sum of pages built at all prefixes | Worst B examined | Worst cold map pages |
|---|---:|---:|---:|---:|---:|
| Ticks | 296,640 | 128 | 6,700 | 4,644 | 2 |
| Marks | 312,980 | 128 | 7,207 | 4,902 | 2 |
| Order | 593,280 | 192 | 12,641 | 248 | 3 |
| Pruned | 593,000 | 192 | 12,624 | 248 | 3 |

The ordered control visits **31 nodes**, not all 1,161 possible
positions on the longest path. A single path's largest sort is
9,288 B of coordinate pairs. The full path clocks require 296,640 B
and a padded output plus pointers 787,456 B. These are builder
components, excluding allocator overhead, ordered maps, temporary
buffers and CPU; not measured peak RSS. The prefix sums charge
repeated construction, not the two logical mark insertions alone.
The narrow wire widths, fixed forks and one-group key fence are
experimental assumptions, not an indefinite domain format.

## Two actual runs and an interrupted switch

The [physical trial](../../crates/goals/src/bin/weave-files.rs) uses
two sealed depth-six runs per history. Run-local coordinates start
over, but predecessors and opaque IDs continue on the correct path.
Each feed stores 36 complete 16-member transactions in five 4 KiB
pages. One feed prefix is shared, not copied into a new authority
for each fork. Rebuild the path clocks and all directories from
the decoded feeds before selection. Compare every stored record
with replay and check each of 12,800 guards, roots and local tables.
The immutable projection is generated from known Shift families;
these compact feeds alone cannot reconstruct arbitrary payloads.

For a point, consult the selected directory. Use the **routed**
position to address a physical band, then use the nine descriptors
in the authenticated data record to resolve the winning slot.
Read page 1 for a live result. A delete still needs the metadata
in that record but releases no payload. An absent point takes no
data read. Never read a replay page to turn a band into a slot.
The independent scan and expected payloads are test oracles only.

| History, per layout and mode | Requests | Live | Deleted | Absent |
|---|---:|---:|---:|---:|
| Forward | 128,576 | 120,528 | 0 | 8,048 |
| Weave | 128,576 | 120,528 | 0 | 8,048 |
| Corrections | 128,576 | 110,862 | 414 | 17,300 |
| Ties | 28,016 | 22,992 | 0 | 5,024 |

All four layouts gave the same labelled results. Across the
16 cells, **1,654,976 requests per mode** opened 1,501,296 data
records and zero replay pages. The cold mode issued 1,654,976
additional directory reads and the preloaded mode zero. Both paths
ran, including the payload reads. Cold here means a file read,
not an assertion about operating-system caches. The [separate
check](../../tools/weave-physical.nu) decodes the feeds, rebuilds
every winning-ID stream and matches the physical map hashes to
the depth experiment.

For key index 0 on branch 1, event bound 3,000,009 is empty at
cut 18. The first transaction on that path in run two changes
the answer at cut 19. At their own effective bounds the delete
at 20 and restore at 21 win. Neither deletes a sibling. A purged
winner does not expose the older live version. Bounded changes and
transaction replay examined 396 path transactions (6,336 members)
in 88 pages including shared replay, with 72 identical continuation
retries and 288 refused changes of context or permission.

Kill the installer after syncing the first 4 KiB of the new
Corrections Order directory. Reopen the selected **one-run**
generation. Resume only with the exact prefix of the rebuilt
map. Validate the complete two-run generation while the old
one remains selected, refuse premature opening, then atomically
replace the selected pin. Both inventories survive. A rehashed
wrong Ticks entry would change 121 answers; it fails comparison
against the admitted map. Withdrawal between pin and release,
wrong-run bytes, stale generation, missing material and corrupted
coverage all failed closed. These are local process and file
tests with fixture grants, not a distributed grant or durability
service. The generated comparison keeps the complete prior log.

## All the costs travel with the lookup

Reconstruct all 32 four-byte Ticks control deployments from Select,
including the 1,536 individual calendar limits. The [new model](../../crates/goals/src/bin/splice-cost/weave_price.rs)
replaces that directory, **not** the data, feed, decision proof,
hot day, bandwidth reserve or prior repair model. The group fence
now locates R times as much history; at 128 runs this saves seven
16 B comparisons. Charge for the complete group, all 64 key/path
pointers, every digest and all padding on disk. Each label gets a
distinct path; proximity or equal bytes grant no access.

**Final only** charges one construction pass and is deliberately
optimistic. **Online** charges a new directory after every completed
run, with the old and new directories both retained through repair.
The shared immutable data roots and feeds are not stored twice.
Build work is a sum over prefixes, not permanent retention of every
temporary index. At 128 runs, Order on Corrections pays for
**251,381,280 B written per owner** and **169,082,880 B of feed
reads** per group through those seals. That is not the cost of
incremental persistent maintenance. Full rewrite per new bulk
version is a separate, much harsher stress.

Binding price: raw 2 PB, 512 B allocation, quarter-speed helper,
credit for actually displaced bodies, once per completed run online.
The directory is fully resident except in the explicit miss tests.
`ppm` is the maximum uniform extra rate of the worst map path
covering all 48 IDs, not a measured miss rate. A dash means no
common rate, including zero. `Line` substitutes 64 B per tree node
for 8 B logical traffic, not an additional 64. It is a sensitivity,
not measured DRAM traffic. The scan price is unchanged there.

| Corrections | Runs | Directory GB | Lookup B | Hits | 1% misses | Cold map | Line | ppm |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| Ticks | 2 | 234.44 | 1,052 | 48 | 44 | 36 | 48 | 7,022 |
| Marks | 2 | 209.86 | 1,054 | 48 | 44 | 36 | 48 | 6,829 |
| Order | 2 | 416.11 | 1,056 | 48 | 44 | 36 | 44 | 6,503 |
| Pruned | 2 | 346.39 | 1,048 | 48 | 44 | 36 | 44 | 7,318 |
| Ticks | 4 | 209.17 | 1,108 | 48 | 44 | 36 | 48 | 1,603 |
| Ticks | 8 | 196.39 | 1,236 | 44 | 44 | 36 | 44 | — |
| Order | 8 | 362.78 | 1,056 | 48 | 44 | 36 | 44 | 6,465 |
| Ticks | 128 | 185.23 | 5,492 | 40 | 40 | 32 | 40 | — |
| Marks | 128 | 194.07 | 5,750 | 40 | 40 | 32 | 40 | — |
| Order | 128 | 346.66 | 1,096 | 48 | 44 | 32 | 44 | 303 |
| Pruned | 128 | 346.51 | 1,096 | 48 | 44 | 32 | 44 | 303 |

For Order the deep run leaves **461,300 B/s** on calendar 190,
or 9.45 B/request. Its worst three-page miss costs 1,521,093,750 B/s
at full frequency. Even one extra 16 B probe on every request no
longer fits. Single final construction would leave 1,428,969 B/s
and allow 939 ppm. The smallest of the four online directories on
this deep history still exceeds 128 GB. The projection does not
estimate a partial-cache hit rate from the size alone.

Removing displacement credit cuts the 128-run Order hit count to
36. With credit and 4 KiB allocation, 36; under whole-group
rewrite per new version, zero at either allocation. At 10 PB the
scaled budget with the same offer admits all 48 even fully cold for
the corresponding online, 512 B, replacement case, with **1.73 TB**
fully loaded. Across 256 online 128-run deployments per size, 17
at 2 PB and 224 at 10 PB pass every ID on hits. None at 2 PB pass
every ID with the map cold. These are separate resource cases, not
probabilities or cost per useful byte.

## Is any gain specific to learning?

The [join](../../tools/weave-joint.nu) fixes PB, helper, allocation,
replacement, rewrite, build mode and depth. Score each of 11 access
conditions across four shapes × 48 calendar IDs. At every ID a
free chooser may take any of the four layouts. Compare with the
best single layout on all four shapes, the smallest resident
directory per shape, and the [seal-time price rule](weave-choice.md).
That rule cannot use a calendar outcome. Its score includes
logical traffic, physical misses and the declared build rate,
not the full feasibility calculation.

Of **5,632** comparisons the free chooser improved on the best
fixed layout in 35, smallest in 274, and the price rule in 34.
It beat **all three** in only four comparisons, by four of 192
cells each. All were the same 2 PB, 512 B, replacement, full
rewrite, 32-run, 1% case crossed with both helper and build modes.
For Ties the rule chose Marks. In the online quarter-helper case
Pruned instead admits IDs 146, 154, 178 and 186. The four ceilings
are 8,460 ppm with Marks and 44,913 with Pruned. This is a miss
by a simple rule, not evidence for a forecast.

An additional **retrospective** check: in every one of the
22,528 shape-specific contexts *one* layout already covers the
union of eligible IDs. This uses the observed price matrix to
choose the layout. It does not turn a post-hoc best choice into a
causal policy. No evidence here for predicting a different layout
per calendar, or for training on one organization's history to
serve another. The product's autonomy goal remains open.

At 250 ns flight and the earlier 31 Shift prices, the deep
Corrections Order hit mask leaves 1,488/1,488 Pipeline fits,
1,240 Mixed, 992 Turn and 1,488 causal Fill. The line-price mask
leaves 1,364/1,240/992/1,364 respectively and the cold-map mask
992/992/744/992. These are intersections by **ID**, not a product
of hit fractions. Fresh's timing alone remains 1,240/992/868/769.
The 64 transfer calendars are timing-only: 1,984 Pipeline for
Shift, 1,796 for Fresh. A hypothetical 32 µs decision step
and eight-position screen are not demonstrated cross-site
durability, a guaranteed client turn or an ingest benchmark.

## Can one layout pack the actual node visits into four lines?

The 64 B stress above may charge several times for the same
line. We [froze a diagnostic](weave-lines.md) **after** those
prices to distinguish an inefficient layout from an impossible
budget for the same search. Keep every node once, eight per line,
and allow arbitrary placement plus perfect within-request reuse.
Give no credit for cache hits between requests. This is a conditional
worst-request screen, not a claim about observed CPU cache misses.

In the 128-run Corrections Order case just **257 B** remain for
node traffic after paying all fixed charges. Probe the same path
(key index 15, branch 2) at effective bound 943,002,829:

| Recorded cut | Nodes touched | Lines needed in isolation, at least |
|---:|---:|---:|
| 2 | 31 | 4 |
| 4 | 28 | 4 |

In isolation each set might fit four lines. Together the searches
touch 42 distinct nodes, so their union needs six lines. Their
17 common nodes require at least three lines **read by both**.
Thus the line counts sum to at least nine. At least one request
needs five lines in **every** single-copy layout. Five lines cost
320 B against 257. The same obstruction occurs with Pruned. This
is a statement about these visit sets, not about every possible
search for the same answers.

The [trace producer](../../crates/goals/src/bin/weave-lines.rs)
swept 10,374,984 cut/cell requests on one worst-node path in each
of 40 contexts. The [verifier](../../tools/weave-lines.nu) rebuilt
480 witnesses, including the original contiguous layout and pairs.
Four no-credit contexts had more than 2,048 distinct sets; we
bounded the pair search there, not the visit sweep.

| Top levels free of traffic | Contiguous misses / 40 | Ruled out by a single set | Ruled out including pairs |
|---:|---:|---:|---:|
| 0 | 37 | 6 | 13 |
| 1 | 37 | 4 | 7 |
| 2 | 33 | 3 | 4 |
| 3 | 26 | 0 | 1 |

Even after giving away three levels, Ties Order at 64 runs
requires four lines against three: 22 and 20 visited nodes with
nine in common. Conversely the 128-run Corrections pair no longer
refutes every placement after giving away the root. Passing a
necessary test is not a placement. Do not retune the permutation
where it cannot suffice. Change the visits, permit and charge for
replication, or substantiate reuse and actual resource isolation.

## Scope and reproduction

The [campaign](../campaign.md) still targets [all nine goals](../contract.md)
on the same history. This is generated research. A late event is
neither approval to expose a branch nor permission to drop an old
version. The study does not qualify independent media loss, current
grant infrastructure, strict transaction throughput, ranked search,
autonomous storage administration or physical erasure. Keep the
[correlated failure](topology-019.md) counterexample. Never turn a
covered read into a claim of durable publication.

Set `WEAVE` to the extracted evidence directory. The [replay](../../tools/weave-replay.nu)
requires a fresh destination, reproduces the physical files and
compares deterministic results. The [verifier](../../tools/weave-evidence.nu)
binds the exact earlier inputs, checks each stage and compares with
the recorded decision. The [independent prices](../../tools/weave-cost.nu)
cover 8,192 deployments and 393,216 calendar limits. These include
repeated charge geometries, not independent benchmarks.

The independent [depth verifier](../../tools/weave-depth.nu)
recalculates prefix sizes, all two-run witnesses, and both reported
peak probes at each depth. The Rust sweep, not the independent
script, enumerates all large cut/cell pairs and counts all failures
of the no-restoration control there. The archive includes the eight
source notes, original clocks, 36 evidence mutation and overwrite
controls plus nine invalid CLI plans.

```nu
cargo build --release --locked --offline -p qoredb-goals --bins
let work = (^mktemp -d /tmp/opencode/weave.XXXXXX | str trim)
nu tools/weave-replay.nu $env.WEAVE ($work | path join replay)
```

Evidence SHA-256 `1ba9207c31e6b750ed3b6d766e6b5fa305a2f10e40a50addf4751478ecccb758`.
Design observation 26:
`observation-22637f6e821e48f3527d705973238888dd10846ca21025e4c85591f9e64c1278`.
