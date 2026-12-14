# Edge 023 — one shifted record, but who selects it?

**A shifted 4 KiB window can come from one data record once the
correct temporal entry is known.** The peak record sharing one
base and eight one-byte shifts was 4,516 B. A 4,608 B slot fits;
a guarded 4,096 B payload alone does not. The ordered Log can
install the same derived projection as the Tree. Keep both the
Log and independently materialized Image controls.

At **2 PB raw**, one sealing pass, 512 B allocation, pooled stripes
and a quarter-speed helper, the directly addressed Log projection
fit **48/48** server calendars with the entry resident, **36/48**
when the entry was cold. Sharing one root across a run drastically
reduces root memory but requires a trusted ordinal. **The study
did not establish a one-read temporal query from a key**, an
independent durability profile or a qualified architecture.

[Frozen protocol](edge-protocol.md) · [profile](edge-plan.json) ·
[price contract](edge-cost.md) · [direct diagnostic](edge-direct.md) ·
[run diagnostic](edge-canopy.md) · [decision](edge-023.json)

## Why change the representation?

[Splice 022](splice-022.md) could prove the insertion from a small
part of a pinned base, but reading new bytes `[4096,8192)` required
old bytes `[4095,8191)`. Two data packets and independent metadata
left 32 of 48 raw cases. Case 190 had only **195,886,951 B/s** of
room at the former one-packet oracle price. An extra degraded
packet at the original query rate costs **457,812,500 B/s**.
Making a second lookup a little faster would not remove its bytes.

Try three ways of moving the necessary information:

1. **Route** keeps an aligned 4,096 B packet and a protected ticket
   with the missing prefix and suffix, splice bounds and a digest
   binding scope, full anchor packet and output. For One's page 1
   the prefix is a single byte. This implementation authenticates
   the whole 25-ticket vector for the requested version. Charge
   the entire vector, not just the byte used by this lookup.
2. **Bundle** stores the union of original intervals once. Recipes
   preserve each view's order. A 64 B locator selects the group,
   slot width, membership and root. Each record pays a 64 B guard,
   16 B header, 8 B per view, 4 B per original run and 160 B for
   the page's five sibling hashes. Padding is authenticated.
3. **Image** gets both techniques but has independent data. It
   cannot reference another version's packet. Detaching protected
   children before parent retirement must restore that independence.
   The comparison includes the earlier Log protection to installation.

Source positions, **not equal byte values**, define sharing. Two
arbitrary 4,096 B windows displaced by one need 4,097 bytes of
information between the record and any data-dependent side state.
The [solver](edge-space.md) minimizes group count and then peak
bytes over a fixed membership for every page. It does not claim
the chosen encodings are information-theoretically optimal.

## What fits in the same record?

The fixture is nine 100,000 B versions × 25 logical windows,
including the 1,696 B tail. Independent byte splicing checks the
source ranges. Each literal has its own source. The [second
implementation](../../tools/edge-cover.nu) enumerated all 21,147
partitions for each single-cohort family, and 780 compatible
partitions for the private split.

| Family | One-group peak B | Groups at 4,608 / 5,120 / 6,144 / 8,192 B | Peak at 4,608 B |
|---|---:|---:|---:|
| One: insert one byte and remove the last | 4,516 | 1 / 1 / 1 / 1 | 4,516 |
| Spread: shifts 1…128 by powers of two | 4,763 | 2 / 1 / 1 / 1 | 4,531 |
| Wide: shifts through 2,048 | 8,517 | 5 / 4 / 3 / 2 | 4,597 |
| Twin: also overwrite both sides of the edge | 4,556 | 1 / 1 / 1 / 1 | 4,556 |
| Private: split grants 5 + 4 | forbidden | 2 / 2 / 2 / 2 | 4,432 |
| Fresh: independent bodies | 37,212 | 9 / 9 / 9 / 9 | 4,348 |

For One, the largest record is the first window: 4,104 distinct
bytes, nine members, 25 recipe runs and 240 fixed bytes. The peak
is not necessarily at the most frequently queried position. No
family fit 4,160 B under this bundle format. First fit matched
the optimum **count** on the six grids. A [four-view counterexample](edge-space.md#a-case-that-separates-first-fit)
needs three first-fit groups versus two optimal.

### What the files actually did

[Build and reopen](../../crates/goals/src/bin/edge-study.rs) all
72 eligible representations, including alignment and singleton
controls. Read every window twice: once with a previously read
directory and once with a cold directory. **32,400** data record
reads requested 174,873,600 B. Cold trials also requested 18,300
guarded locator packets, 76,128,000 B. Counts refer to file requests,
not physical cache misses. The unguarded directory export is retained
for verification and coding, not counted as another serving copy.

For One, Route uses 14,608 B of tickets: 1,600 B for the base and
1,626 B for each child. Three of the eight child vectors straddle
metadata packets, so a sweep of page 1 costs eleven locator reads.
Align the vectors to avoid this: eight reads, but five packets on
disk instead of four. Bundle uses nine 64 B locators in one packet.
The separate current temporal catalog still costs 576 B per star.
For Wide the corresponding Route directory contains **112,233 B**.
Charging only the one-byte Shift prefix would hide that growth.

Nine fully empty pages and nine matches across logical page
boundaries occurred in each One placement. A direct full scan
checked the per-window counts plus crossing starts. A word at
the join between the bridge and its anchor was recovered exactly.
Content, membership and grant checks precede exposure. Rehashing
an incorrect posting or substituting a valid record from another
cut was not enough. This is still a bounded literal posting, not a
ranked index or proof of absence outside a named window.

## The binding comparison

Use the **One** family only for the new joint prices. Reproduce
the frozen 022 ledger first. The 48 original State IDs keep their
own hot and cold charges. In the [model](edge-cost.md) a new
projection either adds to existing retention, or replaces only
the charged cold bodies while keeping all indexes, commands,
hot material, repair, renewal and audit work. No audit credit.
Only use the second price when the new representation is actually
installed and eligible. Paying for separate streams padded to
80 systematic slots per star tests the alternative to full stripes.

The following table uses 2 PB raw, Log, cold replacement, pooled
stripes, 512 B allocation, quarter helper and one seal per star.
The miss is a **locator** miss for the first four rows, a **temporal
entry** miss for the last two. Earlier temporal selection and the
current grant are always required. Counts are affordable server
calendars out of 48; all prices below include the 019 degraded
rotation. A 4,160 B guarded record costs 4,608 B after rounding.

| Placement | All-hit | 10% | 25% | Fully missed | Maximum miss rate for 48 |
|---|---:|---:|---:|---:|---:|
| Packed Route | 48 | 44 | 44 | 32 | 4.5380% |
| Aligned Route | 48 | 44 | 44 | 36 | 5.6804% |
| Bundle 4,608 | 48 | 48 | 44 | 36 | 22.9908% |
| Bundle 5,120 | 48 | 48 | 44 | 36 | 10.3431% |
| Direct 4,608 | 48 | 48 | 44 | 36 | 24.1650% |
| Direct plus dedicated catalog packet | 48 | 48 | 44 | 36 | 23.6046% |

The [price verifier](../../tools/edge-prices.nu) independently
recomputes the Array8 bills and integer miss ceilings. For the
4,608 B Bundle in case 190, read plus write is
`5,986,811,508 + 1,896,617,503` B/s against 8,000,000,000 usable.
Each cold directory fetch adds 507,031,250 B/s at full frequency.
So `floor(116,570,989 × 10⁶ / 507,031,250) = 229,908` misses per
million. One more fails. This is a service bound, not a forecast.

The same Bundle permits 33.3787% misses with full repair links.
Rebuilding per append rather than per star cuts the throttled
allowance to 3.0019%. Charging whole 4 KiB device blocks makes
the record 8,192 B and leaves at most 40 cases even on hits.
The no-displacement alternative fits at most 36 with sector
allocation. For the isolated-star stress, even the best direct
choice fits only 44. At matching sector prices the best
independent Image and fully detached alternatives each fit just
four raw throttled cases on hits. Compare the [prior 022 control](splice-022.md):
an extra indexed projection can cost more than an ordinary image.
Do not buy it simply to reduce the number of reads.

Synthetic Blend and the scaled 10 PB budgets both admit 48 on
the shared 4,608 B Bundle even at full locator misses. Neither
assumption establishes the available resources or compression of a
real organisation. The memory sensitivities below assume all-large
100,000 B versions; they do not describe every event in a domain.

### Direct entry: remove the second address, not the authority

In the [first diagnostic](edge-direct.md) the 64 B selected entry
contains routing fields and a digest of those fields, context and
group root. Use the address only as a hint. Reconstruct the root
from the candidate, compare the entire binding and recheck the
live grant. All **10,800** windows across 48 placements matched.
The trusted logical index receipt covers the nine entries. In
the private control their physical cold catalog pages are split
by cohort, with zero fill in the other cohort's slots. The test
opens 4 KiB from a cold catalog per query; prices also include
guards and degraded access. Every cold locator needs a trusted
anchor outside the untrusted record.

Direct eliminates the separate lookup **given the entry**. The
full all-large 2 PB directory plus authority sensitivities are
33.74 TB for Route, 2.56 TB for Bundle and 1.28 TB for Direct.
At 24.1650% allowable misses, even optimal caching of uniformly
requested direct entries needs **970,688,000,000 B**. Full cold
temporal selection remains a miss for 12 of 48 cases.

### Canopy: one trusted root for many sealed stars

The [second diagnostic](edge-canopy.md) assumes the authorized
temporal service supplies a **stable ordinal** in a sealed,
same-cohort run. Put the path to that run's root in the record
itself. Authenticate the ordinal and all nine scopes under each
star leaf. Keep the previous authority charge; add 64 B per root
and another 64 B of lookup traffic. Do not build a new proof on
the read path.

The [file trial](../../crates/goals/src/bin/edge-canopy.rs) sealed
64 distinct stars, closed and reopened the 8,192,000 B file and
checked **14,400** responses using a single selected 64 B root,
one 5,120 B record each. It rejected 43,202 scope, ordinal, proof,
root and truncation challenges. This is a **plain-file** experiment.
Only depth six was built. No code repair or deployment result at
this new width follows from the earlier 4,608 B study.

| Depth | Slot B | All roots at 2 PB, B | Room in case 190, B/s | Seconds to fill at 100 versions/s | At 0.1 versions/s |
|---:|---:|---:|---:|---:|---:|
| 0 | 4,608 | 142,222,222,272 | 119,356,182 | 1 | 90 |
| 2 | 4,608 | 35,555,555,584 | 119,388,758 | 1 | 360 |
| 6 | 5,120 | 2,222,222,272 | 55,266,433 | 6 | 5,760 |
| 9 | 5,120 | 277,777,792 | 55,266,433 | 47 | 46,080 |
| 18 | 5,120 | 542,592 | 55,266,433 | 23,593 | 23,592,960 |
| 19 | 5,632 | 271,296 | −8,861,340 | 47,186 | 47,185,920 |

Depth 18 needs 5,092 B; one more sibling makes it 5,124 B. That
crosses an allocation boundary and loses four cases. At depth six
allow at most 10.9000% root misses, or 1,980,000,064 B of uniformly
cached roots. This is **not total index memory**. A further mandatory
cold ordinal fetch would exceed the 55.27 MB/s margin. At the slow
cohort rate only depths through nine can both fill in a day and fit
the tested budget. At depth 18 a run represents 235,929,600,000
logical bytes; retain the prior representation until sealed. Under
per-append rewrite stress only depths through two clear the throttled
screen. Root size alone would select the wrong architecture.

## Coded data, coded locators and revocation

Use the actual [019 equations](topology-protocol.md#distinguish-the-codes)
on two independent stripes. One has 25 occupied 4,544 B data slots
of 80, the other one 4,096 B locator slot of 80. Distinct background
fills the rest, not credited as useful history. Guards add 64 B on
every helper. Isolate a node and withhold a different one on disk
for all 56 ordered pairs. The [recovery test](../../crates/goals/src/bin/edge-repair.rs)
reassembled **12,600** logical windows from actual surviving symbols
and recovered the exact ordered bytes and locator each time.

- Of 8,960 systematic symbols, 6,720 were direct. The 2,240 missing
  ones needed 13,440 helper reads. Rebuilding a lost node took eight
  rows from each of six helpers, 5,376 reads across both stripes.
  The six five-helper fallbacks per pair and stripe took 53,760
  more reads. Pair matrix total: 79,296 reads, 347,633,664 B.
  This includes deliberate alternative reconstructions, not one
  production repair. Direct-entry fallback separately verified
  another 12,600 answers with 3,150 data and 126 catalog reads,
  reusing recovered symbols across views in the correctness test.
- A single logical record therefore does **not** imply one helper
  or one device request under loss. Pair the endpoints into four
  real failure sites and lose two sites: all 12 ordered group
  pairs have a second valid codeword agreeing on the survivors.
  An independent commitment can detect a wrong reconstruction;
  it cannot manufacture missing data.
- Kill installation after five complete rows and one pending row.
  Reject a corrupt pending packet and wrong generation. Advance the
  durable authority fence from epoch 4 to retired epoch 5 before
  resuming. Both attempts together read 96 helper packets, 442,368 B.
  Refuse the pre-withdrawal snapshot and every tested stale access
  before and after completion. Positive decoder checks against the
  former grant are separate controls, not authority to serve.

This exercises local files and a process kill. Renamed zones are
restored between trials. The grant provider and trusted root are
experimental inputs, not signatures or a distributed authority.
It checks refusal after withdrawal, **not** physical erasure. No
guarantee of power-loss, multi-host or repeated reconfiguration
safety follows.

## Keep the timing and the failure cases

The [join](../../crates/goals/src/bin/edge-join.rs) keeps the same
48 State IDs and the earlier 31 measured Shift prices. At 250 ns,
with all 48 storage cases eligible, model and observed-price
substitution admit 48 server, 40 Mixed and 32 Turn cases in each
generation. Fill covers the server set. At 5,000 ns only 25/31
generations cover all 48. A fully cold 36-case direct placement
at 250 ns leaves **36, 36, 28, 36** respectively. Do not mix these
with the earlier 64 transfer calendars (64, 52, 40, 64 modeled)
or Fresh (40, 32, 28, 24 original). No Shift timing is lent to
an unidentified edit. No new hot timing was run.

Across 960 matched contexts, a free choice of placement per calendar
never improved the best fixed storage coverage for the same context
and miss condition. At 512 B allocation, 157/320 contexts covered
all 48 with hits and 140/320 with the catalog cold. The result is
not a universal ranking or a training set. It rules out using
prediction **alone** to fix this grid.

## Controls and sources

[Indexability](https://dsf.berkeley.edu/papers/pods97-index.pdf)
and [range bounds](https://cgi.di.uoa.gr/~elias/papers/paper-hkmps02.pdf)
motivate counting redundancy against actual blocks. [Time-split
pages](https://www.vldb.org/pvldb/vol1/1453951.pdf), [page
deltas](https://source.wiredtiger.com/develop/arch-page-delta.html)
and [LoopDelta](https://www.usenix.org/system/files/atc23-zhang-yucheng.pdf)
give the log local reconstruction and motivate charging for renewed
locality. [WarpDrive](https://vldb.org/2026/Workshops/VLDB-Workshops-2026/CDMS/CDMS26_8.pdf)
is a workshop abstract, not a source of measurements here.
[Freshness](https://openproceedings.org/2008/conf/edbt/XieWYM08.pdf)
and [SADRA](https://arxiv.org/abs/2609.31119) motivate a separate
current check. [Fragment verification](https://www.pdl.cmu.edu/PDL-FTP/SelfStar/podc07.pdf)
and [Copysets](https://www.usenix.org/system/files/conference/atc13/atc13-cidon.pdf)
motivate charging the proof and testing real failure groups.

## Reproduction

Set `EDGE` to the extracted archive in the project environment.
The [replay](../../tools/edge-replay.nu) recreates the files and
all deterministic results from the frozen inputs, including the
original chronology from Splice. The [verifier](../../tools/edge-evidence.nu)
checks all 14,528 layout prices, 697,344 calendar limits, physical
answers and 53 independent mutation/no-clobber controls.

```nu
cargo build --release --locked --offline -p qoredb-goals --bins
let work = (^mktemp -d /tmp/opencode/edge.XXXXXX | str trim)
nu tools/edge-replay.nu $env.EDGE ($work | path join replay)
```

Evidence SHA-256 `5e49b3a6f9685a4e2a441979084240cd5b9f6eb827f0d502089f7e083189b5b1`.
Observation `observation-94c85f97810038d43a612d5d4cd4aa61f3ece4d5d3f698d7144143bf3487b20b`
does not promote an architecture. The [campaign](../campaign.md)
now tests the missing ordinal and authorization dependency. The
[joint multi-PB profile](../baseline-multipb.md) remains open.
