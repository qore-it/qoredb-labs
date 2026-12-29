# Run one order across four applications

`qoredb session` is a persistent client for the [local service](server.md).
Unlike one-shot `request`, it lets an application read stock, make a
decision and submit guarded writes on the **same connection**. Any
language with ordinary subprocess pipes can use it. No new server,
broker, database driver or wire protocol is required.

Use the Labs build on **Linux under one trusted OS user**. This is not
per-application access control. Anyone who can access the service can
also bypass this client. Do not put unrelated trust domains in the
same store. This command is not in the current production pin.

## Try it in one command

From the Labs root with its Rust toolchain, in Nushell or Bash:

```sh
cargo test --locked -p qoredb-cli --test service one_sale_survives_restore -- --nocapture
```

The [walkthrough test](../crates/cli/tests/service/one_sale.rs) creates
a private temporary store. It runs the actual application inputs below
in separate processes, stops the service **before** the warehouse
acknowledges its delivery, verifies an offline backup, restores to a
different root and compares the entire ordered feed digest. It starts
the restored service, checks historical and current state and ranked
search, reconciles the outstanding delivery, then removes the scratch
directory. It never contacts a payment provider.

## Run each client yourself

Use a new private directory on a disposable volume. Only use the
fixtures against that empty store: their version guards deliberately
refer to this exact sequence. Build once in either shell:

```sh
cargo build --locked --release -p qoredb-cli --bin qoredb
```

In terminal 1, **Nushell**:

```nu
let work = (mktemp -d | str trim)
target/release/qoredb init ($work | path join db)
target/release/qoredb index ($work | path join db)
target/release/qoredb serve ($work | path join db) --socket ($work | path join shop.sock)
```

In terminal 1, **Bash**:

```bash
work=$(mktemp -d)
target/release/qoredb init "$work/db"
target/release/qoredb index "$work/db"
target/release/qoredb serve "$work/db" --socket "$work/shop.sock"
```

Wait for `ready: true`. In terminal 2 replace `SOCKET` with the exact
absolute socket path in that line. The following commands work in
both shells. Run each separately. **Step 3 is expected to exit 3.**

```sh
target/release/qoredb session examples/one-sale/01-stock.ndjson --socket SOCKET
target/release/qoredb session examples/one-sale/02-checkout.ndjson --socket SOCKET
target/release/qoredb session examples/one-sale/03-competing-checkout.ndjson --socket SOCKET
target/release/qoredb session examples/one-sale/04-finance.ndjson --socket SOCKET
target/release/qoredb session examples/one-sale/05-warehouse.ndjson --socket SOCKET
target/release/qoredb session examples/one-sale/06-reconcile.ndjson --socket SOCKET
```

| Client | What to check |
|---|---|
| [Receiving](../examples/one-sale/01-stock.ndjson) | One unit at position 1. Warehouse starts after 1. |
| [Checkout](../examples/one-sale/02-checkout.ndjson) | One decision at 2 creates the order and payment intent and reserves stock. Three mutations, one position. |
| [Competitor](../examples/one-sale/03-competing-checkout.ndjson) | Its offer requires the original stock version. A durable `conflict` creates no order, charge or position. |
| [Finance](../examples/one-sale/04-finance.ndjson) | A **simulated** confirmation, paid order and ready-to-pack job appear at 3. A real external payment would need its own idempotency and reconciliation. |
| [Warehouse](../examples/one-sale/05-warehouse.ndjson) | Poll delivers whole transactions 2 and 3. Packing, fulfilment and sold stock commit together at 4. |
| [Review](../examples/one-sale/06-reconcile.ndjson) | Check the retained decisions, missing losing records, indexed `packed` hit, original unit and unchanged outstanding delivery. |

## Drive your own application

Start one process per concurrent caller (Nushell and Bash):

```sh
target/release/qoredb session --socket SOCKET
```

Send each line, flush it and read one reply **before** choosing the
next operation. For example, after the sale:

```jsonl
{"op":"begin","id":"review/stock-42"}
{"op":"tx_point","entity":"stock/42","selector":"latest"}
{"op":"tx_range","query":{"prefix":"dispatch/"}}
{"op":"tx_abort"}
```

If you decide to write, issue `tx_require` for any additional guards,
then `tx_write` for each mutation and `tx_commit` instead of `tx_abort`.
Read before writing. The server records point and range guards even
on missing results. A ranked `tx_search` guards the entire head.
An application must still check the **values** it read. The session
does not infer business rules from payload text. No lock is held over
application think time.

For a retryable submission, use `tx_prepare` instead of `tx_commit`.
It ends the transaction and returns `{base,request}` without publishing.
Save both fields securely **before** submission. Add `"op":"transact"`
to that object to submit it. If the reply is lost, reconnect to the
same authority, look up `{"op":"outcome","id":"..."}` and submit only
the identical prepared intent if needed. A null result does not fence
an in-flight write. Never recreate it by repeating the reads against a
new head. A fresh business decision needs a new ID.

The warehouse delivery remains pending until its effects are durable.
After checking them, send `{"op":"ack","name":"warehouse","token":"TOKEN"}`
with the token from `poll`. Poll again for position 4. Reconcile the
new page before acknowledging it. Delivery is at least once, not a
promise that a physical parcel is shipped exactly once.

## Stream contract

* `session [FILE|-] --socket PATH [--store-id HEX]` reads stdin by
  default. The optional 32 lowercase hex digits pin the expected store
  before any user operation. Take them from `qoredb pin ROOT` on the
  intended offline main store. Store IDs in wire objects remain 16-byte
  arrays. Restores can share an ID: verify the intended authority too.
* Send one [v1 operation](server.md#protocol-v1), without the outer
  envelope, per LF-terminated line. No blank lines. Maximum 9 MiB
  before LF; the encoded service envelope must also fit 9 MiB.
  The client refuses `shutdown` and `code_scrub_return`. No reconnect,
  implicit retry or automatic commit. The server idle deadline applies.
* A complete reply is one flushed line, `{"v":1,"result":...}` or
  `{"v":1,"error":{"code":...,"message":...}}`. Stop on a missing
  or partial reply. Connection/setup failures can occur before any
  reply. Diagnostics use stderr. Exit 0 means clean EOF; 1 indicates
  a service or I/O error; 2 indicates usage, bad input or EOF inside
  an unfinished transaction. Closing discards unsubmitted writes.
* A submitted transaction that returns `conflict` prints the retained
  **result**, stops before the next line and exits 3. Looking up an
  existing conflict is a successful read. Earlier commits stand; the
  file itself is **not** a transaction.

Close the client input and stop the disposable host from terminal 2
(Nushell and Bash). Wait for the server to exit before offline work:

```sh
target/release/qoredb stop --socket SOCKET
```
