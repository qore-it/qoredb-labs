# QoreDB Labs

**Start in QoreDB Labs** (`qoredb-labs`) to plan or resume work on the
database. Use the [campaign](docs/campaign.md) and [Choosing work](docs/handoff.md#choosing-work)
to pick the next experiment. When evidence gives **QoreDB** (`qoredb`)
a concrete production decision, work can proceed in parallel there.
Otherwise, keep experimenting here.

**Has this been tried?** From Labs, search `cargo findings "retry misses"`.
Use `cargo findings --id folio` for the control, result, source and
what would justify reopening it.
Use `cargo findings` for the [seven parallel tracks](docs/research-tracks.md)
and active plans. [Search and record findings](docs/research-memory.md).

Labs develops the database and verification framework. The separate
production project owns builds, qualification and release decisions.
Labs registers tested **source revisions**, not release binaries.
The first entry, [P001](registry/00000001.json), pins a commit, its file
inventory, manifests and verification record. Production can build that
commit without a Labs artifact. See [the registry and feedback workflow](docs/source-registry.md).

To list available revisions from this checkout (Nushell and Bash):

```sh
cargo run --locked -p qoredb-goals -- release-registry --registry registry --json
```

QoreDB is a Rust/Linux event database in development. Its goal is to be
**the enduring source of truth for a whole domain**. Transactions, branches,
temporal queries, ranked search and replay must agree on one history as it
grows across machines and generations of storage.
The [growth objective](docs/scale-model.md#keep-the-event-source)
is to add capacity without requiring applications to replace their
event source. 2 PB is a qualification floor, not a product ceiling.

The [master roadmap](docs/roadmap.md) shows what works, what still
needs evidence and how the database, verification framework, research
methods and autonomous optimisation fit together.
The [architecture references](docs/architecture-references.md) explain
which ideas from other systems could help and which guarantees still
need evidence in QoreDB.

## Start here

**Next-generation engine: [Keel](docs/keel-engine.md).** The experimental
Rust API `qoredb_reference::next::Engine` accepts transactions on
its own storage, with durable retries, writable forks and stable
replay across pack moves. It is not a reader for the ordinary store.
See the [first integration results and limits](docs/research/keel.md).
Run on generated temporary data from Labs (Nushell and Bash):

```sh
cargo test --locked --offline -p qoredb-reference --test keel --test keel_compare
```

For fresh Keel stores, [Weft](docs/research/weft.md) compares
the original files, compact pages and reusable paired storage.
[Darn](docs/research/darn.md) can skip unchanged bytes on reuse
while still checking every byte before selection. These are
[explicit creation choices](docs/keel-engine.md#index-storage), not
upgrades to an existing database.

**Try one sale across inventory, checkout, finance and the warehouse.**
This runs the actual server and CLI on a fresh temporary store, rejects
a second sale of the same unit, then backs up, restores and reconciles
the history. From the Labs root (Nushell and Bash):

```sh
cargo test --locked -p qoredb-cli --test service one_sale_survives_restore -- --nocapture
```

[Run the applications separately](docs/session.md) or connect your own
program with `qoredb session`: send a JSON line, read the answer, then
choose the next operation on that same connection. This is a local,
single-trust-domain development build, not a production installation.

The [documentation index](docs/index.md) gives concise pointers by role and task. The main areas are:

- **Product engine and CLI:** [try the database](#try-the-database) and [run the server and Rust client](#run-the-server-and-rust-client), or read the [operator CLI](docs/operator.md) and [architecture](docs/architecture.md).
- **Verification and research:** [check a build](#check-a-build) and [catch performance regressions](#catch-performance-regressions), then use the [verification record](docs/verification.md), [campaign](docs/campaign.md) and [goal framework](docs/goal-framework.md).
- **Handoff to production:** see [working with the production project](docs/handoff.md), the [source registry](docs/source-registry.md) and the [single-node release process](docs/production-releases.md).
- **Historical evidence:** [measured development studies](docs/studies/recovery-001.md), the [verification record](docs/verification.md) and [earlier experiments](#architecture-and-research) below.

## Single-node production releases

The [production project's release process](docs/production-releases.md) targets an ordinary
Linux store holding a few terabytes. The initial configurable target is
**3 decimal TB of retained main-history payload**. It is **not yet
qualified**. Production builds from a verified VCS revision, tests the
result and owns its artifacts, approvals, rollout and rollback. The
`qoredb` crate, command and on-disk formats keep their product names.
This does not lower the multi-PB goal.

For the distinction between preparing an empty index and catching up
on existing data, see the [populated-store study](docs/research/backfill.md).
It measures scheduled arrivals as well as time inside the service.

At startup and before handoff, run the paired change check from the `qoredb-labs` root. The same command works in Nushell and Bash:

```sh
cargo peers
```

It shows both projects' major changes; see [working with the production project](docs/handoff.md) for the boundary and procedure. QoreDB Labs owns development, verification and the source registry. The sibling production checkout `../qoredb` owns builds, qualification, release approval and operational history. Independent Labs build and test remain supported when production is absent, but `cargo peers` must not claim production is current.

## Research programme

The [architecture review](docs/research/convergence-062.md) compares
468 designs under mixed load, loss and growth. The research CLI
can index reviewed sources, generate alternatives, simulate shared
resource queues, explain which constraints interact and run the
local database controls through a fresh restore. The [finite price
comparison](docs/research/finite-063.md) then tested 60 indexed
designs against checked transaction histories. None fit the shared
link through growth. [Upstream reconstruction](docs/research/upstream-064.md)
cuts the bytes reaching that port but requires more traffic elsewhere.
The experimental quorum API can confirm a group of pending starts
together. [Resident voter workers](docs/research/dispatch-065.md)
reduced dispatch time, but even the fastest isolated replay missed
the serial caller's budget. [Owner-driven completion](docs/research/owner-066.md)
cut matched median dispatch from 166 to 46 µs. Registration and copying
brought it to 69 µs against about 20 µs available. Continuous polling
also exceeded the CPU budget. [Voter fetch](docs/research/delivery-067.md)
saved traffic only when a missing voter never asked for its copy. If
the reply was lost after transfer, direct push used 416 fewer bytes
and one fewer round trip. [Online indexed serving](docs/research/online-068.md)
cut median dependent scalar point reads from 373 to 81 µs. The
complete transaction and delivery path still missed the budget.
[Reusing canonical inputs](docs/research/layout-069.md) made vote
values 14.48% smaller but increased stored ledger growth by 1.81%.
None of these experiments changes the default.

The regular local store supports a same-user database server, persistent
Rust and [JSON-lines clients](docs/session.md), writable branches, guarded multi-entity
transactions, exact retries, temporal range queries, ranked text search, durable main
subscriptions, online indexing, range partitioning and external placement, audit and offline
backup/restore. The [multi-PB target](docs/contract.md)
is **not qualified**. Interactive quorum transactions are in the
[separate local reference](docs/reference.md).
The [preinstalled wave experiment](docs/research/wave-order.md)
compares building serving catalogs ahead of a decision with
[verified inline publication](docs/research/cut-order.md). Lookahead
helped when later requests were already available, but inline publication
still finished first. Neither met the ingest budget.
The [indexed outcome log](docs/research/file-order.md) serves a bounded
history without another catalog. Even the storage operation alone
missed the budget on the test host.
The [protected mount experiment](docs/research/mount-order.md)
lets a returning reader open that history from one root page while
the storage owners remain live. Owners pay to verify the data again
after restarting.
The [compact generation study](docs/research/value-order.md) measures
how much of that verification can also serve requested values. Bulk
export and isolated point reads have different costs.
The [sector experiment](docs/research/sector-order.md) reads a
version in 512 bytes and finds it by key and cut with a second
read. Smaller Linux transfers did not establish cheaper flash
access or affordable random lookups across the whole history.
The [route experiment](docs/research/route-order.md) removes the
second read when the complete history proves a repeating key
pattern. Other histories keep the original lookup.
The [directory trial](docs/research/directory-order.md) searches
eight generations together, retaining sparse corrections exactly
and using the on-disk key table for highly variable histories.
The [column trial](docs/research/column-order.md) searches across
two volumes without a supplied winner. It removes key-table reads
when columns share exact time patterns.
The [ownership trial](docs/research/fence-order.md) replaces a walk
of every file with a check before and after each read under one
exclusive local owner. Mean time fell from 89.71 to 59.25 µs on the
same generated requests. Rechecking new volumes a second time would
exceed the modeled bandwidth budget. This is not distributed fencing.
The [repair trial](docs/research/custody-order.md) rebuilds a lost
pack from three survivors and passes its verified file directly to
the reader. This saved reads, but pausing the whole reader through
verification was too slow at the modeled repair rate.
The [standby trial](docs/research/overlap-order.md) verifies a
replacement while the old files still serve reads. Median time
until a new reader completed its queries fell from 16.59 to
3.19 ms. Complete repairs did not get faster, and the required
parallel repair capacity is still unproven.
The [paired trial](docs/research/pair-order.md) prepares two repairs
concurrently. When both were ready on different volumes, one shared
selection roughly halved cumulative reader interruption compared
with two separate selections.
The [retirement trial](docs/research/retire-order.md) keeps displaced
files reserved while a worker removes them. Median time holding
the selector fell from 16.88 to 5.55 ms. Complete repairs did not
get faster, and the two-pair limit still constrains throughput.
The [admission trial](docs/research/admit-order.md) lets one
reservation follow a repair from staging through cleanup. At equal
scratch space, booking cleanup later did not improve the modeled
capacity. The [readback trial](docs/research/readback-order.md)
let a ready repair serve a reader while a different volume was
still being verified. Median time from the peer's first block
to a fresh answer fell from 19.40 to 6.63 ms. Separate selections
still cost more than one joint selection. Independent preparation
of multiple repair pairs remains unproven.

## Run the server and Rust client

In one terminal, start a disposable store. Wait for the `ready` line:

```sh
cargo build --locked --release -p qoredb-cli --bin qoredb
work=$(mktemp -d)
db=target/release/qoredb
"$db" init "$work/store"
"$db" serve "$work/store" --socket "$work/q.sock"
```

In another terminal, set `socket` to the path printed in that line:

```sh
socket=/path/from/readiness/q.sock
cargo run --release --locked -p qoredb --example client -- "$socket"
printf '%s\n' '{"op":"info"}' | target/release/qoredb request --socket "$socket"
target/release/qoredb stop --socket "$socket"
```

The [client example](crates/engine/examples/client.rs) reserves a seat,
checks visibility from another connection and retries the same transaction
after reconnecting. One event reaches the feed. Use a fresh store to run
the example again. For concurrent ingest, `serve --group-size 8` lets
waiting main writes [share a durable commit](docs/server.md#sharing-a-durable-commit)
without merging their receipts or positions. The default remains one.
See [server limits and the wire protocol](docs/server.md).
The direct commands below use a separate store, not the open server.

## Build indexes without stopping clients

Pass `--maintenance auto` to `serve` to resume unfinished main indexes
and create a text index after repeated selective searches. Use `eager`
to start building immediately when you already know search matters.
The default is `off`. To inspect progress from another terminal:

```sh
printf '%s\n' '{"op":"maintenance"}' | target/release/qoredb request --socket "$socket" --pretty
```

An uncovered search still uses an exact scan. Indexing costs writes
and space; use the [maintenance benchmark](docs/maintenance-benchmark.md)
to measure the tradeoff on one history. See [when the server starts
and resumes work](docs/operator.md#automatic-online-maintenance).

## Partition older history while serving

On a **backed-up** store, add `--partition-rows 64 --hot-rows 128`
to `serve`. Once 64 positions are eligible, the server starts moving
whole main transactions into sealed ranges in the same file. It leaves
the newest 128 positions alone. Clients keep using the original pins,
request IDs and delivery tokens. The first move changes the layout;
older binaries refuse it. Movement is off by default.

Send `{"op":"partitions"}` with `request`, or use `qoredb status ROOT
--partitions` after shutdown. See the [operator guide](docs/operator.md#online-range-partitioning)
and the [matched comparison](docs/partition-benchmark.md). Sealing can
cost space as well as save it.

For a smaller sealed representation, add **`--compact-frames`**.
The server verifies each candidate against the original transaction
and keeps the smaller frame. **Back up first:** the first conversion
prevents older builds from opening the store, even for backup. Check
`{"op":"compaction"}` for bytes saved. Separately, graceful shutdown
can reclaim free pages in small catalogs; `--no-trim` skips that work.
See [compatibility and accounting](docs/operator.md#compact-transaction-frames).

For versioned records with small edits, combine `--compact-frames` with
`--frame-packing temporal`. A new put may use its immediately preceding
put in the same range as a dictionary. There are no reference chains.
`--frame-packing independent` compresses each transaction separately.
**Back up before enabling packing:** the first winning packed frame changes
the format. Compare [storage, repair and extra reads](docs/packing-benchmark.md)
under an explicit budget.

`--frame-packing planned` selects the smallest legal combination of
independent versions and references in each new range. `adaptive`
also considers recent main-branch point reads, retaining at least
7/8 of the maximum frame-byte saving. It can cost more if demand
changes after sealing. Compare the [five policies under concurrent growth](docs/demand-benchmark.md).

## Move sealed history to another filesystem

After verifying a backup, `serve --tier-dir DIR` moves already sealed
main ranges to an existing directory. Combine with `--partition-rows`
to seal new ranges too. This is **movement, not replication**. After
the first move, keep both the store and that directory. Use `--tier-dir`
to reopen the store, including for offline reads and backup. A portable
backup restores without the directory.

Read the [setup and recovery guide](docs/operator.md#external-history-tier)
first. The [placement comparison](docs/partition-benchmark.md#external-placement)
counts both locations and the bytes actually read for historical points.

For isolated historical reads, `serve --tier-dir DIR --tier-read frame`
builds a compact catalog index so a lookup can verify its original
transaction and any required anchor without fetching the entire range.
The default is `whole`. **Back
up first:** the first proof changes the catalog format. See the
[read policy](docs/operator.md#verified-frame-reads) and
[frame benchmark](docs/frame-benchmark.md).

For repeated lookups without a durable index, use
`serve --tier-dir DIR --tier-read auto`. The first miss verifies the
whole object. Subsequent hits fetch and verify the selected transaction
using a bounded in-memory directory of offsets and hashes, not a cached
answer. It forgets that directory on restart. See [when to use auto](docs/operator.md#automatic-tier-reads)
and [measured costs](docs/verification.md#automatic-tier-reads--2026-12-15).

For version-packed history, add `--share-proofs` to `--tier-read frame`
or `auto` to check one range directory instead of two for a dependent
point. Both frames are still read and verified. Compare the
[paired measurements](docs/proof-benchmark.md) and inspect
`{"op":"tier_proofs"}` for separate proof and frame counts.

## Protect and repair external history

With `--tier-dir DIR --mirror-dir SECOND`, the server maintains a
verified second copy of external ranges. A missing or damaged file
can be reconstructed only from a copy that matches the catalog.
`repair-tier` does this offline, including when a lost endpoint
prevents startup. This protects neither the catalog nor recent
writes. Keep independent backups. See [the recovery procedure](docs/operator.md#protect-and-repair-external-ranges).

For continued reads after a storage loss, `serve --tier-pool DIR`
is an alternative to a single tier or a mirror. It places three
verified copies of each range across eight slots. Each copy goes to
a different pair of slots. `repair-pool --member N` rebuilds only that
slot's assigned objects. This costs three copies and does not replicate
the catalog or new writes. Read the [pool setup](docs/pool.md)
and [placement comparison](docs/pool-benchmark.md) before using it.
For selective repairs, [balanced donors](docs/pool.md#balancing-donor-reads)
can spread reads across the same verified helpers. Measure both policies
and both frame layouts with [bench-layout](docs/layout-benchmark.md).

For lower retained bytes, `serve --tier-code DIR` uses four half-size
pieces per sealed range. Any two intact assigned pieces reconstruct
the original. Reads need two sources; small files can use more disk
space than three full copies. `repair-code` can rebuild a lost group
while a second group is unavailable. See [setup and recovery](docs/coded-tier.md)
and the [matched comparison](docs/code-benchmark.md).

On a new coded tier, `--code-placement balanced` distributes shard
bytes across eight slot patterns. `cycle` balances counts, which can
concentrate periodic large ranges. `online` and `window` use all
sixteen patterns. The latter can look ahead up to eight more **already
sealed** ranges without waiting. The default remains `digest`. **Back up first:**
the first mapped transfer commits the policy and changes the catalog
format. See [operator guidance](docs/coded-tier.md#choosing-a-placement)
and [the backlog and repair comparison](docs/window-benchmark.md).

`serve --tier-code DIR --code-scrub-ms 1000` opts into automatic
verification and repair, one coded range per maintenance turn.
With a whole group offline the server can rebuild another group's
missing files while serving. It won't mark the sweep complete until
the missing group is explicitly returned and checked. See
[live repair](docs/coded-tier.md#automatic-scrubbing) and
[the mixed-workload test](docs/scrub-benchmark.md).

For a **new** coded tier with a sealed backlog, `--code-extent-ranges 32`
can put many ranges in the same immutable file without enlarging
point reads. It changes the catalog and can make one damaged piece
much more expensive to repair. `--code-scrub-batch` and
`--code-scrub-lanes` also work with existing coded tiers. On a
filesystem that supports copy-on-write clones, opt into
[`--reflink-repair`](docs/coded-tier.md#copy-on-write-repair) to
rewrite only damaged pieces of a grouped file. The operator still
verifies the entire replacement.
See [configuration and compatibility](docs/coded-tier.md#grouped-extents)
and the [matched file and worker benchmark](docs/extent-benchmark.md).

The [experimental failure-domain benchmark](docs/domain-benchmark.md)
builds and verifies 4/2, 5/3 and 6/4 media on the same generated
history. The separate `qoredb-domains` operator requires the
`domain-trial` feature. [`bench-renew` and `verify-renew`](docs/domain-benchmark.md#bounded-recovery)
compare interrupted repairs with and without a catalog-bound directory.
[`bench-flow` and `verify-flow`](docs/domain-benchmark.md#target-local-verification)
measure the bytes crossing a verification socket when a worker hashes
the target files instead of sending them. [`bench-cells` and
`verify-cells`](docs/cell-benchmark.md) exercise automatic device
recovery, including priority scheduling, concurrent writes and
interrupted repairs. [`bench-containers` and
`verify-containers`](docs/cell-benchmark.md#packed-containers) compare
striped and contiguous reads from the same packed history, check
recovery and estimate the bandwidth needed for cold queries and site
loss. These experiments leave the default store format unchanged.

## Try the database

From the project environment, using a fresh directory:

```sh
cargo build --locked --release -p qoredb-cli --bin qoredb -p qoredb-goals --bin qoredb-goals
work=$(mktemp -d)
db=target/release/qoredb
"$db" init "$work/orders"
"$db" ingest "$work/orders" examples/events.ndjson
"$db" index "$work/orders"
"$db" search "$work/orders" confirmed
"$db" search "$work/orders" confirmed --selector all --pretty
"$db" search "$work/orders" confirmed --selector event-time:25 --pretty
```

The first search returns no hits. The current value of `order/42` is
empty. The other two find the original confirmation: it is retained in
history and was effective at time 25. Try `--at 2` to change what the
database knew, independently of event time. `index` works on existing
stores and keeps up with subsequent writes. See the
[operator commands](docs/operator.md#text-index-and-full-text-search).

## What was true, and what changed?

```sh
"$db" range "$work/orders" --prefix order/ --selector event-time:25
"$db" range "$work/orders" --prefix order/ --changes event-time:10:31
"$db" range "$work/orders" --prefix order/ --changes recorded:1:4
"$db" range "$work/orders" --prefix order/ --contains confirmed
```

At time 25, order 42 was **confirmed**. Its scheduling event arrived
second but took effect first. The two change queries show the same three
versions of that order in different orders, including its deletion.
The last command finds nothing: a filter on current values cannot bring
back the old confirmation. See [pagination and filters](docs/operator.md#enhanced-range-reads).

## Prevent a stale cancellation

Using the same store, let shipping and cancellation both read the same
snapshot. Only shipping should succeed:

```sh
"$db" pin "$work/orders" > "$work/base.json"
"$db" transact "$work/orders" examples/dispatch.json --cut "$work/base.json"
"$db" transact "$work/orders" examples/cancel.json --cut "$work/base.json" || test "$?" = 3
"$db" outcome "$work/orders" cancel-order-43
"$db" feed "$work/orders" --after 4 --envelope
"$db" point "$work/orders" refund/43
```

The feed now contains **one** additional transaction: the order and
its shipment were written together. The cancellation reported a conflict
(exit 3) and wrote no refund. Repeating either request at the original
cut returns the same outcome. See [guard conditions](docs/operator.md#guarded-transactions-and-outcomes)
and the [interactive Rust API](docs/architecture.md#d013--guarded-transactions-on-the-ordinary-store).

## Try the other outcome on a branch

Fork the position **before** dispatch, then submit that same cancellation
on the fork:

```sh
"$db" fork "$work/orders" returns --cut "$work/base.json"
"$db" pin "$work/orders" --branch returns > "$work/returns.json"
"$db" transact "$work/orders" examples/cancel.json --branch returns --cut "$work/returns.json"
"$db" point "$work/orders" order/43 --branch returns
"$db" point "$work/orders" order/43
"$db" range "$work/orders" --branch returns --changes recorded:5:6
"$db" range "$work/orders" --changes recorded:5:6
"$db" search "$work/orders" refund --branch returns --pretty
"$db" branches "$work/orders" --pretty
```

`returns` shows **cancelled** and a refund. `main` still shows **shipped**
and no refund. Both histories have a position 5, but those transactions
have different origins. The fork shares positions 1–4 without copying
their payloads. [Branch commands and limits](docs/operator.md#named-branches)

## Resume a consumer

Start after position 4 to receive the order and shipment together. This
shell example uses `jq` to extract the acknowledgement token.

```sh
"$db" subscribe "$work/orders" warehouse --after 4
"$db" poll "$work/orders" warehouse --rows 1 > "$work/delivery.json"
"$db" poll "$work/orders" warehouse --pretty
"$db" ack "$work/orders" warehouse "$(jq -r .token "$work/delivery.json")"
"$db" subscription "$work/orders" warehouse
```

The second poll redelivers the same transaction and token. After the ACK,
`lag` is zero. In an application, make the downstream change durable
**before** acknowledging and handle duplicates. Run the [live Rust
example](crates/engine/examples/subscription.rs) with
`cargo run --locked -p qoredb --example subscription`. See
[consumer recovery and backpressure](docs/operator.md#durable-subscriptions).

## Check a build

```sh
goals=target/release/qoredb-goals
"$goals" check-store --bin "$db" --work "$work/check" --history "$work/progress"
"$goals" progress --history "$work/progress"
"$goals" bench-server --bin "$db" --work "$work/bench" \
    --clients 4 --operations 64 --payload-bytes 1024
"$goals" bench-maintenance --bin "$db" --work "$work/index-cost"
"$goals" bench-partition --bin "$db" --work "$work/range-cost"
"$goals" bench-frames --bin "$db" --work "$work/frame-cost"
"$goals" bench-cache --bin "$db" --work "$work/cache-cost"
"$goals" bench-repair --bin "$db" --work "$work/repair-cost"
"$goals" bench-pool --bin "$db" --work "$work/pool-cost"
"$goals" bench-layout --bin "$db" --work "$work/layout-cost"
"$goals" bench-code --bin "$db" --work "$work/code-cost"
"$goals" bench-pack --bin "$db" --work "$work/pack-cost" --budget examples/pack-budget.json
"$goals" bench-demand --bin "$db" --work "$work/demand-cost" --trace examples/demand-trace.json
"$goals" bench-proof --bin "$db" --work "$work/proof-cost" --profile drift --budget examples/point-heavy.json
"$goals" bench-placement --bin "$db" --work "$work/slot-cost" --sizes examples/placement-sizes.json
"$goals" bench-window --bin "$db" --work "$work/window-cost" --sizes examples/placement-sizes.json --seed-package "$work/slot-cost/package"
```

This runs the actual operator binary against a **separate, fresh** store,
checks its answers against independent replay and exercises a restored
copy. Keep the same [history directory](docs/goal-framework.md#persistent-local-dashboard-progress)
and choose a fresh `--work` for each build. The dashboard shows what
changed per goal, including failures and untested capabilities. Add
`--against "$work/check/report.json"` to compare with a specific run.
[Use a custom workload](docs/goal-framework.md#local-store-regression-check-store)
or edit [the default inputs](examples/check-store.json). This is a local
regression check, not a benchmark of production capacity.

The separate [service benchmark](docs/server-benchmark.md) compares
the same concurrent clients with and without serializing reads behind
writes. It verifies the acknowledged history after a process kill and
reports operation latencies, useful throughput, recovery and store bytes.
To compare another build, repeat with a fresh `--work` and
`--against "$work/bench/report.json"`.

## Catch performance regressions

```sh
"$goals" check-performance --control "$db" --bin "$db" \
    --work "$work/paired" --plan examples/performance.json
```

This compares widths 1 and 8 on the **same build**. To compare builds,
pass an earlier `qoredb` path to `--control`; set both widths equal in
the plan to isolate the code change. The runner alternates which side
goes first, checks each workload separately, and returns a nonzero
status on a gated regression or missing evidence. See [the plan and
report format](docs/performance.md) and [local measurements](docs/verification.md#grouped-commits-and-performance-checks--2026-12-15).

## Architecture and research

Start with the [campaign](docs/campaign.md) for the current decision and
the [whole-system comparison](docs/research/architecture-frontier.md) for
the competing designs, recent work and missing evidence. The
[scale model](docs/scale-model.md) separates costs that grow
with history from work needed on each commit or read.

**Run the [integrated local reference](docs/reference.md)** to exercise
one history through transactions, private forks, temporal reads, ranked
search, replay, automatic maintenance, process loss, replacement and
verified restore. [Domain 026](docs/research/domain-026.md) compares
native service with two replaceable projection paths on that history.
[Capacity 027](docs/research/capacity-027.md) measures arrival-to-ACK
latency, repair and audit debt at increasing load, then changes two
publication barriers on the same inputs. Its [fleet model](docs/research/capacity-economics.md)
prices the separate 2, 10 and 50 PB planning cases.
[Span 028](docs/research/span-028.md) compares a conditional log
and a recoverable prebuilt serving index under the same bounded
order. [Frontier 029](docs/research/frontier-029.md) joins that
decision budget to search, retention and repair at 2, 10 and 50 PB.
Use the [frontier calculator](docs/research/frontier-space.md) to
test prices before implementing another design. These are generated
studies, not a multi-PB qualification.

<details>
<summary>Earlier experiments and what they tested</summary>

The [missing-owner study](docs/research/publication-002.md) tests what
must survive for a domain to keep publishing after a writer disappears.
The [renewal study](docs/research/renewal-003.md) distinguishes pinning
history from holding a particular physical copy open.
The [dependent-read study](docs/research/dependency-004.md) bounds what
prediction can save compared with batching and server-side execution.
The [locality study](docs/research/locality-005.md) tests when faster
range checks justify the extra writes and recovery work.
The [reconstruction study](docs/research/basis-006.md) uses reopened histories
and the framework's [design search](docs/research/distinctions.md) to find
which records can distinguish the original transaction order after a loss.
The opt-in [handoff prototype](docs/research/handoff-007.md) tests the
decision paths in three real processes during writes, movement and restart.
The [branches prototype](docs/research/branches-008.md) adds writable forks,
temporal reads, paginated ranked search and branch-scoped replay on that path.
The [quorum prototype](docs/research/quorum-009.md) tests recovery and
continued service after permanent loss of one local voting or payload copy.
The [online replacement experiment](docs/research/live-010.md) keeps
the surviving pair serving during catch-up, then briefly pauses for
the replacement to join the voting group.
The [protection experiment](docs/research/protection-011.md) measures
how much work is accepted, refused and copied when client demand
arrives independently of recovery.
The [interactive transaction prototype](docs/research/interactive-012.md)
checks dynamic reads, empty ranges and branch-scoped uniqueness and
preserves both successful and aborted outcomes through replacement.
The [serving publication experiment](docs/research/serving-013.md)
shares a physical commit across decisions while preserving the
individual versions, historical queries and writable fork points.
The [closure experiment](docs/research/closure-014.md) tests whether
the next vote can persist the previous decision certificate without
losing an acknowledged result when all voters restart.
The [architecture pivot](docs/research/origin-015.md) compares
independent lanes, deterministic replay and preinstalled histories.
Its [release-space tool](docs/research/release-space.md) bounds how
far an order can advance under correlated failures.
The [ready-root experiment](docs/research/roots-016.md) checks those
assumptions against synced data and index files, including incomplete
indexes, lost owners and a second crash during takeover.
The [mixed-service experiment](docs/research/mix-017.md) separates
useful ingest, independent transaction demand and whole-zone repair.
Its [envelope tool](docs/research/envelope.md) computes the service
time and queue capacity a workload can afford.
The [zone-repair experiment](docs/research/repair-018.md) compares
replication and coded history during a live rebuild. Its
[repair-space tool](docs/research/repair-space.md) checks which
surviving packets can reconstruct lost storage and which data remains
readable if another helper goes offline.
The [topology experiment](docs/research/topology-019.md) checks
eight-site repair and independently compressed pages. Its
[read-space solver](docs/research/read-space.md) tests the separate
cost of retrieving a single missing historical page.
The [private-prefix study](docs/research/prefix-020.md) tests when
dependent updates can share durable publication. Its
[prefix-space solver](docs/research/prefix-space.md) distinguishes
known inputs from choices that require an earlier client reply.
The [ingress study](docs/research/ingress-021.md) separates late
bytes from already verified objects. Its [gate-space solver](docs/research/gate-space.md)
finds unsafe release paths and computes the propagation budget.
The [protected edit study](docs/research/splice-022.md) tests moving
an entire suffix with a one-byte edit. Its [splice-space and field-space
solvers](docs/research/splice-space.md) price interval proofs and bound
how many late updates one earlier layout can cover.
The [historical page study](docs/research/edge-023.md) tests whether
one protected record can serve a shifted window. Its [edge-space
solver](docs/research/edge-space.md) finds the smallest compatible
grouping and reports what each group must store.
The [temporal routing study](docs/research/select-024.md) and
[overlapping history study](docs/research/weave-025.md) separate
choosing the record, resolving its winner and updating the index.

</details>

| Workstream | Code | Read first |
|---|---|---|
| Database and operator tools | `crates/engine`, `crates/cli` | [Architecture](docs/architecture.md), [operator commands](docs/operator.md), [resumable import](docs/import.md) |
| Integrated reference and joint history exercise | `crates/reference` | [Use the reference](docs/reference.md), [results](docs/research/domain-026.md) |
| Goal optimisation and reusable research loop | `crates/goals` | [Goal framework](docs/goal-framework.md), [exact holdout verifier](docs/replay-verifier.md), [retrieval pilot](docs/retrieval-pilot.md) |
| Product ML for physical storage | `crates/storage-ml` | [Storage policy](docs/storage-policy.md) |

Measured development evidence: [R01 crash recovery](docs/studies/recovery-001.md),
[P02 import, mixed service and retrieval](docs/studies/pilot-002.md), and
[A03 audit-lane comparison](docs/studies/audit-003.md).
The later trials trace [durable-write tails and audit debt](docs/studies/audit-004.md)
and [repeat the retrieval comparison](docs/studies/retrieval-004.md).
The [traced write diagnostic](docs/studies/write-005.md) adds an audit-off
control. The [import rehearsal](docs/import-rehearsal.md) follows a bounded
source through verified restore, and the [typed reasoning trial](docs/studies/reasoning-006.md)
compares a single pass with draft and review under the same generation cap.
The [sync-load comparison](docs/studies/sync-load-006.md) varies competing
writes. The [operational](docs/studies/operational-007.md) and
[coupled scheduling](docs/studies/coupled-008.md) studies calibrate against
executable outcomes and leave their holdouts sealed.

Product decisions preserve the [nine goals](docs/contract.md) and
[approved query meaning](docs/query-semantics.md). The goal framework can improve
how we search for, evaluate and remember solutions. It does not run inside the
database or confer authority to change data. The product's Burn policy handles
a different problem: bounded physical choices, with safety enforced by the engine.
The [model architecture review](docs/research/model-architectures.md) maps
sequence models, test-time memory, and recursive reasoning to these separate roles.

## Development

After completing a todo list with repository edits, follow the
[Jujutsu handoff](AGENTS.md#jujutsu-handoff).

```sh
direnv reload
ulimit -c 0
cargo test --workspace --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
```

Use fresh disposable directories for exercises. Do not use a prototype's data
directory or point a generated workload at real data. Read the
[multi-PB qualification profile](docs/baseline-multipb.md) and
[observed verification scope](docs/verification.md) before interpreting a result.

Run a small event-store lifecycle:

```sh
fixture=$(mktemp -d /tmp/opencode/qoredb-example.XXXXXX)
cargo run -p qoredb-cli --locked -- source-check examples/events.ndjson --max-bytes 65536
cargo run -p qoredb-cli --locked -- init "$fixture/store"
cargo run -p qoredb-cli --locked -- ingest "$fixture/store" examples/events.ndjson
cargo run -p qoredb-cli --locked -- point "$fixture/store" order/42 --selector event-time:25
cargo run -p qoredb-cli --locked -- audit "$fixture/store"
cargo run -p qoredb-cli --locked -- backup "$fixture/store" "$fixture/backup"
cargo run -p qoredb-cli --locked -- verify "$fixture/backup"
```
