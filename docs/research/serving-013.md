# Can one serving commit preserve four different historical cuts?

**Yes for the tested histories.** A single physical catalog transaction
kept the intermediate versions, the gap for an aborted attempt, the
original receipts and a fork from the first position. It cut the number
of durable serving catalog commits from 192 to 48 across three voters
per timed cell. It did not collapse four decisions into one version.

**No path met every operating requirement.** Only three of the 12
release cells passed. All three used the checked suffix. That path
reduced the usual foreground wait but occupied the busiest voter for
longer than synchronous grouping in every matched case.

[Frozen protocol](serving-protocol.md) · [model](../../tools/serving-model.nu)
· [engine](../../crates/engine/src/quorum/replica/publication.rs)
· [driver](../../crates/engine/tests/serving.rs)
· [verifier](../../tools/serving-evidence.nu) · [decision](serving-013.json)

## What has to survive?

[Interactive 012](interactive-012.md) shared voting and learning,
but applied each serving position separately. Its first five
uninterrupted groups per cell averaged 57.009 ms across 60 closes.
Holding other costs fixed, getting below 40 ms requires removing
29.84% of that time. Replacing four equal waits with one requires
those waits to account for at least 39.78%. Those historical calls
are a planning reference, **not** a matched baseline.

Keeping only the last value is incorrect. Three binary writes and
an abort can encode eight different histories but only two final
values. In the actual branch test the initial value was `original`.

| Group position | Decision | Latest key 1 at this cut |
|---|---|---|
| 1 | Write `red` at effective time 30 and another key on the second route | `red` |
| 2 | A transaction that had read the old key 1 tries to change key 2 and aborts | `red`, same version |
| 3 | Write `blue` to key 1, also at 30 | `blue`, later recorded time wins |
| 4 | Write `red` to key 1 at time 5 | `red`, a new version; effective time 30 still selects `blue` |

The sibling forked **from position 1**, not the end of the group.
The historical position still identified the original version after
installation, reopen, replacement and a sibling write. An erasure of
key 7 invalidated raw old views; obtaining the same cut under current
policy did not restore the old plaintext. The test checks logical
redaction, not physical purge.

## Where the work went

All three paths retain the same Complete voting evidence, majority
reads, ordered validator, logical group seals and individual version,
decision and retry identities. These are local serving policies enabled
by `Replica::use_publication` under the opt-in `quorum` feature. The
ordinary store still commits a single request by default.

1. Construct the serving changes against the durable catalog plus
   earlier constructed positions. A repeated key observes its actual
   predecessor. `Read::At(branch, position)` resolves the stored root
   at that logical position and checks current authorization.
2. Group immutable objects by their two routes. When installing, write
   each affected owner once, in parallel with the other owner and with
   catalog preparation. Wait for both owners before the catalog can
   become durable. Every arm gets this overlap.
3. **Pipeline** makes a durable catalog commit for each position.
   **Grouped** stages the same frames, request rows, history, entity and
   effective-time indexes in [one writer](../../crates/engine/src/commit/series.rs).
   The backend still has one writer; independent catalog commits do not
   run concurrently. Grouping removes waits, not index entries.
4. **Suffix** uses the same grouped install but lets a separate worker
   drive it. The authoritative command and decision are already durable
   on a majority, and the logical serving changes are constructed and
   checked before the reply. The [bounded suffix](../../crates/engine/src/handoff/suffix.rs)
   supplies uninstalled positions, including the objects named by
   their seals. Reads use only entries at or before their requested
   cut. History continuation must retain the predecessor from an
   earlier pending page, not just the last durable version.

Fresh admission reserves room for the next four-position run. Holding
four pending positions while the worker was stopped refused more fresh
work before voting; exact retries and reads still worked. A different
replica can have a different install frontier. Before accepting work
that would exceed the hard eight-position replay limit, a lagging
voter must install its existing suffix. Elections and re-enrolment
also flush pending serving state on intact processes. A crash discards
the volatile suffix, not the certified commands.

### Interrupted installation

Child processes aborted after staging a grouped catalog transaction
but before sync, and after the second per-position durable commit.
Reopen found respectively none and exactly two of the four new
positions. The store tests also compare frames, receipts, successive
cuts, time ties and delete/restore chains with scalar publication.

At the replica level, injected barrier failures forced reopen, not
continued service from an uncertain catalog. Recovery applied four
or two missing decisions as appropriate. In the integration histories
all voters closed and reopened after the fork and erasure. The suffix
path recovered exactly those two decisions before serving old cuts.
The grouped and pipeline paths had no missing projection work.
These local tests do not simulate a failed device or independent sites.

## Measured release comparison

Cross 0/8 earlier decisions with repeated or distinct keys within
each group and the three policies, rotating order. The producer
scheduled 16 groups at 125 ms intervals per cell. Each included a
two-route write, an invalidated read, another write and a read-only
outcome. The repeated-key profile reuses the low key **within** the
group; it is not continuous contention on one hot key across groups.

The foreground client obtained its views, submitted the group, then
checked fresh and intermediate results. A separate worker flushed
the voters and copied the exact four-position interval to a nonvoter.
It did not set the next client deadline. The maximum producer lateness
was 95 µs. At two seconds we counted both finished foreground checks
and finished maintenance. Later work was drained and verified without
crediting it to the interval.

| Path | Median close | Worst close | Closes ≤40 ms | Foreground done by deadline | Maintenance done by deadline | Cells passing all limits |
|---|---:|---:|---:|---:|---:|---:|
| Pipeline | 102.725 ms | 618.435 ms | 0/64 | 62/64 | 50/64 | 0/4 |
| Grouped | 55.914 ms | 123.538 ms | 0/64 | 64/64 | 64/64 | 0/4 |
| Suffix | 25.434 ms | 343.004 ms | 62/64 | 63/64 | 62/64 | 3/4 |

A close clocks the successful `certify` call. Scheduled-to-reply
also charges queueing, input assembly, an admission refusal and any
wait to retry. The worst scheduled-to-reply times were 619.674,
125.041 and 344.424 ms respectively. The gate uses the **maximum**
per cell, not its median. All 768 timed decisions ultimately completed:
384 committed writes, 192 conflicts and 192 read-only outcomes.
The corresponding 192 groups were not 768 independently arriving
clients.

The suffix miss was the eight-earlier-decision, repeated-key cell.
The fifth group took 343.004 ms to close. Five later groups met
backpressure and waited for prior maintenance before retrying.
Fifteen foreground and 14 maintenance groups finished by the deadline.
That cell also missed foreground headroom. The trace does not isolate
why the initial wait was long. The shared host showed variable
latencies in the other harnesses too. No timing miss was rerolled.

### Cost at equal logical work

Per timed cell, after setup, across three voters:

| Path | Catalog commits | Owner commits | Serving frame growth | Total voter install time |
|---|---:|---:|---:|---:|
| Pipeline | 192 | 96 | 448,432–464,682 B | 3,232–3,396 ms |
| Grouped | 48 | 96 | 448,234–466,132 B | 1,351–1,438 ms |
| Suffix | 48 | 96 | 448,208–466,334 B | 1,556–1,684 ms |

These are sums over concurrent voters and may exceed the two-second
window. Owner work overlaps catalog preparation. Do not add the
individual timers to wall time. Each active serving buffer held at
most four positions on these runs. Peak serialized requests and
objects were 14,922–15,486 B per cell's largest buffer, not heap usage.
The extra read work was visible: the voters inspected 1,920–1,968
pending rows or fragments in Pipeline and Grouped, versus 2,512–3,041
in Suffix. The suffix moved work; it did not make it disappear.

Grouping reduced total successful close time **40.2–57.9%** versus
Pipeline in the four matched blocks. The suffix reduced that time
another 22.2–57.6% versus Grouped but raised summed install time
8.2–17.8%. Its busiest voter was occupied 3.8–36.5% longer. Occupation
counts time inside peer calls, donor service under lock and explicit
flush work on that voter, including waits. It excludes time waiting
to enter the peer, client serialization and the independent learner.
This is not device I/O, CPU usage or a multi-host rate.

The learner copied 72,102–73,144 encoded bytes per timed cell. After
drain, remove voter 0, promote at the exact head, remove donor 1,
elect, then retry all 17 groups and extend the sibling. The exclusive
switch took 55.100–69.298 ms. Post-replacement checks compared 6,816
points, 5,826 ranked/history pages and 4,830 feed pages across cells.
The [logical replay](../../tools/serving-history.nu) reconstructs the
raw command and branch pin chains, decisions, expected cuts and counts;
the Rust oracle compares the actual returned documents and scores.

## Why pivot again?

Keep Grouped as the lower-occupation control and Suffix as the
shorter-foreground alternative. No production selection. As a
conditional bound, erase construction and installation entirely but
hold the observed acceptance and learned-ledger times fixed. Sum those
two nonoverlapping times on each voter, take the largest sum, then
divide by 16 groups. Even this leaves **44.560 ms per group** in
the failed suffix cell. Across cells the smallest corresponding
per-position figure was 5.467 ms, far above the illustrative 8 µs
occupation budget. This is not a universal lower bound: changing
placement or interference can change those waits. It rules out
planning on serving-only savings at unchanged voting costs.

[Query Fresh](https://www.vldb.org/pvldb/vol11/p406-wang.pdf) motivates
separating recoverable log data from repeated materialization.
[LogDrive](https://www.usenix.org/conference/osdi26/presentation/vickers)
distinguishes sequencing from durability. [Distributed Speculative
Execution](https://www.usenix.org/conference/osdi26/presentation/li-tianyu)
motivates accounting for removed waits and recovery obligations; no
external answer here is speculative. [Bodega](https://www.usenix.org/conference/osdi26/presentation/hu-guanzhou)
illustrates why fast local reads need an explicit authority argument.
The existing majority read barrier was retained. None of the papers'
performance or safety results transfer.

## Reproduce

From the project environment, with core dumps disabled:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-serving.XXXXXX | str trim)
cargo test --offline --locked -p qoredb --features quorum --lib -- --test-threads=1 commit::series:: handoff::suffix:: quorum::replica::publication::
^timeout -k 10s 1500s cargo test --offline --locked --release -p qoredb --features quorum --test serving o> ($w | path join run.log)
nu tools/serving-evidence.nu ($w | path join run.log) ($w | path join checked)
```

Use `--recorded` only on the archived release trace. The model takes
the preceding study's `costs.tsv` as its argument. These runs used
generated histories, trusted in-process peers and local XFS directories.
They do not demonstrate sustained throughput, physical erasure,
independent machine failure recovery or the joint multi-PB contract.
