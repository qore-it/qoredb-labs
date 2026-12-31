# Stillwater: one consistent image while the writer advances

**Keep one database snapshot as a control. Do not offer it as a
service command.** In a small generated ordinary store the owner
completed two more writes during reconstruction. The restored image
had the earlier ten transactions, eleven events, twelve guarded
outcomes and the original outstanding delivery. The source reopened
with twelve transactions and the later consumer acknowledgement.
This removes the need for a stopped **source** in this test, not the
need to recover work acknowledged after the snapshot.

[Frozen comparison](stillwater-protocol.md) ·
[Copier](../../crates/engine/src/backup/stillwater.rs) ·
[Interleaving and controls](../../crates/engine/src/backup/stillwater/tests.rs) ·
[Operating requirement](../handoff.md#ops-005-no-planned-writer-shutdown-for-backup)

## Why a single read matters

The [existing backup](../backup.md#locking-and-source-safety) pins
the file and holds an exclusive-against-writers read lock. It
correctly refused the live writer, leaving no package. Neither a
filesystem copy of a changing file nor a second authority is the
alternative tested here.

[D017](../architecture.md#d017--one-publication-owner-and-concurrent-snapshot-readers)
already supports short reads under one owner. A redb 4.4.0
`ReadTransaction` holds its own tree root and delays page reuse
([redb design, MVCC](https://github.com/cberner/redb/blob/v4.4.0/docs/design.md)).
Open one such transaction through the **existing** writable handle,
not one per table. Capture the schema, store identity, business
counters and every row under that transaction. The test admits six
core tables and the guarded decision, subscription and four text
tables when present. It rejects unknown tables and unsupported
layouts instead of dropping their state.

**Counterexample.** At business position 10 the owner recorded
a read-only outcome, then acknowledged an outstanding delivery.
Neither changed `StoreInfo`. In a deliberately mixed control, we
substituted the later consumer row in the earlier disposable image.
The ordinary packager, verifier and restore all accepted it. The
entire event feed matched. But the acknowledgement was present
without the preceding read-only outcome. That state never existed.
A package checksum checks the bytes supplied to it, not whether
the input tables ever belonged together. This was an injected
control, not a failure of the single-snapshot copy.

## What the writer and copier actually did

1. Capture the expected feed, exact retry inputs and answers
   (including a conflict and a read-only result), indexed ranking,
   event-time selection and pending two-transaction delivery.
2. In a separate thread, commit metadata and frames to fresh private
   staging. Block that thread at a channel rendezvous while keeping
   the source snapshot open. No package exists yet.
3. Require the owner to finish the read-only decision, consumer ACK,
   late update and deletion before the copier can resume. Check the
   changed temporal and search answers. This is a forced interleaving,
   not a throughput or tail-latency test.
4. Copy requests, entities, history, time, guarded outcomes, consumer
   state and text from the same earlier transaction. Compare every
   staged key and value and every table length against that snapshot.
   Close staging and release the snapshot. Run the ordinary offline
   package operation **on staging only**. Verify the package while
   the original store is still open.
5. Close and reopen the original to check the later writes, outcomes,
   audit and consumer position. Close it before opening the recovery
   copy. Restore into a new directory, audit all frames, compare the
   pre-copy inventory, retry all twelve decisions without a new effect
   and redeliver exactly the old batch and token.

The empty-store test started with six tables and added the optional
ones during copying. Only the original six appeared in the image.
Other tests refused a private branch, partitioned and externally
placed history, a two-unit source and an unexpected table. A
cancelled copy and a one-byte package limit left no package.
Removing a current frame from a disposable source during staging
made a live audit poison the handle; the copier refused at the
next health check. Truncating a finished payload by one byte
failed verification and restore without publishing a destination.

## Costs and limits

Each populated copy transferred 117 rows in 12 tables and committed
22 staging batches of at most eight rows. The cap counts rows, not
bytes. The table below gives observed file lengths in bytes, not
allocated blocks, device I/O, RSS or a high-water bound.

| Recovery mode | Source at start | Source while pinned after writes | Closed stage / package payload, each | Encoded keys + values, debug / release |
|---|---:|---:|---:|---:|
| Scan | 598,016 | 598,016 | 192,512 | 14,259 / 14,255 |
| AllocatorSnapshot | 278,528 | 552,960 | 573,440 | 14,336 / 14,233 |

Different store IDs change serialized lengths. File growth is not a
measurement of snapshot debt alone. A long pin can delay reclamation
for the entire rebuild. Unlike [short audit leases](../studies/audit-003.md)
or the [path lease model](path-lease.md), it does not release each
page after use. There is no measured acceptable lifetime or space
bound at production scale.

The prototype walks source rows twice (copy and comparison), writes
and rereads staging, then streams the closed staging file into a
package. Verification reads the package; restore reads it again
while writing the recovered file. Application checks are additional.
The package cap is checked **after** the rebuild; it does not bound
scratch. Budget the peak coexistence of source, growth, old pages,
staging, independent backup, restore and maintenance per volume.
Do not infer a 1 TB fit from the small files or their ratios.

This was an in-process test on disposable storage. No operator
interface, crash-safe job management, activation fence, independent
failure domain, late source fault after the final staging check,
power loss, sustained write load or large history was tested.
The resulting image is **as of the snapshot**, not as of completion.
See [Towline](towline.md) for why recovering later writes alone is
insufficient. Reopen for a bounded, cancellable capture with a
durable decision boundary, independent custody and an interrupted
restore that reconciles later acknowledgements.

## Replay

From Labs in its cached environment, same commands in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo findings --id stillwater
cargo findings --check
```

Check **all** tests, not just the positive marker. Hash the compact
JSON after `QOREDB_STILLWATER ` through the last brace without a
newline. It matched byte for byte across both profiles. The
`Stillwater detail:` lines are observations, not pins.

| Artifact | SHA-256 |
|---|---|
| [Protocol](stillwater-protocol.md) | `cde8d92cc0680c9d28321bff51cd0acd2ca8b8a6e82419770f47e58c29d6cf45` |
| QOREDB_STILLWATER | `313a4764df22e27dba9128c14a55ceb53ef78c36067ccf8b07e8eba3ac88d633` |
