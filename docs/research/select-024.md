# Select 024 — one run can route a temporal read

**Keep the ordered log with a verified time vector as the control.
Do not train a selector.** For late corrections, selecting the exact
slot from compact clocks was cheaper than a minimum-segment routing
table. At the binding 2 PB price, four-byte time deltas with a fully
resident map fit 48/48 calendars. Eight-byte deltas fit 44. Neither
covered more than 32 with both the fence and the route cold.

This is a generated file experiment and a conditional service model.
It does not show how to find the winning run for a key that keeps
changing, provide a live grant service, or qualify any of the
[nine goals](../contract.md). In particular a storage fit is **not**
a throughput measurement or a durable ACK.

[Protocol](select-protocol.md) · [grid](select-plan.json) ·
[charges](select-cost.md) · [compact diagnostic](select-compact.md) ·
[solver](select-space.md) · [decision](select-024.json)

## Which fact does the reader need?

[Edge 023](edge-023.md) serves a 4 KiB window given the right
ordinal and an authenticated root. At 2 PB, 512 B allocation, a
quarter-speed helper, one seal and credit for replacing the displaced
body, its raw case 190 left **55,266,433 B/s**. A separate guarded
index fetch at every request costs **507,031,250 B/s**. A faster
search inside a second cold page cannot close that gap.

Here each data record contains a 352 B table in 412 B of former
slack. The [table](../../crates/goals/src/edge/temporal.rs) and
encoded body share one authenticated leaf, six proof siblings and
the existing outer guard. A directory need only select a band of
nine versions containing the winner, not its exact slot. Derive
the winner locally. If no version qualifies, either band must also
report absence locally. An authenticated table alone says nothing
about the other bands.

The distinctions matter. At cut 9, key 1 of Corrections has no
event at or before time 2. Position 10 on main introduces one.
Regular clock arithmetic still points to the old band. Its intact
records would certify a false negative if the directory wasn't
checked. Equally, a later recorded correction need not be the
latest effective value. On this fixture 14,127 comparisons of
identical numeric bounds selected different results on the two axes.

We took controls from the [taxonomy of database time](https://dl.acm.org/doi/10.1145/318898.318921),
[multiversion B-trees](https://link.springer.com/article/10.1007/s007780050028),
[bitemporal storage](https://xtdb.com/blog/building-a-bitemp-index-3-storage)
and [succinct rank and select](https://drops.dagstuhl.de/entities/document/10.4230/LIPIcs.SEA.2025.23).
Keep event order distinct from visibility. Give the direct index
the same dense recorded positions and deltas. A [learned index](https://arxiv.org/abs/1712.01208)
as a locator must still pay for the verified search interval and a
complete fallback. [Authenticated history](https://link.springer.com/chapter/10.1007/978-3-319-24177-7_31)
and [current permission](https://www.usenix.org/conference/atc19/presentation/pang)
are different obligations. The archive retains 33 source notes;
this is not a novelty claim or a benchmark of those systems.

## Original comparison

One run has 16 keys. Each key has nine common versions and three
private alternatives for positions 10–18, including main. The 36
transactions each name all 16 keys. There are **576 distinct versions**,
not 864. The complete replay map takes five 4 KiB pages including
padding. There are 1,600 × 5,120 B data records. The 25 windows
include a short last window. Bodies use the previous one-byte Shift
family, not general payload compression. Reuse is not new ingest.

* **Flat** sorts full, independently addressable version descriptors.
  It costs 28,160 B or eight pages after packing. It can answer
  some negatives without data. We still charge a data record per
  point in the service stress, including deletes and misses.
* **Log** derives the switching map from ordered replay. **Switch**
  stores it with a key-major immutable projection. Shuffling physical
  order does not change version IDs or eligibility. The log needs no
  replay at read time and matched Switch on every storage mask.
* **Formula** checks every row first. Only Clock qualifies. The
  experiment records one wrong-ordinal witness for each rejected
  shape and prices the Switch fallback. Even the Clock shortcut
  still needs the grant, run commitment and replay map.

| Shape | Minimum segments in 48 tables | Log map B | Pages | Live / deleted / absent effective points per layout |
|---|---:|---:|---:|---:|
| Clock | 96 | 2,048 | 1 | 53,568 / 0 / 6,624 |
| Shuffle | 96 | 2,048 | 1 | 53,568 / 0 / 6,624 |
| Reverse | 96 | 2,048 | 1 | 28,944 / 0 / 31,248 |
| Corrections | 587 | 9,904 | 3 | 50,130 / 0 / 10,062 |
| Ties | 240 | 4,352 | 2 | 55,200 / 0 / 4,992 |
| Gaps | 587 | 9,904 | 3 | 45,724 / 4,406 / 10,062 |

The [solver](../../crates/goals/src/select_space.rs) produced 288
plans covering 4,600 cells and 1,702 segments. The [independent
check](../../tools/select-switch.nu) compares with a separate
partition optimum, 1,414 extension conflicts and direct selection
at boundaries and inside gaps. At fixed event time the late band
can take over at most once as its visible prefix grows. Along the
event axis, by contrast, the winning band can change repeatedly.

The [physical reader](../../crates/goals/src/temporal/reader.rs)
reopened all 19 admitted layouts. Each executed 60,192 effective
points **both** resident and cold, plus 19,152 recorded, oldest
and latest points. Direct scans of immutable facts specified the
answers. Cold means issued reads against the opened files, not
flushed device caches. On Corrections, the Log needed 60,192 data
records against Flat's 50,130; both needed 60,192 cold index reads
and none with their maps resident.

All 273,600 exact version/window requests matched after reopen.
Without an ID locator the two-band path read 28,800 records for
14,400 exact requests per layout. The ordered feed returned 54
transactions per layout across the three paths, counting shared
replay three times. Bounded scans examined **278,136** candidates
in **61,992** pages, advancing past nonmatches. Sparse labels
increased candidates from 10,188 to 24,282 per layout; a Log scan
still read 10,080 data records in either case. No claim of optimal
range I/O. These are finite key/history/changes and post-selection
literal tests, not ranked search or isolation benchmarks.

## What moved into memory?

Reconstruct all 32 depth-six Edge deployments and their 1,536 bills.
Add the rounded cold pages, page digests, per-key pointers, fences,
hot temporal evidence, build, verification, refresh, audit and
replacement work. Bill memory traffic against both shared and
busiest-source limits. Report the favorable logical comparisons
separately from reading the largest **whole key entry**, as this
reader does. These are declared service prices, not measured memory
bandwidth or an upper bound on CPU, random access or cache lines.

Below, 48/48 means every original State calendar at the binding
price above meets the storage limits. `ppm` is the largest uniform
extra-page rate in millionths still covering all 48. A dash means
not even all hits suffice. `128 GB` gives the most keys per cached
page priority, without choosing the cache again for each request.

| Layout / history | Lookup B | Fully resident GB | Joinable on hits | Under 128 GB | ppm |
|---|---:|---:|---:|---:|---:|
| Formula / Clock | 944 | 12.22 | 48 | 48 | 17,589 |
| Flat / Corrections, favorable | 1,280 | 1,167.78 | 44 | 40 | — |
| Flat / Corrections, whole | 2,720 | 1,167.78 | 44 | 36 | — |
| Log / Clock, whole | 1,088 | 164.44 | 48 | 44 | 3,622 |
| Log / Ties, whole | 1,232 | 307.78 | 44 | 44 | — |
| Log / Corrections, favorable | 1,056 | 451.11 | 48 | 36 | 6,526 |
| Log / Corrections, whole | 1,616 | 451.11 | 44 | 36 | — |

Even the favorable Corrections lookup needs at least **447,398,555,968 B**
resident under uniform traffic. The full-entry price exceeds the
pool by **24,034,655 B/s** on case 190. Stop tuning that map.
For Formula the extra-page allowance is for an additional dependency,
not a compulsory index. Only 36 calendars survive a cold fence.

## Diagnostic: minimize bytes, not switches

We [froze a second comparison](select-compact.md) after seeing
the primary prices. Keep the same verified Log, physical ordinals
and local proof. **Ticks** stores an origin and 36 unsigned time
deltas per key, finds the best visible slot and checks that slot
against the selected record. **Steps** stores the branch switch
boundaries relative to the same origin and compact thresholds.
Both pay for the entire rounded cold map. Both remove padding in
the resident copy after authenticating every page.

At one byte per delta the Corrections run needs **832 B for Ticks,
1,446 B for Steps**. Clock instead needs 832 versus 464. Wider
monotone clocks preserve ties and order but change the distance
between events. They test representation width, not a measured
timestamp distribution. Both codecs read identical sealed records
for each history and width. All **1,995,608** requests across 48
trials matched the reference twice, cold and resident, including
signed extremes, event neighbors and each recorded prefix. Cold
used one independent index read and one data record per point.

Corrections, same 2 PB price. Resident GB is decimal, including
roots and grants. Room is B/s after the **whole** key charge on
case 190. `128 GB` now uses the smallest complete entries first.

| Bytes/delta | Codec | Lookup B | Resident GB | Hits | 128 GB | Room B/s | ppm |
|---:|---|---:|---:|---:|---:|---:|---:|
| 1 | Ticks | 1,012 | 51.11 | 48 | 48 | 5,547,537 | 10,941 |
| 1 | Steps | 1,055 | 72.43 | 48 | 48 | 3,447,928 | 6,800 |
| 2 | Ticks | 1,048 | 71.11 | 48 | 48 | 3,789,725 | 7,474 |
| 2 | Steps | 1,091 | 91.15 | 48 | 48 | 1,690,115 | 3,333 |
| 4 | Ticks | 1,120 | 111.11 | 48 | 48 | 274,100 | 540 |
| 4 | Steps | 1,163 | 128.58 | 44 | 44 | −1,825,510 | — |
| 8 | Ticks | 1,264 | 192.22 | 44 | 40 | −6,802,129 | — |
| 8 | Steps | 1,307 | 204.55 | 44 | 40 | −8,901,739 | — |

Four-byte Ticks needs at least 111,063,113,600 B for uniform
coverage. Every missing key can be targeted in the adversarial
case. Even at zero misses the residual is **5.61 B/request** at
200,000,000 useful B/s in 4 KiB requests. One more 16 B comparison
per request costs 781,250 B/s. There is no measured headroom for a
second run search. With eight bytes, pricing **only one visible
branch and the common prefix** gives Ticks 48/48 on hits but only
451 ppm; Steps gets 1,703 ppm. This is not the implemented full-entry
traffic. Neither reaches 48 at 128 GB.

For four-byte Ticks the cold index alone leaves 36, a cold fence
as well leaves 32. Without replacement credit, hits leave 36;
with credit but a complete rewrite per append, 44. With neither
amortization nor credit, zero. At 4 KiB allocation even a single
seal and credit leave 36 on hits. The 10 PB projection scales
the service budget with retained PB while keeping the same offer.
All compact deployments then fit even the two-cold-page stress.
The four-byte Ticks full directory grows to **555.56 GB**. More
retained history did not make this service inherently cheaper.

## Recovery, identity and current permission

The [installer](../../crates/goals/src/bin/select-study/interrupt.rs)
used the protected feed, prior records and pinned commitment without
the source index. Kill the child after one 4 KiB page. Reject a
different generation and damaged partial state. Rebuild all three
pages, verify every prior record, and pause at a durable seal
**before selection**. Withdraw the grant while the child is paused,
kill it again and reopen. The snapshot was expired; current access
was withdrawn. None of 48 pinned responses escaped. No old data was
retired. Partial files, sealed files, authorized selection and a
released answer are distinct states.

The [guards](../../crates/goals/src/bin/select-study/guards.rs)
change an otherwise valid Clock threshold and rehash the directory.
Trusting the attacker's root would return position 9 rather than
18. The old pin rejects it, and rederiving the map from replay
rejects it even under that substituted root. The tests also change
the branch, cut, page, query, grant and generation across retries.
With a stable context a retry after reopen is identical. A purged
winner returns NotRetained rather than reviving its predecessor.
This tests fail-closed behavior, not physical erasure or third-party
authorization.

The [coded trial](../../crates/goals/src/bin/select-repair.rs)
uses one real stripe of 80 records, the first 20 windows of all
four bands of one key. A second stripe contains the three index
and five replay pages plus 72 padding symbols. Check guards on
all 1,600 input records; **do not** count the other 19 stripes as
recovered. Rename away each ordered pair of zones, 56 in total.
6,720 systematic reads were direct, 2,240 needed six helpers.
Node repair and the five-helper fallbacks brought the matrix to
84,672 reads, 392,878,080 B. Including input and install checks:
402,291,328 B. Every pair reproduced 594 point decisions including
118 negatives from reconstructed material under the pinned anchor.
These are local directory losses, not independent sites, power
loss or an election. The [four-domain ambiguity](topology-019.md)
still applies. The projection assumes full same-cohort stripes;
the padded demonstrator does not establish fleet occupancy.

## Joint comparison and decision

The [join](../../tools/select-joint.nu) intersects **calendar IDs**
with the original Shift clocks, not just counts. At 250 ns flight
and all 48 eligible, the 31 earlier prices give 1,488/1,488 Pipeline
and Fill fits, 1,240 Mixed and 992 Turn. With the 36-case cold-index
mask these become 1,116, 1,116, 1,116 and 868 respectively. Fresh
alone gives 1,240 Pipeline and 769 Fill, not a Shift result. The
64 transfer calendars stay timing-only: Shift gets 1,984 Pipeline
fits there, Fresh 1,796. The 32 µs decision step is hypothetical;
no evidence here makes a client's future choice available earlier
or changes the eight-position recovery screen.

Each comparison holds size, helper, allocation, replacement,
rewrite, lookup charge and one of 20 access conditions fixed.
Score one layout over the six histories × 48 calendars. Give a
free chooser the union separately on each history, then compare
with a rule using only information available at sealing:

* Validated Formula else Switch improved on the best of Flat,
  Log and Switch in **158/1,280** primary comparisons.
* Choose the smaller packed run between Ticks and Steps. It beat
  the better fixed codec in **10/5,120** compact comparisons.
* Both rules matched every eligible **mask** of the free chooser,
  not merely its total. No residual calendar gain for training.
  This says nothing about unknown workloads or optimizing CPU.

Keep both compact controls. Do **not** optimize a few remaining
bytes as if the entire domain belonged to one immutable run. The
next distinction is between an ordered multiversion index and a
protected **cross-run** layout: can an arbitrarily late correction
or a private branch move the winner without another independent
origin or a proportional rewrite? Keep the same costs for either
architecture. Reject any design that loses a historical cut or
requires an unpaid access to rule out a newer eligible correction.

## Reproduction

Use the project environment and set `SELECT` to the extracted
evidence directory. The [replay](../../tools/select-replay.nu)
builds deterministic outputs in a fresh directory. The [independent
checks](../../tools/select-evidence.nu) cover 1,216 primary and
3,072 compact deployments, **205,824** calendar limits, physical
transcripts, 63 negative controls, 41 switch controls (including
an accepted extension) and three independent price mutations.

```nu
cargo build --release --locked --offline -p qoredb-goals --bins
let work = (^mktemp -d /tmp/opencode/select.XXXXXX | str trim)
nu tools/select-replay.nu $env.SELECT ($work | path join replay)
```

Evidence SHA-256 `423e904f21ab9e7d0c20ee565d53c94098e71b49a83de3fc99e207fd559da273`.
Design observation 25:
`observation-6ccd4d5d436f7913da9fa0cc9cf0ca7841d0b620b9779ede21ed2217a88701b3`.
The [campaign](../campaign.md) and [joint qualification profile](../baseline-multipb.md)
remain binding. No representative history, service grant, approved
placement or production recovery budget is inferred from this run.
