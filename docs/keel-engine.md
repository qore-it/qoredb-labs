# Keel engine (`qoredb_reference::next`)

Keel is an experimental single-owner engine with its own on-disk format. It
shares `qoredb` request/version types with the ordinary store, but not storage
or authority. This is not P001, and it does not change the ordinary `Store` path.
See the [tested example](../crates/reference/src/next.rs) and
[first results](research/keel.md). Use fresh directories and disposable data.

## Trusted owner profile

Current scope is one trusted Linux owner, one exclusive writer handle, generated
local inputs, and a sync-honoring local filesystem. There are no network
services, cloud backends, multi-writer admission, untrusted clients, or
production/deployment claims. The directories may be placed on separate local
mounts, but paths alone do not prove physical independence.

The public smoke check (same command in Nushell and Bash):

```sh
cargo test --locked --offline -p qoredb-reference --test keel --test keel_compare
cargo test --locked --offline -p qoredb-reference --lib next::
```

## Short usage

All public items are under `qoredb_reference::next`. A bare `?` below assumes a
function returning `qoredb_reference::next::Result<T>`.

```rust
use qoredb::{Mutation, Operation, TransactionRequest};
use qoredb_reference::next::{Engine, Pin};

let mut db = Engine::create("/path/to/fresh-private-store")?;
let base: Pin = db.pin("main", None)?;
let request = TransactionRequest {
    request_id: "order/1".into(),
    conditions: vec![],
    mutations: vec![Mutation {
        entity: "order/1".into(),
        event_time: None,
        operation: Operation::Put { payload: "created".into() },
    }],
};
let decision = db.transact(&base, &request)?;
let current = db.pin("main", None)?;
let version = db.get(&current, "order/1")?;
let page = db.range(&current, "order/", "order0", None, 64)?;
```

`Engine::create` creates fresh storage; `Engine::open` reopens it (including
recovery). The `_at` forms take an explicit `Layout { home, replica, online }`;
`Layout::local(path)` derives `replica` and `online` beneath that root.

## Index storage

See the [matched comparison](research/weft.md) and
[test commands](research/weft-replay.md).

`Engine::create` and `Engine::create_at` still choose Keel v1
(`IndexLayout::Loose`). For a **new** disposable store, choose
`IndexLayout::Compact`, `IndexLayout::Paired` or `IndexLayout::Darn`
explicitly:

```rust
use qoredb_reference::next::{Engine, IndexLayout, Layout};

let layout = Layout::local("/path/to/new-store");
let mut db = Engine::create_with_index(layout, IndexLayout::Paired)?;
let first = db.pin("main", None)?;
```

`Engine::open` and `open_at` read the selected format from `CURRENT`.
Use `index_layout()` to check it. A v1-only binary is **not**
a rollback reader for v2 (Compact and Paired) or v3 (Darn).
Likewise a v2-only binary cannot open v3. No conversion of an existing
store, branch, cursor or production release is implied.

* **Loose** writes a separate JSON file per changed index page.
  **Compact** writes one binary file per changed page. Both retire
  superseded files after the root switch.
* **Paired** uses the same binary pages but writes the inactive half
  of each changed page pair. It syncs each touched extent once before
  publication. `index_pairs()` is the selected logical high-water
  mark, not the number of files. Each extent covers 128 pairs with
  two 72 KiB slots per pair. Bank addresses are 64-bit, with one
  bit for the side of the pair. The apparent file size is 18 MiB even
  when only a few pages are selected. Filesystem allocation and
  sparse-copy behavior matter. Never decide which pages are live by
  looking at slot headers or timestamps.
* **Darn** adds a 28 B change map to each paired page. A partial
  overwrite of the inactive side still produces a complete image.
  Every read checks the selected page. No lookup or restart uses
  a chain of patches. The map is not proof of the inactive contents.
* Both banks are in the **same file**. This is not redundancy.
  Replaced bytes can remain in an inactive slot or its unused tail;
  reuse does not provide secure erasure. Only approved test data
  belongs here. A damaged required page is an error, not permission
  to read an older bank or rebuild by replaying the store.

### Bank write policy

See [Darn's comparison](research/darn-cost.md) for the workload and limits.

The format persists. `set_bank_write` instead changes how this
handle builds the next complete image. `Whole` writes it all.
`Compare` pays for a destination read and writes differing spans
on either banked layout. `Darn` uses the selected page's map
plus the new changes and requires v3. On reopen Darn defaults to
`BankWrite::Darn`, all earlier formats to `BankWrite::Whole`.
Unbanked stores reject both partial strategies. For example:

```rust
use qoredb_reference::next::{BankWrite, Engine, IndexLayout, Layout};

let mut db = Engine::create_with_index(
    Layout::local("/path/to/fresh-store"),
    IndexLayout::Darn,
)?;
assert_eq!(db.bank_write(), BankWrite::Darn);
db.set_bank_write(BankWrite::Whole)?; // same format, full writes
db.set_bank_write(BankWrite::Darn)?;
```

All three strategies sync and read back the entire new page before
selection. Darn may make one corrective pass if skipped bytes were
stale, with another sync and full readback of the corrected pages.
Any mismatch in a written span or after repair refuses publication.
Reopen a fenced handle and retry the same intent. Never repair by
selecting the older bank manually.

`work().index_frame_bytes` counts complete candidate frames;
`index_write_bytes` counts actual writes including corrections.
`index_probe_bytes` is extra destination traffic, not a subset of
`index_read_bytes`. `index_readback_bytes` is part of `readback_bytes`.
`index_ranges` counts submitted spans; the `_512` and `_4096`
counters round each span or read separately and are sensitivities,
not measurements of physical device activity.

## Pins, branches, decisions and retry

- `Pin { store_id, branch, sequence }` names a business cut, not a physical
  file. `pin(branch, None)` takes the branch head; `Some(sequence)` requires a
  sequence no later than the head. Pins remain valid across reopen, pack relocation, and later
  growth of their branch.
- `Engine::fork(branch, base)` creates a writable branch from an existing pin
  without copying event bodies. Names are immutable; ancestry is bounded by
  `MAX_DEPTH` (16). A child sees inherited versions up to its fork cut even if
  its parent later changes. Its first private commit takes the next
  sequence after that fork cut.
- `Decision.position` is a domain-wide order number that includes read-only and
  rejected decisions. `Pin.sequence` is branch business sequence and advances
  only on a committed transaction. `Decision.outcome` carries the
  `TransactionOutcome`, `events` are produced only for commits, and `position`
  orders decisions, not business sequence.
- `transact(base, request)` returns the original `Decision` for a retry of the
  same `(base, request)` intent. Reusing the same `request_id` in the branch
  with a different base or request is `Error::RequestConflict`. A violated guard
  (condition or implicit write-key check, including range phantoms) is recorded
  as a `Conflict` decision at a new position; a write-free valid request is
  recorded as `ReadOnly`. Invalid input rejects the whole call/batch before
  publication.
- `transact_batch(group)` accepts 1..=`MAX_GROUP` (8) `Submission { base,
  request }` entries in one atomic publication. Validation is serial in
  submission order, so earlier accepted writes in the group participate in later
  guards, including range phantoms. Each **new** request gets a decision and
  position. Exact duplicates return the prior decision without allocating another.
- `get(pin, entity)` returns `Some(Version)` including deletion tombstones;
  `None` means no recorded version at that cut. `decision(position)` reads a
  decision by position; `outcome(branch, request_id)` looks up a branch retry.
  `feed(pin, after, limit)` returns successful business decisions, including
  inherited ones, in branch sequence order.

## Range pages

`range(pin, start, end, after, limit)` reads live versions in `[start, end)` in
UTF-8 key order. `start < end` and `limit` is 1..=`MAX_PAGE` (256). `after`, when
present, is a continuation bound inside the range, not a last-returned item
filter. Tombstones are examined but omitted from `items`; `examined` counts all
examined keys, including omitted keys. The limit and reply byte cap can stop a
page early, so `RangePage.next` may be `Some(entity)` even when `items` is empty.
Resume strictly after that entity with the same pin and bounds; `next` is
`None` only when the scan is complete for that call. Use `RangePage.pin` as the
pin to continue.

## Delivery and replay

- `beginning()` returns position-zero `Cursor { store_id, after }`.
  `replay(cursor, limit)` returns all decisions in domain order, including
  non-writes, with each transaction whole; resume after the last returned
  `decision.position`. A foreign or future cursor is invalid.
- `subscribe(name)` creates a durable named consumer at position zero or
  resumes its existing cursor. `deliver(name, limit)` returns a `Delivery` with
  `items()` and `cursor()`; it does not advance the consumer. `acknowledge(&delivery)`
  advances only if the stored cursor still equals `delivery.start`; a duplicate
  ACK for the same end is harmless, while a stale, differently sized, or
  out-of-order delivery is rejected. Delivery before ACK is replayable after
  reopen.

## Storage, relocation and verification

- `Layout` has three directories: `home` (with `OWNER`, `CURRENT`, `PENDING`,
  `index/`, `hot/`), `replica`, and `online`. Creation requires new private
  directories; opening checks `OWNER`, lane `ROLE` markers, and rejects swapped
  or foreign directories. One `Engine` holds an exclusive OS lock for its
  lifetime; a second handle gets `Error::Busy`.
- Decisions are packed in groups of up to 8. Each pack has a selected placement
  (`Hot` or `Online`) plus a `Replica` copy, both checked for length/digest and
  read back on write. `CURRENT` is the only commit point; `PENDING` journals the
  staged and retired files. Recovery discards unselected staging or completes
  selected cleanup; it does not decide an ambiguous state.
- `pack(position)` reports the selected metadata, not copy health.
  `relocate(position, placement, encoding)`
  re-encodes or repairs the whole pack containing `position`, publishes a new
  order entry, then retires old physical copies; logical positions, pins, and
  retry/feed/entity addresses do not change. `verify_pack(position)` reads both
  selected copies, requires them to agree, and checks request/feed/event
  addresses; it performs no implicit repair. A normal read falls back from the
  primary copy to the replica and counts `fallback_reads`.
- `info()` reports logical counts and tree heights; `work()` reports
  logical file traffic, including index pages retired and reused,
  file syncs by role and directory syncs. `index_dir_syncs` is a
  subset of `directory_syncs`. Counters start afresh on each open.
  They cover this handle's publications and recovery, not initial
  provisioning or writes by an earlier interrupted process. A sync
  count is neither a physical write count nor a latency measurement.

## Failures and operator precautions

- `Error::OutcomeUnknown` means reopen and retry the same intent; never assume
  nonpublication. `Error::Io` or `Error::Corrupt` fences the current handle;
  subsequent operations return `Error::NeedsRecovery`. Reopen before continuing.
- Open checks roots, the tip and selected pending changes. It is not
  an audit of all retained pages. A damaged older path can first
  surface when queried, including during an absence check.
- Never edit or delete `OWNER`, `ROLE`, `CURRENT`, `PENDING`, or live lane files
  by hand, and do not swap layout directories. If one copy is damaged,
  `verify_pack` reports the mismatch and `relocate` can rebuild the pack from a
  valid copy after reopening. If both copies are missing, reads fail; do not
  hand-rebuild files. Keep one owning process as the only writer.
- `verify_pack` and replay detect damaged or inconsistent evidence, not
  malicious storage or untrusted writers. Do not treat local replica placement
  as independent failure-domain protection or run this engine in production.
