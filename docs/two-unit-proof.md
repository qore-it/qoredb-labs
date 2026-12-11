# Two-unit publication proof

**Decision:** can a strictly local two-unit payload layout preserve the
existing QoreDB transaction, retry and read contract? Use real files and
process exits, not more payload bytes. Keep the existing one-file store as
the reference and default.

## Protocol

- Reuse the `Store` API, version IDs, index updates, cuts and durable retry
  records. An experimental catalog stores locators, not a second payload
  copy. Route by a fixed two-way key rule and store each ordered subset in
  an immutable, checksummed fragment.
- Sync every fragment and its directory before publishing the transaction
  and its receipt in one immediate, two-phase catalog commit. On reopen,
  only a published locator grants visibility. Reuse the unpublished
  next-sequence slot on retry; do not scan cold payload to find orphans.
- Relocate one published fragment by syncing a verified copy and then
  switching its locator in a catalog commit. Retain the old copy for
  readers that already hold the old catalog snapshot. Keep logical
  identities and cursors independent of the location.

## Pass conditions

1. Abort a real process after the first fragment sync, after both are
   durable but before publication, and after publication but before the
   caller receives its receipt. Exercise both catalog recovery modes.
   Before publication, both keys must remain at the prior cut; afterwards
   both must be present. Retry the same ID exactly once logically and
   refuse a different intent under that ID.
2. Compare pinned point, range and feed outcomes with the one-file
   reference. Check tombstones and time semantics with another commit.
   Confirm pinned reads and a feed continuation survive relocating a
   published fragment and reopening. Missing or altered referenced bytes
   must fail closed.
3. Hold the queried transaction and active tail fixed while increasing
   cold fragment count. On each clean open, read no payload fragments.
   A lookup needs only the fragments of the selected transaction. Count
   payload opens/bytes, not elapsed time as a proxy for work.

Stop at the first design failure and fix or reject the protocol. A pass
supports separating payload publication from the catalog on one Linux host.
It does not establish distributed commits, bounded catalog repair, safe
automatic reclamation, TB/PB capacity or multi-host durability.

## Reproduce

```sh
ulimit -c 0
cargo test -p qoredb --locked --offline --lib two_unit:: -- --nocapture
```

The opt-in API is `qoredb::two_unit::{create, open, relocate, payload_work}`.
The returned handles use the existing `Store` methods. The key's first byte
parity chooses the unit. The prototype writes one fragment file per selected
unit per transaction; that is not the proposed packed PB layout. A bounded
catalog row binds each fragment's address and digest and the reassembled
transaction's size and digest. Normal open and one-file backup paths do
not accept the experimental catalog.

Relocation copies one fragment to its alternate directory and leaves the
old copy in place. The prototype deliberately has no reader-aware reclamation
protocol. Readiness here means validated catalog open without opening payload
fragments; it says nothing about unopened fragment integrity or the cost
of an unclean catalog repair.

## Observed result

**The local publication protocol passed.** Each crash window below ran in
both Scan and AllocatorSnapshot with a child that actually died by SIGABRT.
The first transaction was the acknowledged prefix. A retry of the second
transaction always returned sequence 2; the final feed had two transactions
and four events, and a different intent under the same ID was refused.

| Abort window | Staged fragments at exit | Head immediately after reopen |
|---|---:|---:|
| After first fragment and directory sync | 1 | 1 |
| Both fragments synced, before catalog commit | 2 | 1 |
| Catalog committed, before caller received a receipt | 2 | 2 |

Point, history, range and feed agreed with the reference, including
effective-time reads and a tombstone's prior content. A pinned feed
continuation survived relocation and reopen. One test held an older catalog
snapshot across the switch: the old and new locators both served the same
transaction. Another removed the original copy only after closing the store
and verified that reopen used the new location. Missing and same-length
damaged fragments failed closed and poisoned the handle. A separate audit
lease checked a transaction with compressed and plain fragments.

| Cold immutable fragments | Payload opens at clean reopen | Opens for one fixed tail lookup | Bytes read |
|---:|---:|---:|---:|
| 4 | 0 | 2 | 402 |
| 64 | 0 | 2 | 404 |
| 256 | 0 | 2 | 406 |

The lookup read exactly the two fragments of its transaction, not cold
payload. The byte difference is the encoded sequence ID. The test grew
fragment count inside two routing units on the same scratch filesystem.
It did not grow the number of hosts or catalogs or bound catalog I/O, full
repair, or the time to read an arbitrary range.

**Design decision:** keep a single durable logical decision as the local
reference seam, but do not scale the prototype's file-per-fragment layout.
Test a packed immutable unit and the work required to recover or route when
cold **catalog** entries grow, holding the active tail fixed. That answers
more about the path to 1 PB than another larger payload fixture. Relocation
reclamation and multi-host commits need their own protocol and evidence.
