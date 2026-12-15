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
`idle_ms` and the `serial` flag. Use that path from a second terminal:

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
offline backup, restore, import, recovery or index maintenance.

The socket parent must be a real private directory owned by the effective
user. The server creates a mode-0600 socket. Both endpoints check the
peer's effective user ID. Keep the path short (at most 107 bytes for
the absolute pathname). Existing paths are never unlinked on startup.
Normal exit removes only the socket the server bound. After a crash use
a new socket name. `serve` refuses automatic full repair. If required,
run `qoredb recover ROOT` explicitly with the service stopped.

## Application sessions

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
  connections, durability and validation. Neither mode claims multi-site
  safety or a sustained throughput target.
