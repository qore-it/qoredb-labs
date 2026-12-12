# Controls and bounds for architecture discovery 001

Read with the [decision rules](discovery-protocol.md). These are mechanisms
from the cited publications, **not** a current product feature survey,
an assertion that a competitor cannot meet a goal, or results reproduced
on QoreDB. The right column is the comparison we would require. The
strong control is a composition; its integration costs count too.

## What a serious comparison has to beat

| Primary source | Reuse in the control | Do not assume away |
|---|---|---|
| [Spanner, Corbett et al., 2012](https://www.usenix.org/system/files/conference/osdi12/osdi12-final-16.pdf) | Replicated groups, cross-group commit, bounded clock uncertainty and commit wait for external consistency; directory movement. | Price the time infrastructure or equivalent freshness fence, contention and the ownership switch. |
| [FoundationDB, Zhou et al., 2021](https://doi.org/10.1145/3448016.3457559) | Separate commit proxies, conflict-range resolvers, logs and storage. An empty range can conflict without locking each missing key. | A bounded window for live validation is different from retaining business history. Charge restarts of long interactive transactions. |
| [Calvin, Thomson et al., 2012](https://doi.org/10.1145/2213836.2213838) and [the distributed sequencing design](https://doi.org/10.1145/2556685) | Replicate batches and reconstruct logical order without routing every byte through one machine. | Discover and verify data-dependent footprints; knowing keys and knowing values are different. Merely concatenating ordered batches isn't new. |
| [Aria, Lu et al., 2020](https://www.vldb.org/pvldb/vol13/p2047-lu.pdf) | Execute against a batch snapshot, then resolve conflicts deterministically using actual sets, with reordering. | Include the batch barrier, skew, aborts and real-time/interactive semantics. Unknown footprints alone don't rule out ordered batching. |
| [SLOG, Ren, Li and Abadi, 2019](https://doi.org/10.14778/3342263.3342647) and [TAPIR, Zhang et al., 2015](https://doi.org/10.1145/2815400.2815404) | Exploit single-home locality or combine optimistic transaction decisions with replication instead of imposing one central orderer. | Include multi-home conditionals, contention and coordinator loss. A serializable execution does not automatically give a stable, incrementally publishable domain feed. |
| [Mako, Shen et al., 2025](https://www.usenix.org/conference/osdi25/presentation/shen-weihai) | Overlap speculative work with replication; track dependencies and rollback exposure. | Compare at the same external ACK boundary. Charge uncommitted dependency closure and bound cascading work. Do not import a published throughput figure. |
| [CORFU, Balakrishnan et al., 2012](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final30.pdf) and [Tango, 2013](https://doi.org/10.1145/2517349.2522732) | Separate log positions from data placement; build transactional objects and streams over the order. | Resolve holes, recover sequencing and bound playback. A reserved position is not a committed transaction. |
| [Time-Split B-tree, 1989](https://doi.org/10.1145/66926.66956), [fully persistent B+-trees, 1991](https://doi.org/10.1145/119995.115861) and [OrpheusDB, 2017](https://doi.org/10.14778/3115404.3115417) | Separate current and historical partitions; share indexes across versions; exploit a version graph and incremental repartitioning. | Count duplicated boundary versions, checkout, sparse divergence, pinned ancestors and branch-private erasure. A version DAG alone proves none of the query semantics. |
| [WiscKey, 2017](https://doi.org/10.1145/3033273) and [Aurora, Verbitski et al., 2017](https://doi.org/10.1145/3035918.3056101) | Separate keys from values during compaction; use bounded storage repair units and storage-side redo. | Make the control rewrite locators rather than payload when possible. Reclaiming stale physical copies cannot erase promised history. Restore and readiness are different. |
| [DBLog, 2020 preprint](https://arxiv.org/abs/2010.12597) and [DBSP, 2023](https://www.vldb.org/pvldb/vol16/p1601-budiu.pdf) | Interleave backfill with ordered changes using watermarks; maintain projections with signed deltas and cancellation. | Reconstructing latest state is weaker than emitting every intermediate transaction. Charge retained arrangements and verification through lag. |
| [Ranking stability](https://doi.org/10.14778/2535568.2448941), [time-travel retrieval](https://doi.org/10.1145/3673791.3698421), [range completeness](https://doi.org/10.1145/2810103.2813711) | Give both designs validity regions, versioned corpus statistics and checked range boundaries. | A ranking at one cut or a hash over a response does not establish closure at a later cut. |
| [Sheng et al., 2019](https://doi.org/10.1145/3329859.3329871) and [Calvin](https://doi.org/10.1145/2213836.2213838) | Predict conflict for scheduling; use reconnaissance and recheck as a non-learned control. | A predicted conflict probability is not a footprint; neither replaces actual predicate validation. |
| [ALEX, Ding et al., 2020](https://doi.org/10.1145/3318464.3389711) and [Doshi and Olston, 2020 preprint](https://arxiv.org/abs/2012.12501) | Correct a predicted position by search, or let a model define placement and store an exact mapping. | Give the control interpolation, caching and the same block layout. Verify negative lookups, older models, skewed updates and rebuild cost. |
| [iBTune, Tan et al., 2019](https://www.vldb.org/pvldb/vol12/p1221-tan.pdf) and [Yang et al., MLSys 2025](https://proceedings.mlsys.org/paper_files/paper/2025/file/e01c431bbb83153632c0dcfaf8ccda0a-Paper-Conference.pdf) | Model the effect of changing a resource allocation; separate workload-specific predictions from shared placement scheduling. | A service forecast is not a correctness guarantee. Account for drift, migration, pins, interference and the opportunity cost of moving the wrong unit. |

## Coupled scale scenarios

The [existing model](../scale-model.md) already covers pass times,
descriptor size and basic growth. Here we ask **which budgets compete**
on one resource. Decimal units throughout. These are illustrative inputs,
not measured performance, approved limits or a proposed replica count.

### Read bandwidth is a growing obligation

Let `H` be retained logical bytes. Assume 1,000-byte versions with 64
bytes of additional metadata each, no compression, two live copies, net
ingest `g = 100 MB/s`. Give the domain 10 GB/s of **read** bandwidth
with 20% slack (8 GB/s usable). During a repair window budget:

| Concurrent use | Conditional rate |
|---|---|
| Verify each physical copy every 30 days | `2 × 1.064H / (30 × 86400)` |
| Relocate 0.1% of one copy daily | `0.001 × 1.064H / 86400` |
| One consumer 30 days behind, catching up in 10 days while growth continues | `1.064g × (1 + 30/10)` |
| Reconstruct one 450 GB physical unit in 15 minutes | `450 GB / 900 s` |

Treat the streams as distinct reads at smooth rates. This excludes
ordinary query reads, writes, extra indexes, retries, network fan-out and
backups. It is not a universal lower bound: scans may share reads,
placement can change and repair can be scheduled differently.

| Logical history | Two copies incl. metadata | Verify GB/s | Move GB/s | Total incl. catch-up and repair GB/s | Required provision with slack GB/s |
|---|---:|---:|---:|---:|---:|
| 2 PB | 4.256 PB | 1.642 | 0.025 | 2.592 | 3.240 |
| 10 PB | 21.280 PB | 8.210 | 0.123 | 9.259 | 11.573 |
| 33.536 PB (2 PB + 10 years) | 71.365 PB | 27.533 | 0.413 | 28.871 | 36.089 |

The simultaneous budget is exhausted at **8.49 PB**, about 2.06
365-day years from 2 PB at this growth rate. Even perfect scheduling
and free placement cannot fit the 10 PB verification stream alone in
8 GB/s under these assumptions. If every physical byte must be read
each period, scheduling cannot make fixed bandwidth suffice indefinitely.
Scale independent verification capacity with history, localize repair,
and account for the oldest unverified byte. Sampling is not a full audit.

### The hot path is sensitive to shape, not just total bytes

Hold `g` fixed, one version per decision. If 1% of decisions require the
same noncommuting resource, average exclusive occupation there must be
at most `0.8 / (0.01 × decisions/s)` to leave the same slack. This is
**not** the end-to-end ACK deadline; many stages may overlap.

| Bytes per decision | Decisions/s | Extra 64 B/decision | Exclusive budget per hot operation |
|---:|---:|---:|---:|
| 100 | 1,000,000 | 64 MB/s | 80 µs |
| 1,000 | 100,000 | 6.4 MB/s | 800 µs |
| 100,000 | 1,000 | 0.064 MB/s | 80 ms |

Correctness requires ordering conflicting effects, not that every
conflict hold a lock through a network round trip. For a given exclusive
cost, doubling the hot fraction halves the budget. Batching, escrow or
commutative execution only help when the actual constraints admit them.

### Branching exposes the unit of change

Suppose an immutable base has `m = 4,096` equal-size rows per copy unit.
Independently replace each row once with probability `p`. A scheme that
rewrites a whole affected unit once touches expected fraction
`1 − (1 − p)^m`. At `p = 0.001`, that is **98.34%** of the base,
about 1.967 PB per 2 PB of *eligible base*, versus 2 TB of logical
changes. At `p = 0.0001`, it is still **33.61%** versus 200 GB.
The eligible base need not be the entire retained history. Contiguous
changes can be far cheaper; perfect clustering can approach `p`.

This rejects coarse whole-unit copying as the **only** divergence
mechanism, not copy-on-write trees. Compare fine-grained sharing,
append-only deltas, versioned routing and consolidation with the same
old pins. The omitted price of a delta is extra reads, indirection and
eventual maintenance; none is free.
