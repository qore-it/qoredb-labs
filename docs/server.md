# Concurrent local service

`qoredb serve` opens one **existing** ordinary store once. Writers from
different applications may submit work concurrently. One owner orders
publication. Independent readers pin recorded positions and use the
same underlying database while a write is in progress. There is no
second copy of the business history or asynchronous delivery of ACKs.

Use a **trusted single-user Linux environment**. This is not a network
listener, a tenant access-control layer or a replicated service. Every
permitted client can read all retained data, submit writes, acknowledge
subscriptions and stop the service. Run unrelated trust domains under
different OS users with separate directories and stores.

## Start, query and stop

```sh
work=$(mktemp -d)
db=target/release/qoredb
"$db" init "$work/db"
"$db" ingest "$work/db" examples/events.ndjson
"$db" index "$work/db"
"$db" serve "$work/db" --socket "$work/db.sock" --max-clients 16
```

The server stays in the foreground. Its one flushed stdout line has
`ready: true`, `v: 1`, the socket path, the store ID, `max_clients`,
`idle_ms`, `group_size`, `maintenance` settings, nullable `partition`
settings, nullable `tier`, `tier_read`, `tier_cache_bytes` and `mirror`
settings, `frame_packing` mode, nullable `code_placement` and the `tier_pool`, `tier_code`, `share_proofs`, `serial`, `compact_frames` and
`trim_on_close` flags. Storage directory paths are
not returned. Use the socket path from a second terminal:

```sh
socket=/path/from/readiness/db.sock
db=target/release/qoredb
printf '%s\n' '{"op":"pin","branch":"main"}' | "$db" request --socket "$socket"
printf '%s\n' '{"op":"info"}' | "$db" request --socket "$socket" --pretty
"$db" stop --socket "$socket"
```

`request` opens a connection, checks the store identity, sends one
operation and prints only its result. A durable transaction conflict
is a result with `status: "conflict"`; it is not a transport error.
Use `outcome` rather than inferring a write's fate from its connection.
`stop` confirms the shutdown **request**. Wait for server exit before
offline backup, restore, import, recovery or direct `index` commands.
The default [catalog trim](operator.md#reclaim-catalog-space-on-close)
can add work after the last request. Call `service.without_catalog_trim()`
before `run` to skip it.

The socket parent must be a real private directory owned by the effective
user. The server creates a mode-0600 socket. Both endpoints check the
peer's effective user ID. Keep the path short (at most 107 bytes for
the absolute pathname). Existing paths are never unlinked on startup.
Normal exit removes only the socket the server bound. After a crash use
a new socket name. `serve` refuses automatic full repair. If required,
run `qoredb recover ROOT` explicitly with the service stopped.

## Application sessions

For an interactive terminal or a program that can drive a subprocess,
use [`qoredb session`](session.md). Each process keeps one connection,
unlike `qoredb request`. The session accepts inner operation objects and
returns a flushed v1 reply per line. This changes no socket framing.

Use `qoredb::service::Client` from the `qoredb` engine crate. Each
connection runs requests in order. Give parallel callers separate
connections. See [the runnable client](../crates/engine/examples/client.rs).

```rust
let mut client = qoredb::service::Client::connect(&socket)?;
let base = client.pin("main", None)?;
let query = qoredb::RangeQuery {
    prefix: Some("order/".into()),
    selector: qoredb::RangeSelector::One(qoredb::Selector::EventTime(25)),
    ..Default::default()
};
let mut cursor = None;
loop {
    let page = client.range(&base, &query, cursor.as_deref(), Default::default())?;
    for row in page.items { println!("{} {:?}", row.origin, row.version); }
    cursor = page.next;
    if cursor.is_none() { break; }
}
```

A `BranchCut` binds store, branch identity and recorded position.
Use the same cut for every page, even on another connection. A newer
pin is a different view. Filters and effective times follow the
[ordinary range rules](operator.md#enhanced-range-reads).

`begin_transaction(id)` creates one detached main transaction on
the server. Read points, filtered ranges and ranked search results,
then stage writes. Point and range guards protect absent keys and empty
pages. Ranked reads guard the entire head. No database lock is held
between calls. A failed transaction read or staging operation discards
the server-side transaction. An explicit abort, dropping the interactive
client handle or losing the connection before submission publishes nothing.

`commit()` submits directly. Alternatively `prepare()` ends the session
and returns a `PreparedTransaction` containing the exact base, server
tracked conditions, ID and mutations. It is **not** a durable decision
or a reservation. Retain these bytes securely before calling
`prepared.commit(&mut client)` when retry across process loss matters.
Named branches use `branch_transact` with explicit conditions rather
than a main interactive session.

No operation is automatically retried. A `LostReply` invalidates the
connection. Reconnect to the same store with `client.reconnect(&socket)`,
look up the request ID and retry only the **identical** intent. Even a
missing outcome is not a fence against an already running request.
A retained conflict or read-only result is final for its ID. A new
decision needs a new ID. Subscribers must make effects durable before
ACK; a delivery can be repeated.

## Moving older main frames

`Server::bind`, `bind_grouped` and `bind_managed` can open a partitioned
store but never initiate a move. To opt in after backing up:

```rust
use qoredb::service::{MaintenanceOptions, PartitionOptions, Server, ServerOptions};
let service = Server::bind_partitioned(
    store, socket, ServerOptions::default(), 8,
    MaintenanceOptions::default(),
    PartitionOptions { rows: 64, hot_rows: 128, interval_ms: 25 },
)?;
service.run()?;
```

`client.partitions()?.info` and offline `store.partitions()?` give
durable `PartitionInfo`. The client also receives process-local work
counters. The wire result flattens `info` into the top level. A pin
identifies a logical cut, never a range, file offset or table. A
continuation can cross a move without renegotiating the pin.

Local sealing, external transfers and index work share **one** worker
and publication owner. Their delays are independent. The earliest due job runs first, with
event-time and text work alternating on the index schedule. Idle
workers park without a read snapshot. A main commit can wake the
worker even when no one is searching. Neither placement nor indexing
counts towards `commit_stats`. See [bounds and compatibility](operator.md#online-range-partitioning).

To enable [compact sealing](operator.md#compact-transaction-frames),
call `service.with_compact_sealing()?.run()?` on a partition-enabled
server instead of `service.run()?`. `client.compaction()?` returns
`CompactionStatus`; `store.compact_layout()?` checks only the durable
format. The first converted frame is incompatible with older readers.

For [version packing](operator.md#version-packing) call
`service.with_compact_sealing()?.with_frame_packing(FramePacking::Temporal)?.run()?`
on a partition-enabled server. `FramePacking` is in `qoredb::service`;
`Independent` never adds a predecessor dependency. The default is
`Off`. `client.packing()?` returns `PackingStatus`, and
`store.packed_layout()?` checks only the durable marker.
`FramePacking::Planned` and `FramePacking::Adaptive` select the
[range planners](operator.md#choosing-references). `client.packing_plan()?`
returns `PackingPlanStatus`. Only `Adaptive` collects recent point
positions, and only for this server bind.

## External placement from Rust

Bind the directory explicitly. Reads do not infer a host path from
store bytes. `Store::open_without_full_repair_bound` uses the same
repair policy as the ordinary open. `open_bound`, `open_observed_bound`
and `try_open_without_full_repair_bound` accept the same final argument.

```rust
use qoredb::{Store, StoreOptions};
use qoredb::service::{MaintenanceOptions, PartitionOptions, Server, ServerOptions, TierOptions};
let db = Store::open_without_full_repair_bound(root, StoreOptions::default(), Some(tier_dir))?;
let service = Server::bind_with_tier(
    db, socket, ServerOptions::default(), 8,
    MaintenanceOptions::default(), Some(PartitionOptions::default()),
    TierOptions { interval_ms: 25, paused: false },
)?;
service.run()?;
```

Supply `None` instead of `Some(PartitionOptions::default())` to move
only ranges already sealed. `store.tier()?` and `client.tier()?.info`
report durable coverage. The client also sees process counters.
See the [operator safety requirements](operator.md#external-history-tier)
and [route protocol](architecture.md#d021--publish-an-external-range-before-switching-its-route).

To opt into [verified frame reads](operator.md#verified-frame-reads),
apply `let db = db.with_tier_reads(qoredb::TierReadMode::Frame)?;`
to the bound handle before `Server::bind_with_tier`. `TierOptions`
still controls the interval and pause. `store.frame_index()?` and
`client.tier_reads()?.info` give durable `FrameIndexInfo`. The client
also sees build costs and separate frame and whole read counters.
The `tier` operation retains its original totals across both read paths.

For [automatic tier reads](operator.md#automatic-tier-reads), use
`let db = db.with_tier_cache(1_048_576)?;` instead, or select
`db.with_tier_reads(qoredb::TierReadMode::Auto)?` for the default.
`qoredb::DEFAULT_TIER_CACHE_BYTES` and `qoredb::MAX_TIER_CACHE_BYTES`
give the default and maximum. The minimum is one byte. The embedded
`store.tier_cache()?` and remote `client.tier_cache()?` return
`qoredb::TierCacheStatus`. Binding the server starts a fresh cache even
if the embedded handle was already warm. It is shared by the reader
and writer, not by other stores or processes.

To [share a directory within one lookup](operator.md#share-a-proof-within-a-lookup),
call `let db = db.with_shared_proofs()?;` **after** selecting frame or
auto mode. `store.tier_proofs()?` returns `qoredb::TierProofStatus`
for the open tier. `client.tier_proofs()?` starts from the service's
bind baseline. The default whole-object mode refuses this option.

For [background protection](operator.md#protect-and-repair-external-ranges)
apply `let db = db.with_tier_mirror(mirror_dir, qoredb::MirrorOptions::default())?;`
before binding. `client.tier_mirror()?` returns `TierMirrorStatus`;
the `work` fields of `RepairStats` are flattened on the wire. With
the service stopped, `Store::repair_tier(root, options, tier_dir,
mirror_dir, after, ranges)?` returns `TierRepairReport`. This is an
exclusive operation, not a second serving handle.

For [rotated triples](pool.md), `Store::open_pool`,
`Store::open_without_full_repair_pool`, `Store::try_open_without_full_repair_pool`
and `Store::open_observed_pool` take a final `pool: &Path` instead
of a nullable single-directory binding. Use `Server::bind_with_tier`
with these handles; set `TierOptions.paused` on degraded startup.
`store.tier_pool()?` and `client.tier_pool()?` return `TierPoolStatus`.
`Store::repair_pool(root, options, pool, request)?` takes
`qoredb::PoolRepairOptions` and returns a `PoolRepairReport` with
eight `PoolMemberWork` rows. `qoredb::backup::backup_pool` produces
a portable package.
`Store::repair_pool_balanced(root, options, pool, request, loads)?`
requires a member and `[u64; 8]` of prior reads. The returned
`BalancedRepairReport` has `page` and `donor_load`. Pass the updated
loads and `page.next` to the next [member repair](pool.md#balancing-donor-reads).

For [four-group coding](coded-tier.md) use `Store::open_code`,
`Store::open_without_full_repair_code`, `Store::try_open_without_full_repair_code`
or `Store::open_observed_code` with the same argument shapes as the
pool methods. `store.tier_code()?` and `client.tier_code()?` return
`TierCodeStatus`. `Store::repair_code(root, options, code, request)?`
uses `CodeRepairOptions { after, ranges, group, withhold, source_dir }`
and returns `CodeRepairReport`. `qoredb::backup::backup_code` produces
a portable package without a code-specific restore step.

For [coded placement](coded-tier.md#choosing-a-placement), call
`let db = db.with_code_placement(qoredb::CodePlacement::Balanced)?;`
on a coded store before binding. `Digest` and `Cycle` are the other
choices. On reopen no builder is needed: the mapped prefix persists.
`store.code_placement()?` and `client.code_placement()?` return
`CodePlacementStatus`. The assignment counters survive service
restarts and are independent of the per-bind `tier_code` counters.

## Automatic index maintenance

Use `--maintenance auto` for demand-driven text indexing or `--maintenance
eager` to start without search traffic. The [operator guide](operator.md#automatic-online-maintenance)
defines the trigger and bounds. Both modes resume existing verified
prefixes, including missing or partial event-time coverage. Neither
rebuilds a damaged index or deletes anything. `off` leaves an existing
index in place. A complete index is always maintained by main writes.

```rust
use qoredb::service::{MaintenanceMode, MaintenanceOptions, Server, ServerOptions};
let policy = MaintenanceOptions {
    mode: MaintenanceMode::Auto,
    rows: 4,
    interval_ms: 25,
};
let service = Server::bind_managed(store, socket, ServerOptions::default(), 8, policy)?;
service.run()?;
```

Read `client.maintenance()?` on a separate connection. `text` and `time`
are durable coverage at the reported `head`. A partial text index can
serve an older cut but never substitutes its prefix for a newer cut.
The service uses one extra worker, waits between batches without
holding a snapshot and wakes on shutdown. Shutdown can finish a batch
already being installed. A maintenance error stops the server; inspect
the error and audit the store before resuming. A trigger not yet
published is process-local. A durable partial prefix resumes without
requiring three more searches.

## Sharing a durable commit

To share the cost of publishing independent main writes, start the
service with `--group-size 8`. The default is `1`, the original direct
writer. The maximum is eight **requests**, not eight mutations:

```sh
"$db" serve "$work/db" --socket "$work/db.sock" --group-size 8
```

When a writer becomes available it takes the next ordinary `commit`
and other queued requests up to the configured width. If space
remains, it checks the queue after staging those positions, admitting
ready followers until the queue is empty or the same width is reached.
It never sleeps or spins to fill a group.
One client sending sequential requests will see no sharing.
Guarded decisions, forks, branch writes and subscriber checkpoints
keep their existing publication paths. `--serial` controls whether
reads take the writer lock, independently of group size.

Each request keeps its original ID, receipt, transaction frame and feed
position. Even two writes to the same key are ordered individually.
New readers may observe the head jump by several positions; every
intermediate pin remains readable. No member gets an ACK until the
shared commit is durable. A duplicate ID or invalid operation can
prevent grouping. Only after a known refusal or confirmed rollback
can the server process those requests separately in order. It does
not retry an uncertain publication.

The publisher takes its receipt base from the validation snapshot.
Followers check their IDs against the in-progress request table,
including the staged prefix. A late refusal rolls back the entire
group before ordered isolation. It advances indexes and counters per position but
writes the final store header once per physical transaction. This does
not remove a durability barrier or change the grouping limit.

```sh
printf '%s\n' '{"op":"commit_stats"}' | "$db" request --socket "$socket"
```

`Client::commit_stats()` returns the same process-local counters.
`requests` counts completed ordinary submissions; `positions` excludes
`replays`, `rejected` and `failed` calls. `durable_commits` counts
successful physical publications, **not** system calls. `shared_commits`
and `shared_positions` count the publications with multiple members
and the logical transactions inside them. `largest_group` is the
observed maximum, `group_size` the configured bound and `isolated_batches`
the number of groups split after a known refusal. A failed call can
have an unknown outcome; these counters never resolve an uncertain
ACK. They reset on restart and are not part of the retained history.

Embedding applications can use `Server::bind_grouped(store, path,
options, width)` instead of `Server::bind`. The publication channel
holds up to `width` requests, plus the active group. A full channel
blocks senders in their existing connection workers. The connection
limit still bounds all in-flight requests. Account for one additional
publisher thread, request memory, staging and possible queue delay.

## Protocol v1

One unsigned big-endian 32-bit byte count, then that many bytes of UTF-8
JSON, in each direction. No greeting or multiplexing. The Rust client
checks `info` when connecting. A request and two possible replies:

```json
{"v":1,"request":{"op":"outcome","id":"example/claim"}}
{"v":1,"result":null}
{"v":1,"error":{"code":"invalid","message":"invalid request: ..."}}
```

`qoredb request` takes only the inner operation object. The complete
[request schema](../crates/engine/src/service/protocol.rs) uses the
ordinary mutation, condition and version formats. IDs in cuts are
16-byte arrays. Omitted `at` selects the head. A missing point is JSON
`null`, while a deleted version includes its own operation.

| `op` | Other fields | Result |
|---|---|---|
| `info`, `pin` | none; `branch`, optional `at` | Store info; branch cut |
| `commit_stats` | none | Ordinary main commit counters since startup |
| `maintenance` | none | Policy, durable text/time coverage, pending flags and work counters |
| `partitions` | none | Durable frame coverage, movement policy, backlog flag and work counters |
| `compaction` | none | Sealed prefix, compact policy and layout, per-bind frame and byte counts |
| `packing` | none | Active mode, packed layout, installed winners, anchor and byte charges |
| `packing_plan` | none | Recent point window, candidate and selected links, size bound and demand penalties |
| `tier` | none | External coverage, policy, bytes read, transfer counts and timing |
| `tier_reads` | none | Frame proof coverage, mode, backfill work and read bytes by path |
| `tier_proofs` | none | Verified catalog/cache lookups, stored frame and anchor bytes, within-lookup reuse |
| `tier_cache` | none | Transient verification records, limits, hit/miss and replacement counters |
| `tier_mirror` | none | External protection options, checked prefix, repair counts, bytes and time |
| `tier_pool` | none | Bound slot mask, replica preparation, read attempts and rejected bytes |
| `tier_code` | none | Coded binding, per-slot reads, pair attempts, rejections and shard placement |
| `code_placement` | none | Effective coded policy, assigned bytes and busiest direct repair link |
| `commit`, `transact` | `request`; `base` (main `Cut`) and `request` | Receipt; guarded decision |
| `outcome`, `branch_outcome` | `id`; `branch` and `id` | Recorded decision or null |
| `fork`, `branches`, `branch_transact` | `name`, `base`; `rows`, optional `after`; `base`, `request` | Fork metadata; listing; branch decision |
| `point` | `cut`, `entity`, `selector` | Origin-labelled version or null |
| `history`, `feed`, `audit` | `cut`, `after`, optional `limits`; `history` also takes `entity` | Branch page or audit |
| `range` | `cut`, optional `query`, `cursor`, `limits` | Labelled temporal page |
| `search` | `cut`, `text`, optional `options` | Ranked hits with origins |
| `subscribe`, `subscription` | `name`, `after`; `name` | Main consumer status |
| `poll`, `ack` | `name`, optional `limits`, `wait_ms`; `name`, `token` | Delivery; consumer status |
| `begin` | `id` | Main `Cut` |
| `tx_point`, `tx_range`, `tx_search` | As above without `cut` | Main version or null; temporal page; ranked page |
| `tx_write`, `tx_require` | `mutation`; `condition` | `true` |
| `tx_prepare`, `tx_commit`, `tx_abort` | none | Detached intent; durable decision; `true` |
| `shutdown` | none | `true` |

`limits` has `rows`, `bytes`, `examined`. Range `query` accepts `start`,
`end`, `prefix`, `kind`, `contains` and the canonical `selector` string,
including `changes:event-time:10:31`. Search `options` accepts `selector`,
`rows`, `bytes`, `examined`, `after` and `scan`. Main search can use
the text index; named forks scan the visible history.

## Resource and failure boundaries

* 1–64 active connections, default 16. One worker per admitted connection,
  one request at a time. Overload returns `busy` or a connection refusal;
  there is no unbounded user-space work queue.
* Requests are at most 9 MiB, responses at most 40 MiB. Ordinary limits on
  transaction shape, page work and decoded bytes still apply. Each page
  and response consumes memory per active client.
* A complete input frame must arrive within `--idle-ms` (10–600000,
  default 60000); a reply has a 30-second write deadline. The Rust
  client's default I/O deadline is 90 seconds. A deadline does **not**
  cancel admitted writes. Bad framing or an unknown protocol closes
  the connection.
* Long polls wait at most 60000 ms for input. Waiting and socket I/O
  do not reserve the business writer. Shutdown stops admission, interrupts
  idle readers and drains in-flight work. Use a separate connection for
  shutdown or release a slot first.
* `--serial` is a control for experiments. It runs ordinary reads under
  the same lock as business writes, with the same protocol, persistent
  connections, durability and validation. With grouping enabled,
  ordinary reads and the grouped publisher take turns acquiring
  that mutex in admission order. Other writers and maintenance
  continue to use the mutex directly. Neither mode claims multi-site
  safety or a sustained throughput target.
