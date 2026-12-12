# When does it pay to keep the empty-range check local?

**Locality bought a read hop, not a free decision.** A count and
last-touch stamp for each registered range behaved exactly like the
unsplit layout of an ordinary transactional index. Sharing parts of
overlapping ranges let the index pass eight more cases. When relevant
writes could move too and the placement lasted 16 windows, moving
the primary records was cheaper than maintaining either projection.

This is a finite design screen under [frozen assumptions](locality-protocol.md),
not measured performance or a multi-PB qualification. No storage or
transaction defaults changed.

## What changed from the prediction study

[Dependency 004](dependency-004.md) assumed the pointer owner P could
sometimes execute the next read nearby. Here the destination lives at
D and requires permission from P. A transaction writes two effects
outside the guarded ranges only if the selected range is empty and its
read remains valid. We priced four ways of doing that:

| Placement | How the answer is obtained | Where work moves |
|---|---|---|
| Forward | P forwards to D without a client round trip. | One additional hop per read. No additional local data. |
| Co-locate | Move the eight covered current key slots to P. | Larger move and repair. If the writer still needs D, its group crosses owners. |
| Secondary index | Maintain exact aggregates for shared subranges at P. | Writers install key changes and freshness evidence. Readers combine disjoint parts. |
| Direct summary | Materialize one exact aggregate per registered range at P. | One probe per read but more counters to maintain when ranges overlap. |

The source of truth remains the ordered history. An index can answer
locally only when it covers the **same** domain, branch, ownership
generation, policy, time selector, prefix and history commitment as
the trusted fence. The two projection paths receive that stamp, not
the source rows. They get no free remote check after the read.

## The crossover

For `R` reads and `W` prepared write groups per window, the most locality
can save is `4R` ticks. Subtract synchronous update work `U` and extra
probes `Pₑ`; charge two transfers of local state `S` over `H` windows.
The precise saving over forwarding in this model is:

```
H × (4R − U − Pₑ) − 2S
```

For an interior key in three predicates, a direct summary pays one
coverage update, one key delta, three counter updates and `b` extra
coordination ticks per group. With `b = 4`, break-even before transfers
is **2.25 reads per write group**. Including the seven resident units
in this case, the cost threshold is `R/W > 2.25 + 0.875/H`.
Beating forwarding still does **not** mean meeting the absolute gate.

The gate allows 90% of 24 ticks per offer, including transfer work,
and at most 32 ticks from offer to completion on the healthy serial
lane. The queue carries across windows. Transfers consume capacity;
they are not modeled as pauses. A prepared group contains **two**
ordered mutations; it is one offer, not two separately priced ACKs.
There are four groups per window, alternating parent and fork. Each
inserts and deletes one key, leaving a real conflict even though
the final range is empty. The conditional reads follow the group.

## Results

The 192 cells vary write location within the key space, read mix,
reads per group, placement lifetime, writer routing and coordination
price. Every cell includes all 64 index layouts, **12,288** layout
comparisons. The best layout is selected in hindsight. Counts are
sensitivity points, not workload frequencies or a deployable policy.

| Write keys | Cells | Forward | Co-locate | Direct summary | Fully split index | Any passing index |
|---|---:|---:|---:|---:|---:|---:|
| Outside every predicate | 64 | 0 | 32 | 64 | 28 | 64 |
| Edges, two predicates | 64 | 0 | 20 | 28 | 0 | 28 |
| Interior, three predicates | 64 | 0 | 20 | 20 | 0 | 28 |
| Total | 192 | 0 | 72 | 112 | 28 | 120 |

Forwarding uses `20 + 24r` ticks for one group and `r` reads. At even
the smallest tested `r = 1`, that averages 22 ticks versus the
21.6-tick ceiling. Its zero passes are a consequence of this budget,
not evidence that remote transactions are generally infeasible.
In 28 cells the lowest-work index beat forwarding but no index passed.

**Exclude the 64 easy outside cases.** Of the 128 cells with relevant
writes, an index was the lowest-work passing placement in 40,
co-location in 32, and **none passed in 56**. Co-location won all
32 relevant cells with freely routable writes and 16 windows of use.
At a one-window lifetime it passed none. With anchored writes, a
passing index always cost less than a passing co-location. Expensive
coordination cut index passes on relevant writes from 40/64 to 16/64.

| Reads per group, relevant writes only | Cells | Cheapest: co-location | Cheapest: index | No pass |
|---:|---:|---:|---:|---:|
| 1 | 32 | 8 | 0 | 24 |
| 2 | 32 | 8 | 4 | 20 |
| 4 | 32 | 8 | 12 | 12 |
| 8 | 32 | 8 | 24 | 0 |

The selected indexes waited at most five ticks in the queue and peaked
at 29 ticks; passing co-locations waited at most eight and peaked at
32. Both ended with zero foreground debt. With anchored relevant writes,
one read per group, `b = 4` and 16 windows, co-location instead built
up a 260-tick wait and still owed 256 ticks at the next offer.

### Why the representation matters

The four windows are `[0,4)`, `[2,6)`, `[4,8)`, `[0,8)`. The first
three layout bits split the narrow windows at their midpoints. Bits
3–5 split the widest window at 2, 4 and 6. Equal tiles are stored and
updated once. Only three layouts were selected, breaking ties by peak
response and then layout number:

- **0, unsplit (82 cells):** the direct summary, including all its
  update costs. This equality is by construction, checked against a
  separate array representation. It rules out a claim of novelty for
  the summary itself.
- **16 (24):** answer the widest range by composing the two existing
  halves. One extra probe on that query avoids a dedicated wide counter.
- **7 (14):** split the narrow ranges into shared two-key tiles while
  keeping the widest range whole. Useful when reads favor the widest
  predicate, but writes still need to maintain all four.

**How much could choosing a layout buy?** Layout 0 passed the most
cells of any single fixed layout (112). All eight additional index
passes had interior writes and `b = 0`. Two already passed by moving
the primary, so the combined coverage rose from 130 to 136, not 138.
A rule derived **after** the run reproduced the index pass/fail
decisions in all 192 cells: choose 0 except on interior writes, then
choose 16 for rotating reads or 7 for wide reads. It knows the scenario
labels, does not necessarily minimize work and has no holdout. This is
not a reason to train a controller.

For example, with four rotating reads per interior write group,
anchored writers, `b = 0` and one window, the budget was **432 ticks**:

| Plan | Foreground | Move + repair | Total | Healthy peak | Pass |
|---|---:|---:|---:|---:|---|
| Forward | 464 | 0 | 464 | 24 | No |
| Co-locate | 432 | 80 | 512 | 28 | No |
| Direct summary | 420 | 14 | 434 | 25 | No |
| Fully split | 436 | 10 | 446 | 23 | No |
| Layout 16 | 420 | 10 | 430 | 24 | Yes |

Layout 16 traded four fewer counter updates for four extra probes.
Its **smaller repair footprint**, not lower foreground work, made the
difference. Even this layout missed once an extra hop was charged per
affected group. The example has just two ticks of spare budget; it
is not a recommendation to adopt layout 16.

## Correctness and limits

The [model](../../crates/engine/tests/locality.rs) keeps live counts and
the last recorded write, including zero-net changes. Disjoint counts
sum; the maximum touch position gives the range revision. Verification
includes every eight-key membership pattern against full event replay,
not only empty endpoints. An intervening insert/delete invalidated all
three affected predicates while a disjoint predicate remained valid.
Late corrections and time ties were checked separately from recorded
order on a private fork. A missing delta, reordered prefix, stale owner,
wrong scope or unavailable placement could not authorize a write. After
owner loss, rebuilding required the complete independent history and a
new generation. Lost ACKs replayed the original receipt even after
handoff and a pointer change. The logical request includes branch,
policy and time selector, not physical generation. A changed scope
cannot obtain a previous receipt or publish a second result under the
same domain and request ID.

The score prices a **verified current image** for move and repair, not
historical replay or the downtime of recovery. The fault tests use
replay as a correctness oracle. A real design must supply that image
and its authority, or charge the higher rebuild cost. The horizon
repeats the window's demands, not its logical identities. The first
fork change allocates a private copy; subsequent changes to that same
tile reuse it. There is no credit for discarding history.

Trust in a common ordered decision and its coverage watermark is an
assumption. The packet digest detects a changed delta, not an authority
that omitted a change before sealing. An outside write benefits from
certified non-interference, not guessed silence. A proof for an unchanged
head needs no extra lookup; concurrent validation after an intervening
write can cost additional probes or a retry. The healthy queue excludes
that contention, actual replication, directory construction, selector
proliferation, changing registrations, network stalls and outage latency.
The test does not implement generic predicates, arbitrary historical
queries, distributed commit or production branch recovery.

## Prior art and decision

[Predicate consistency](https://doi.org/10.1145/360363.360369) and
[incremental view maintenance](https://doi.org/10.1145/16894.16861)
are established mechanisms. [Lee et al.](https://www.vldb.org/pvldb/vol13/p3112-lee.pdf)
describe a distributed secondary index as a differently partitioned
replica with synchronous commit optimizations. Hence the control gets
batching, incremental updates and even a zero-extra-hop sensitivity.
No throughput or correctness result transfers from those papers.

**Equivalent mechanism; do not tune a separate summary.** Keep
transactional indexing and physical placement as controls. The
[campaign](../campaign.md) turns to the cases that failed every
placement: when may a conditional action be decided at validation
instead of returning an intermediate answer to the caller?

## Reproduce

In Nushell from the project environment:

```nu
let work = (^mktemp -d /tmp/opencode/qoredb-locality.XXXXXX | str trim)
cargo test -p qoredb --test locality --offline --locked -- --nocapture --test-threads=1 o> ($work | path join model.log)
nu tools/locality-evidence.nu ($work | path join model.log) ($work | path join cells.ndjson)
cargo build --locked --offline -p qoredb-goals --bin qoredb-goals
target/debug/qoredb-goals record-design --archive ($work | path join designs) --plan docs/research/locality-protocol.md --decision docs/research/locality-005.json --evidence ($work | path join cells.ndjson)
```

The [replay tool](../../tools/locality-evidence.nu) reconstructs tile
incidence, charges, queues, gates and selections independently. The
[decision](locality-005.json) is a non-promoting design observation.
