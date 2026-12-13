# Repair 018 — what can replace a lost zone?

**Coding can remove a shared bandwidth bottleneck and expose a link
bottleneck.** At 10 PB with all three helpers, a half-copy per zone
with selective packet reads fits both the repair budget and Mix's
hypothetical timing in 84 of 192 cases. With one of those helpers
unavailable it fits **zero**. Rotating three copies still fits 48.
No single layout covers the workload. These are generated cases, not
probabilities, a measured storage service or a qualification.

[Frozen test](repair-protocol.md) · [prices](repair-plan.json) ·
[follow-up bound](repair-cut.md) · [packet solver](repair-space.md) ·
[physical study](../../crates/goals/src/bin/repair-study.rs) ·
[rates](../../crates/goals/src/bin/repair-cost.rs) ·
[decision](repair-018.json)

## Keep the same history

[Mix 017](mix-017.md) needed up to 82.98 GB/s in a shared pool
provisioned at 50 GB/s. Don't solve that by dropping replicas without
checking what survives. Keep one day of hot outcomes in four full
placements. Convert the older data **and metadata** to an immutable
representation recoverable by any two of four cold zones. The new
target cannot depend on material from the lost zone. A third helper's
repair link may disappear without granting any extra hot votes.

The model carries forward 100 MB/s of useful writes, 20,900–180,100
distinct outcomes/s, private overrides, failed attempts, hot reads,
movement, audit, a lagging subscriber and growth. It **adds** reading
the tail once and archiving it at the new redundancy, even on Four.
Thus the control is slightly more expensive than in Mix. For each
case, meet the seven-day whole-zone requirement and the first 450 GB
in 900 s. Even the smallest target needs 1.711 GB/s, above the second
requirement of 0.5 GB/s. A uniform rebuild can put that unit first.

| Layout | Cold bytes stored per byte | Restore one zone: reads / writes | Reads without third helper |
|---|---:|---:|---:|
| Four: one copy everywhere | 4 | 1 / 1 | 1 |
| Three: omit a different quarter from each copy | 3 | 0.75 / 0.75 | 0.75 |
| Pair: two data and two parity packets | 2 | 1 / 0.5 | 1 |
| Access: four packets per zone | 2 | 0.75 / 0.5 | 1 |
| Edge: store five packets and parity twice | 2.4 | 0.6 / 0.6 | 1 |

These ratios exclude the hot day, extra copies, audit and queries.
They are per *original* cold byte, not per byte lost. Three is the
important control: every quarter survives in at least one of any
pair. When one helper is absent the two fast helpers can split the
remaining shared quarter, moving only 0.375 each.

For Access, packets are positions in a four-element vector per zone.
The [two check equations](repair-protocol.md) give a repair that
touches only half the packets on each surviving helper. Select the
two rows matching the lost zone's bit. The first equation restores
those rows. In the second equation, only the missing zone reaches
outside that selection, so it gives the other two rows. For Edge,
put one symbol on each edge of the four-zone complete graph. Each
endpoint stores it. Lose a zone and its neighbors can each send
one symbol. Lose another and one edge is gone from both ends: take
the five remaining symbols, not six, and use the XOR equation.

## What survived on disk

**240/240 exact replacements**, not 240 independent machines. Cross
all five layouts, four lost zones, three second-helper identities,
second path present or absent, and empty or half-warm spare. Unlink
the lost cold file, and the second one too in the absent cases.
Write 12 extents of 163,840 bytes each, each carrying three older
transactions, posting and coverage information, and deterministic
opaque filler. Check the whole generation against an external digest;
authenticate the selected fragments before using them. Reconstruct
only from the chosen helpers or the spare. Recheck every output packet
against its position in the original manifest.

The [finite search](repair-space.md) examined 20,544 packet subsets
and retained 120 nondominated cost witnesses across all losses.
A separate byte codec reconstructed the lost contents from **all
120**. All 30 layout/pair combinations decoded the file. With just
one remaining zone, only Four could. A single packet's minimum read
cost was quite different from a full restore:

| Layout | Worst packet reads with 3 survivors | With 2 | Packet size |
|---|---:|---:|---:|
| Four | 1 | 1 | 160 KiB |
| Three | 1 | 1 | 40 KiB |
| Pair | 2 | 2 | 80 KiB |
| Access | 3 | 8 | 20 KiB |
| Edge | 1 | 5 | 32 KiB |

These are logical access counts for independently selected **whole
data packets**, not physical requests or single-record latency. As a
sensitivity test charge the full 200 MB/s query budget at each
two-survivor amplification instead of the sequential price, holding
the full three repair links available. At 2 PB, Access loses all 56
joint fits and Edge all 40. At 10 PB Access keeps 84, Edge keeps 80.
No assertion about the frequency of those misses is justified.

### An interrupted rebuild with an active tail

The worker rebuilt the serving base at position 36 from the surviving
cold files. Its two synced live journals and checkpoints carried **only
new work**, not a second copy of the cold facts. The trial submitted
36 new attempts, including two exact retries, one multi-value change,
a conflict, a read-only result and a late event. A child pinned at
position 6 received ten private writes. The lagging feed started
from zero. At the fifth extent it was at 48, two behind the head.

After five installations and their live steps, the sixth was synced
but not installed. The parent delivered SIGKILL and checked the exit
signal. The new worker checked all five completed extents and the
pending one, rebuilt the cold base and attached the hot overlay. It
installed the pending extent without downloading it again. Later
the live policy at position 64 withdrew access to two keys and a
search term, including historical access. The final read used the
replacement plus one original zone. All runs ended at position
**70**, the same feed digest, private child and logical commitment
`0dcb08499affc9f60cc8d23da9fab78fbea141babb2b076f45b2947676df6cbd`.

The checker compares indexed points, temporal ranges and rankings
to scans of the actual position records. It also checks feed groups
and private reads. Each case performed 78 main point checks, 39
range checks and 48 search checks including boundaries, and delivered
70 transactions. The two tails wrote 17,414 B in 24 synced appends.
Per-case service checks traversed 25,559,040 decoded bytes in memory,
in addition to initialization. The full pair reads for the two worker
starts cost four zone images, the final pair another two and the
parent's readback another one. Resume rechecked half a zone. These
are separate from repair traffic, not hidden in the projected per-byte
ratios. The evidence separates manifest bytes, installation and
receipt syncs, checkpoint and fork writes and every helper selection.

The first component pilot had used future actions as cold data and
an index-shaped oracle. It is **not** counted. The recorded run uses
disjoint identifiers and an independently scanned answer path. Its
17 semantic controls include newly hashed bad postings, wrong cut,
holes, stale disclosure and a leaking private branch. For each layout
the physical controls also challenged the manifest, pending bytes,
installed prefix, spare and required helper. This is access withdrawal,
**not physical purge**. Generated records and the authority for the
original manifest are trusted. No protection against rollback of every
witness, mid-transaction crash, independent power loss or arbitrary
second voting loss was demonstrated. Service interleaves with repair
at known boundaries; this is not a concurrent throughput measurement.

## Resource result

The [rates](../../crates/goals/src/bin/repair-cost.rs) cover 11,520
rows: the same 192 offers at both sizes, five layouts, three helper
limits and two spare states. The shared pool is 5 GB/s per PB before
20% reserve. A separate directional test gives that allowance **each**
to reads and writes. It does not replace the shared test. Check source
reads, each residual repair link, target ingress and target writes too.
Steady shared I/O fits all 192 cases for all five layouts at both
sizes. The following is the degraded result with an **empty target**,
no audit credit. The counts in the last two columns also require
the *same trace* to meet Mix's 32 µs timing test. Only 87 could do
that before adding storage obligations.

| PB | Layout | Shared provision, 3 helpers (GB/s) | Directional + endpoints + timing, 3 helpers | Shared + endpoints + timing: full / quarter / absent third link |
|---:|---|---:|---:|---:|
| 2 | Four | 15.01–19.62 | 56 | 0 / 0 / 0 |
| 2 | Three | 11.77–15.48 | 84 | 0 / 0 / 0 |
| 2 | Pair | 10.65–14.05 | 56 | 0 / 0 / 0 |
| 2 | Access | 9.59–12.70 | 87 | 56 / 0 / 0 |
| 2 | Edge | 9.83–13.00 | 87 | 40 / 0 / 0 |
| 10 | Four | 65.22–83.80 | 56 | 0 / 0 / 0 |
| 10 | Three | 49.49–63.69 | 87 | 48 / 48 / 48 |
| 10 | Pair | 44.39–57.18 | 56 | 56 / 56 / 0 |
| 10 | Access | 39.07–50.38 | 87 | 84 / 80 / 0 |
| 10 | Edge | 40.05–51.63 | 87 | 84 / 68 / 0 |

With only two helpers, Pair, Access and Edge each read one full
history across them. Even at the lightest metadata price that is
**1.703 GB/s per fast link at 2 PB** (8.517 at 10 PB). The residual
link allows 1.6 (8) after reserve. At the heaviest price the demands
rise to 2.178 (10.888). All three designs miss this constraint, even
when aggregate I/O fits. At 10 PB, 96 Access rows fit the shared pool
alone in this condition. None fit the links. This isn't a claim about
every possible code or placement.

The warm replacement has an independently maintained subscriber
image of half the canonical cold extents, **not** a vote or an
already installed copy. It can supply those extents locally. Charge
that storage, audit, tail copy, full local read and target writes.
At 10 PB with the third link absent, Access then admits 56 joint
cases instead of zero. With all helpers it admits 68 instead of 84.
At 2 PB with the warm image **none** fit the shared screen. Reducing
cross-zone traffic alone does not guarantee a saving. This assumes
exact compatible bytes, not arbitrary reuse of a filtered feed.

The [independent ledger](../../tools/repair-rates.nu) re-derived
the 384 Mix baselines, every price and screen, and 34,560 source
calendars. One equal-age slice is due daily. On each of seven
rebuild days, schedule the matching slice of the chosen packets,
and fill the rest of that day's repair with future material. Only
the packets due **that day** may also count as audited. Scan all
other due packets separately. This credits at most 7/30 of repair
reads and keeps a 30-day maximum age into the following cycle. With
all helpers and no spare, Access reaches 64 joint cases at 2 PB and
87 at 10 PB with that credit. When the third path disappears the
link failures remain. This calendar assumes uniformly distributed
deadlines, stable routing and verifiable physical reads. The primary
result does not depend on realizing that overlap.

## What even an ideal designer cannot do

For the empty target let `a` be the independent fraction of the cold
history per zone, and `s` the slow link budget over the rebuild as a
fraction of that history. Any pair must recover the history, so
`a ≥ 1/2`. The recovered zone itself needs `a` of information. If a
surviving zone is known, then its own transfer adds no information;
the two other transfers together must supply at least `1−a`. Sum
these three inequalities, or just the two involving the slow link:

`remote reads ≥ max(a, 1.5(1−a), 2(1−a)−s)`.

Assume independent stored information within each zone and direct
helper-to-target transfer. Give the design every `a` from 0.5 to 1,
free computation and unlimited fast links. Charge the hot tail,
archive conversion, movement, queries, audit and the replacement.
The [follow-up](repair-cut.md) minimizes the resulting piecewise
linear bound at every possible corner. An independent discrete
calculation checked 601 choices on each of 2,304 curves; the
[second checker](../../tools/repair-bound.nu) prices each corner
again and compares to all the actual no-spare model rows.

| PB | Third link | Ruled out by shared I/O alone, of 192 | Timing fits not ruled out, of 87 | Same, with scheduled audit sharing |
|---:|---|---:|---:|---:|
| 2 | full | 128 | 56 | 64 |
| 2 | quarter | 192 | 0 | 56 |
| 2 | absent | 192 | 0 | 56 |
| 10 | full | 32 | 84 | 87 |
| 10 | quarter | 64 | 80 | 87 |
| 10 | absent | 96 | 68 | 84 |

At 2 PB with the third link absent, even the most favorable case
costs **8.523 GB/s** against **8 GB/s usable** without sharing. At
10 PB without that link, the unconstrained optimum moves to `a=2/3`;
the worst floor is still 45.59 GB/s against 40. Even the best
choice of code cannot fix the whole envelope on this topology.
These are conditional exclusions, not a proof against compression,
more independent zones or different replacement inventories.

## A reason to change the failure topology

As a planning calculation **after** the bound, hold the hot placements
fixed and vary only the number `n` of independent cold domains. Keep
one gone, one unable to help, `d=n−2` helpers. Assume minimum storage,
any `k` zones sufficient, all helpers sending optimally and equally.
One helper's data together with those of `k−2` others is short at
least `1/k` of the history. The other `d−k+1` transfers must cover
that deficit. Grant each helper exactly `1/(k(d−k+1))` of the cold
history to read and transfer. Charge `n/k` for archival writes and
verification. This is a bandwidth target, not a proven implementation.

The [calculation](../../tools/repair-horizon.nu) includes the hot
layer and checks all 192 calendars, `n=4…12`, `k=2…d`. For 2 PB,
the best worst-case shared demand at seven domains is **8.246 GB/s**.
At eight, `k=5`, `d=6` brings that to **7.749 GB/s** against 8 usable.
The same shape at 10 PB needs **28.433 GB/s** against 40 usable.
There is room to test an implementation assumption, **not** to
claim it fits: the tighter margin is only 251 MB/s. Seek and packet
size, small reads, helper fan-out, verification, codec CPU and
incomplete rebuilds matter. Eight endpoints under four common power
or administrative domains are not eight independent losses. No
deployment with eight independent domains is assumed available.

## Published controls

Targeted primary reading, 2026-12-13. No published latency, fault
assumption or proof is used as evidence about this deployment.

* [Small-d MSR codes](https://arxiv.org/html/1804.00598v2), §§V–VI,
  and [fractional repetition](https://arxiv.org/html/1802.00872v2),
  definitions 1–3, motivate checking both reconstruction and actual
  helper accesses. These are known design families, not claims of
  new code families. [Gao et al.](https://arxiv.org/html/2601.09300)
  distinguish packets read from packets sent; their functional repair
  result does not license changing a committed packet identity.
* [HyperParaRC](https://www.cse.cuhk.edu.hk/~pclee/www/pubs/tos25hyperpararc.pdf),
  §§2, 5, motivates the per-link maximum as well as aggregate bytes.
  [LESS](https://www.usenix.org/system/files/fast26-cheng.pdf) and
  [DRBoost](https://www.usenix.org/system/files/fast26-niu.pdf)
  motivate separate seek and degraded-read tests. Packet counts here
  are **not** measured seeks. [Leveled product codes](https://www.cse.cuhk.edu.hk/~pclee/www/pubs/infocom25.pdf)
  explicitly consider region-wide repair. Do not assume a single
  block failure when several packets share a failure domain.
* [BtrLog](https://arxiv.org/html/2606.27051v1), §§3–4, separates
  archive persistence from publication. [Rosé](https://www.vldb.org/cidrdb/papers/2026/p8-zarkadas.pdf),
  §4, motivates checking a consistent cut despite uneven progress.
  Neither an uploaded segment nor a pair of valid packets settles
  a suffix outcome. [Protocol-aware recovery](https://www.usenix.org/system/files/conference/fast18/fast18-alagappan.pdf)
  motivates restoring only against independently retained evidence.
  [ScyllaDB's incremental repair documentation](https://docs.scylladb.com/manual/stable/features/incremental-repair.html)
  illustrates why agreement markers and physical media checks must
  not be conflated.

## Reproduce

Use the project environment. `MIX_PACKET` is the exact 1,038,021-byte
`evidence/packet.json` in the Mix archive, not a regenerated CPU run.
Use a fresh directory. The study removes **only its generated cold
files** and kills its own worker. The two independently priced tables
and the 5.3 MB physical transcript stay outside the repository.

```nu
let d = (^mktemp -d /tmp/opencode/qoredb-repair.XXXXXX | str trim)
let prior = $d | path join mix.json
cp $env.MIX_PACKET $prior
cargo build --locked --offline --release -p qoredb-goals --bins
target/release/repair-cost $prior o> ($d | path join rates.out)
target/release/repair-cut $prior o> ($d | path join cut.out)
nu tools/repair-horizon.nu $prior o> ($d | path join horizon.out)
target/release/repair-study ($d | path join physical)
nu tools/repair-evidence.nu $d ($d | path join verified) --recorded
nu tools/repair-controls.nu $d ($d | path join negative)
nu tools/repair-ledger-controls.nu $d ($d | path join negative-rates)
```

`repair-study review FILES_JSON FRESH_DIRECTORY` checks the recorded
case order, commitments, masks, exact output and byte counts against
the original encoding and a separately replayed uninterrupted service.
The combined verifier also regenerates rates, checks calendar and
bound arithmetic, and emits `packet.json`, `resources.tsv`,
`endpoints.tsv` and `bounds.tsv`. `--recorded` binds the packet to the
decision. Negative controls rejected 16 changes to physical evidence,
two changed prior inputs, two clobber attempts, eleven ledger changes
and three changes to the bound. This is a non-promoting observation,
not a pass of the [joint profile](../baseline-multipb.md).
