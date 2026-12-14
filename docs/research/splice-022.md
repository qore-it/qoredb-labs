# Splice 022 — one inserted byte, three cold packets

**A late edit need not rehash the shifted suffix.** With 1,024-byte
leaves a one-byte insertion plus tail deletion opened **1,696 of
100,000** old bytes. The optimistic CPU-based service price met
13,896 ns in all 31 samples. Eight distant overwrites managed
**0/124** across four page sizes. A newly supplied opaque value also
managed **0/124**. These are different caller contracts.

**Keep the conditional Log and the independent Image as controls.**
The Log can use the same prepared tree and hot proof. Persisting
direct Tree descriptors did not improve the tested shifted lookup.
At 2 PB raw, even a favorable sharing assumption left only **32 of
48** original server calendars affordable in the eight-child Shift
case. Reading just one packet instead would admit 48. This is a
reason to test physical page boundaries, not to tune hash workers.

[Protocol](splice-protocol.md) · [profile](splice-plan.json) ·
[cost contract](splice-cost.md) · [field diagnostic](splice-fields.md) ·
[planning commands](splice-space.md) · [decision](splice-022.json)

## What changed, and what didn't

[Ingress 021](ingress-021.md) established that a digest supplied
early does not mean two owners have the bytes. Here a tenant has a
complete verified **base** at the issuer and both owners. An actual
edit arrives late. The binding includes the grant, tenant, branch,
object, actor, generation, order, retry and predecessor. The caller
cannot pick the trusted anchor. A missing or withdrawn base blocks
reuse, not a reason to infer absence or synthesize a new body.
An independently authorized full replacement needs no earlier data.

Three representations receive identical knowledge and an identical
ordered step. Log records the edit and base reference. Tree retains
direct references to unchanged ranges, the literals and the new
nodes. Image installs an independent copy. Building that copy on
the critical path would require at least 100,000 ns at the specified
one-byte/ns copy price. A lazy Image receives the same fast path
only while the Log protects it. Charge the materialization.

The branch and retention contract still applies during movement and
replacement. No cross-organisation base, metadata or learned policy
sharing. No client choice before its public predecessor. No change
to the eight-position recovery screen, 20% reserve or assumed
32 µs common publication step. These experiments use generated
bytes. They neither measure that step nor establish durable ACKs
across independent sites.

### A proof of exactly what moved

The [pruned tree](../../crates/goals/src/splice/cover.rs) retains a
summary for each maximal unchanged or wholly removed subtree. Open
raw leaves only at interior edit boundaries. First reconstruct the
old commitment from **all** of this evidence, including discarded
parts. Hash the retained fragments and new literals, and join them
with the unchanged subtrees in their new order. Relative lengths let
an unchanged subtree move. The new root commits to the chosen tree
shape too: do not use it as a layout-independent byte identity.

Each [measure](../../crates/goals/src/splice/seal.rs) includes length,
the first and last two bytes, the number of overlapping `aba`
occurrences, and a digest. Check both possible start positions in
the last two bytes of the left child. Advancing the left prefix length also
changes the right offset. The [full-byte oracle](../../crates/goals/src/splice/oracle.rs)
maps original bytes to output positions, independently derives
contiguous retained subtrees, and recomputes commitments and counts
from actual bytes. Small exhaustive tests include one-byte leaves
and leading, trailing and adjacent edits. Checking one literal is
not evidence of arbitrary full-text ranking or index freshness.

| 1,024 B leaves | Late literal B | Old opened B | Proof B | Body bytes hashed | New nodes | Zero-flight model ns |
|---|---:|---:|---:|---:|---:|---:|
| Dot, one overwrite | 1 | 1,024 | 1,364 | 2,048 | 12 | 5,452 |
| Shift, insert and remove last | 1 | 1,696 | 2,232 | 3,392 | 18 | 8,599 |
| Scatter, eight overwrites | 8 | 8,192 | 9,376 | 16,384 | 71 | 33,100 |
| Block, aligned replacement | 4,096 | 0 | 480 | 4,096 | 8 | 10,882 |
| Fresh, independent bytes | 100,000 | 0 | 0 | 100,000 | 1 | 200,642 |

Body hashing includes old leaf validation and rehashing exposed
fragments, **not** the separate command hash. Shift's command costs
121 B. Its first and short final leaves supply 1,024 + 672 bytes;
98,304 bytes remain under untouched summaries. The new value
inherits 99,999 old bytes. Only **one** is new useful input, not
100,000. Block can be cheaper than eight changed bytes because
its endpoints coincide with page boundaries. Fresh needs a new
directory if it is to become a future base.

## Resident CPU test and calendaring

One release trial on a Threadripper 7980X. Rotate 20 combinations
over 32 generations. Exclude only generation zero. Each site gets
its own index and bytes; time three validations **serially** and
use the maximum plus the measured comparison as a favorable parallel
price. Add one ns per command byte and the 160 ns debit. No extra
charge for the local proof fetch already timed. Record propagation
separately. This price is neither an observed parallel latency nor
a measured RPC. No timing reruns for a better result.

| Leaf B | Dot fits / 31 | Shift | Scatter | Block | Fresh | Median earlier build per site, ns |
|---:|---:|---:|---:|---:|---:|---:|
| 256 | 31 | 30 | 0 | 20 | 0 | 179,272 |
| 1,024 | 31 | 31 | 0 | 31 | 0 | 115,805 |
| 4,096 | 31 | 14 | 0 | 29 | 0 | 101,908 |
| 16,384 | 0 | 0 | 0 | 0 | 0 | 99,329 |

At 1,024 B Shift ranged from 7,322 to 9,485 ns with median 7,832.
The fastest Scatter took 21,473 ns and the fastest Fresh 208,125 ns.
Do not prefer a serial Fresh scan to the [striped control](ingress-021.md)
on these figures: both missed the binding deadline. At 256 B the
slow Shift at generation 9 took 17,618 ns and remains in the sample.

Use the original 48 State and 64 transfer calendars, one paid
preparation workspace and unchanged body reservations. Reserve
`3(proof + 64(new nodes + old merges))` B of scratch and
`192 + 3(96 + 12·edits)` B per pending bulk in addition to the
original charges. This is compact logical space, not allocator RSS.
The 113,520 B scratch for Scatter at 4,096 B already leaves eight
original nine-bulk burst cases unable to admit even a 1 ns price.

The [two scheduling directions](../../crates/goals/src/bin/prefix-audit/splice.rs)
checked 6,720 boundaries; 286,720 Fill runs replayed the actual
causal choices. For the original 1,024 B Shift at 250 ns, **48**
server, **40** Mixed and **32** Turn calendars fit, and the causal
server rule covered 48. Aggregate fits over all 31 recorded prices:

| Edit | Server / 1,488 | Mixed | Turn | Causal server |
|---|---:|---:|---:|---:|
| Dot | 1,488 | 1,240 | 992 | 1,488 |
| Shift | 1,488 | 1,240 | 992 | 1,488 |
| Scatter | 1,362 | 1,178 | 930 | 1,240 |
| Block | 1,488 | 1,240 | 992 | 1,488 |
| Fresh | 1,240 | 992 | 868 | 769 |

These are repeated price substitutions in finite calendars, not an
arrival distribution. Count a success for a selector only if **all
48 server calendars** fit. Among 155 shape/generation pairs per
flight, the best fixed page versus free per-pair choice scored
93/93 at zero and 250 ns, 85/93 at 1,000 ns and 59/61 at 5,000 ns.
The oracle sees the future timing and can switch directories for
free. None rescues Scatter or Fresh. No authorized signal or joint
cost case supports training.

## When the schema, not the selector, changes the answer

The follow-up [field test](splice-fields.md) was specified **after**
the CPU trial. The distant edits were all in column 17 of eight
12,500-byte records. Try every supported uniform width from 2 to
100,000 bytes. Even a layout oracle missed: the best fragment plan
took 24,780 ns; giving the same control a whole-leaf reseal instead
took 20,164 ns. Both minima were at width 200.

A **prior** 64-byte header and an independent tail in every record
change that calculation to 8,260 ns. But moving the edit just over
the header boundary loses the property. How many possible late
columns can a single fixed ordered partition cover?

| Flight ns | Passing columns / 12,500 | Maximum full row length | Minimum concurrent choices for all columns |
|---:|---:|---:|---:|
| 0 | 904 | 1,056 | 14 |
| 250 | 840 | 992 | 15 |
| 1,000 | 652 | 804 | 20 |
| 5,000 | 103 | 255 | 122 |

The [bound and witness](splice-space.md#qoredb-goals-field-space)
charge even an unaffordable tail. At zero delay one optimal partition
has lengths `264, 264, 264, 112, 11596`. The first four leaves
cost 13,892 ns each; four ns of slack isn't operating headroom.
The tree uses 5,056 B of earlier index at each site. The number of
choices is a necessary lower bound, not a construction. Across 102
column exercises, byte openings and sibling commitments reconstructed
the same results as complete rebuilds. Corrupt bytes or siblings
failed validation. No CPU speed is inferred for this second design.

## Paying for historical reads, protection and renewal

The [lifetime contract](splice-cost.md) matches 384 original
Array8 uniform State bills, then charges 2,880 combinations, each
over all 48 matched IDs. A star is one immutable base and 1, 8 or
64 direct children. No child is a free base for a longer chain.
The one-packet oracle includes the original degraded query service
and no incremental read packets. The ordinary stress reads the
edited 4 KiB window from distinct cold children without metadata
reuse. No audit sharing. Link speed is full or one helper at 25%.

For Shift the output `[4096,8192)` maps to `[4095,8191)`. With
1,024-byte leaves this opens five leaves in two physical packets.
The command and window evidence fit a third. In the eight-child
raw Log example, 112,480 B of earlier material plus eight 121 B
edits represent nine versions, **113,448 B** before redundancy.
The Tree costs 122,664 B; standalone Image costs 1,013,280 B.
Their projected bytes are not new input or qualification payload.

| Shift, Log, 8 children, 1,024 B, at 250 ns | No displacement | Steady sharing | One packet, no displacement | One packet, steady sharing |
|---|---:|---:|---:|---:|
| 2 PB raw, full | 20 | 32 | 44 | 48 |
| 2 PB raw, throttled | 20 | 32 | 40 | 48 |
| 2 PB Blend, either | 48 | 48 | 48 | 48 |
| 10 PB, either shape or link | 48 | 48 | 48 | 48 |

These are joint **server** fits out of 48, also attained by Fill
on every sampled Shift price. The Tree ties the raw rows. Requiring
every surviving child to be detached before losing its parent leaves
20 raw fits for both link speeds, just like independent images. The
two-owner rewrite needs 899,840 bytes **per owner** in addition to
the old representation at the switch. Revoking rights to all
affected versions is a different operation; it never grants a right
to detach them.

Across all 360 alternatives per deployment not one covered all raw
2 PB calendars at the actual lookup price. Even with sharing the
best covered 44 and 40. At the lower one-packet price 88 and 64
covered all 48. Synthetic Blend and the scaled 10 PB budgets are
not permission to assume a compression ratio, independent sites
or a particular production demand.

**A concrete stopping test.** For case 190 with eight children,
the favorable raw Log one-packet bill leaves 245,799,859 B/s of
shared service, **195,886,951** with throttling. One more degraded
packet per query costs 457,812,500 B/s. With two extra packets,
at most 26.8450% or 21.3937% of the original query rate can incur
the extra work, even spending all that slack. This is an upper
bound before any new maintenance, not an estimated hit rate.

## Two local takeovers

The [physical trial](../../crates/goals/src/bin/splice-recovery.rs)
crosses all three authorities, Shift and Scatter, and four cuts at
1,024 B. One publisher process writes two independently checked
owner directories. Kill it after preparation, one vote, both votes,
or a reachable reply. Remove B and the harness journal. Re-protect
on C, kill that recovery and remove A, issuer and original case
metadata. Start again from C and blank D.

All 24 preserved the prior version and the private divergent edit.
The six preparation-only results remained **Unknown**, with only
the prior feed entry. All 18 accepted cases requalified both new
copies, checked exact retry bytes and produced one target entry.
Six one-vote and two-vote pairs had identical surviving evidence.
Every decided cell also rechecked a pre-withdrawal snapshot against
a retired grant. The old snapshot alone could not authorize access.
These are visibility and reconstruction checks, not proof of secure
physical destruction. Shift and Scatter both counted 1,598 matches;
the first offsets were 124 and 123. A count alone would miss this
distinction. Compare the full offset digest and the actual bytes.

| Eight cells per layout | Written B | Read B | File syncs | Copies |
|---|---:|---:|---:|---:|
| Log | 4,417,007 | 30,676,119 | 444 | 214 |
| Tree | 4,449,130 | 30,852,319 | 482 | 244 |
| Image | 7,419,511 | 32,274,837 | 474 | 228 |

Three positions checked per takeover, not three file reads. The
Log's two or eight edit instructions still describe **one** target
position. Direct Tree reads use persisted slice descriptors; image
reads use installed bytes. The harness retains proofs and intent,
validates against full data and checks both replacement votes before
retry. This is not a measurement of the compact wire layout. Separate
snapshot-copy and offline audit ledgers exclude them from the table.
File syncs are not directory syncs or independent power-loss safety.
Renamed retired paths remain available to the auditor; recovery
does not read them and is not sandboxed. No partition or real
distributed election is simulated by the two directories.

## Research controls

- [Finger trees](https://www.cs.ox.ac.uk/ralf.hinze/publications/FingerTrees.pdf)
  and [Hashrope](https://arxiv.org/abs/2610.16144) motivate relative
  measures and persistent splicing. A rolling fingerprint isn't a
  trusted content commitment. [Dynamic authenticated indexes](https://www.cs.bu.edu/~reyzin/papers/auth-db.pdf)
  separate freshness from proof correctness.
- [Authenticated pattern matching](https://vldb.org/pvldb/vol8/p750-papadopoulos.pdf)
  and [dynamic suffix arrays](https://arxiv.org/abs/2201.01285)
  motivate checking exact coverage after edits, not generalizing a
  static index or a single literal to arbitrary ranked queries.
  [LBFS](https://pdos.csail.mit.edu/papers/lbfs:sosp01/lbfs.pdf)
  makes boundary stability a control, not a novelty claim.
- [Aurora](https://web.stanford.edu/class/cs245/readings/aurora.pdf)
  and [Neon](https://neon.com/blog/get-page-at-lsn) strengthen
  the log control with derived indexes and bounded reconstruction.
  [Iceberg](https://iceberg.apache.org/spec/) and the
  [Mercurial censorship plan](https://www.mercurial-scm.org/wiki/CensorPlan)
  motivate retention over live references and explicit replacement
  of dependent edits. [Deduplication side channels](https://www.pinkas.net/PAPERS/hps.pdf)
  are a reason not to assume cross-tenant sharing.

## Reproduction

Use the project environment. Set `SPLICE` to the extracted evidence.
Replay the **original** chronology, not another timed run:

```nu
cargo build --release --locked --offline -p qoredb-goals --bins
let work = (^mktemp -d /tmp/opencode/qoredb-splice.XXXXXX | str trim)
nu tools/splice-replay.nu $env.SPLICE ($work | path join replay)
```

[Replay](../../tools/splice-replay.nu) rebuilds the deterministic
stages, the physical tree and the [combined packet](../../tools/splice-evidence.nu).
The offline checker reconstructs 1,920 site roots from 640 rows;
620 non-warmups. Chronology SHA-256
`480432229b5598e6957516f67b408ad2e85b86955f64e2a9f206fda866c9154c`.
The [external controls](../../tools/splice-controls.nu) exercise 12
clock, 14 takeover, 12 disk and seven cost/input changes. No replay
can prove that an elapsed time was observed. The copy of the **earlier**
Ingress trace in the working evidence directory failed the freeze
check (zero bytes). It was restored byte-for-byte from the verified
prior archive. The Splice chronology was intact.

Packet SHA-256 `bb7aa43fcbe8fae0a41f48d0038a125a5ff573b01f458429cd5b92d99d2c268f`.
Observation `observation-56fda3b00cce3035d514e611bd2b3916a208229229d9b63725d47418334b8dd4`
is not a promotion. Keep the [joint qualification contract](../baseline-multipb.md)
and [campaign](../campaign.md).
