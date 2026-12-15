# Offline backup, verify and restore

This module provides a bounded, streaming, offline copy of a QoreDB store root, a
checksum verification of that copy, and a staged restore into a fresh directory.
It is **not** disaster recovery, an activation fence, a replication protocol, or proof
that the bytes came from an authentic source. A SHA-256 digest detects accidental
change; it does not authenticate the producer.

## Store and package layout

A store root is a real directory containing exactly one authority file:

```
my-store/
  store.qdb
```

A backup package is a fresh directory containing exactly two regular files:

```
my-backup/
  manifest.json
  store.qdb
```

`manifest.json` is written last. It records the package format, version, the committed
`StoreInfo` observed under the read-only lock, the payload filename, the exact physical
payload bytes streamed, and the lowercase hexadecimal SHA-256 of those bytes:

```json
{
  "format": "qoredb-backup",
  "version": 1,
  "store": {
    "store_id": [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    "head": 2,
    "events": 2,
    "logical_payload_bytes": 10,
    "stored_frame_bytes": 1234,
    "recovery_mode": "scan"
  },
  "file": {
    "name": "store.qdb",
    "physical_bytes": 65536,
    "sha256": "…"
  }
}
```

The restored store root intentionally contains only `store.qdb`. The manifest stays
with the package; it is not an authority file of the live store.

[Locally sealed ranges](operator.md#online-range-partitioning) live inside
that file. The copy includes their directories, routing marker and
unsealed tail. Restore preserves the layout, not the process's movement
policy or counters. Use a partition-aware binary after the first move;
backup and restore do not convert a store to the older layout.

## Stores with external ranges

Use a destination outside **both** the catalog and the attached
[tier directory](operator.md#external-history-tier):

```text
qoredb backup ROOT PACKAGE --tier-dir DIR
qoredb verify PACKAGE
qoredb restore PACKAGE NEW_ROOT
qoredb status NEW_ROOT --tier
```

If no ranges have moved externally the package still copies the catalog
byte for byte. Otherwise the source catalog stays pinned and read-only.
The backup copies it into a private staging file, resolves the external
prefix newest range first and replaces each locator with the verified
original bytes **in the copy only**. Where a [frame proof](operator.md#verified-frame-reads)
exists it checks every offset and digest against the whole object
before discarding the proof from the copy. It checks the range chain, frames,
request bindings and recorded history. After the last replacement it
requires the same store information and zero external ranges. Only the
finished, closed payload is hashed and described by the v1 manifest.

The source and package hashes can therefore differ. The restored store
retains all sealed ranges, logical positions and IDs without proofs or the tier
directory. A missing or damaged referenced object is an error, not an
instruction to omit history. `--max-bytes` must cover the source catalog
plus referenced file lengths, and the materialized output. Allow space
for staging growth and copy-on-write overhead. This is not an online
replica or a way to recover an already lost object.

An optional [tier mirror](operator.md#protect-and-repair-external-ranges)
can repair individual files before backup. Keep the package outside
the mirror as well. Backup still verifies the primary; it never selects
a mirror fallback. Neither the mirror policy nor its progress is part
of the package. An external mirror alone cannot restore `store.qdb`.

For a [rotated tier pool](pool.md), use `qoredb backup ROOT PACKAGE
--tier-pool POOL`. The destination must be outside the pool. Backup
verifies and embeds one complete copy of each referenced range, not
all three replicas. It can use surviving members in a degraded binding.
Verify the package and audit the restored store. To check every copy,
use a separate full `repair-pool` walk.

For a [coded tier](coded-tier.md), `qoredb backup ROOT PACKAGE
--tier-code DIR` reconstructs each original range from a verifying
pair. This can work with two groups missing. It is not a scrub of all
four pieces. A restored package has no external dependency and retains
the same sealed codecs. Use `repair-code` for a complete shard check.

[Compact frames](operator.md#compact-transaction-frames) remain compact
when external data is brought back into the package. Restoration removes
the tier requirement, **not** the compact layout requirement. Keep a
verified pre-conversion package if an older operator must open it.
The same rule applies separately to [packed frames](operator.md#version-packing).
Hydration verifies complete ranges including referenced predecessors.
No external dictionary or learned state is needed after restore.

## API

```rust
qoredb::backup::backup(source: &Path, destination: &Path, options: BackupOptions)
    -> Result<BackupReport>;
qoredb::backup::backup_bound(source: &Path, destination: &Path,
    options: BackupOptions, tier_dir: Option<&Path>) -> Result<BackupReport>;
qoredb::backup::verify(package: &Path, options: BackupOptions)
    -> Result<VerifyReport>;
qoredb::backup::restore(package: &Path, destination: &Path, options: BackupOptions)
    -> Result<RestoreReport>;
```

`BackupOptions::default()` uses a physical byte cap of 16 TiB. Override `max_bytes`
for a larger store; a zero cap is rejected. Every operation enforces the cap on the
declared size and on the bytes actually streamed, so a changed or lying package cannot
cause unbounded work.

Budget `backup`, `verify` and `restore` using the actual formatted file length,
not retained logical bytes. A larger cap does not make this offline, one-file
tool a multi-unit backup or a solution for continuous domain availability.

The reports are serializable. `physical_bytes` is the exact length of the copied
formatted payload byte stream read (verify) or written (backup, restore). Sparse file
holes count as their logical zero bytes. It is not block allocation, device-level
traffic, the logical application payload size, or the manifest size.

## Streaming and memory

The payload is copied through a 1 MiB buffer; the whole store is never
held in memory. Ordinary copying uses a read-only page cache,
configured to 8 MiB, plus redb's in-memory allocator state needed to open a database.
That is metadata-scale, not payload-scale, but it is not zero and grows with the number
of pages rather than being a fixed constant.

External backup also uses a writable staging cache, a bounded pair of
range files and one decoded batch, and streams the completed payload
again for the final hash. Ordinary backup and restore read and write
the payload once. `verify` reads it once. Restore does
not call a separate `verify` pass first: the hash is computed while the staged copy is
written, compared with the manifest, and only then is the staged store published. This
keeps restore to one read plus one write rather than an extra verification read.

## Locking and source safety

The payload path is not opened once for redb and again for hashing. A single regular,
non-symlink `File` is pinned first with `O_NOFOLLOW`, its descriptor is compared with
the path metadata (`dev`/`ino`, file type, link count) before and after opening, and
the same descriptor supplies every byte copied. redb is then opened read-only through
`/proc/self/fd/<fd>`, so the lock and the stream refer to the same selected inode even
if a cooperating process renames the original path. The pinned descriptor is held for
the whole inspection and copy.

In redb 4.4.0 a `ReadOnlyDatabase`:

- may be opened by multiple readers, but
- may not be opened concurrently with a default writable `Database`, and
- returns `DatabaseError::DatabaseAlreadyOpen` when a writable handle already owns the
  file (Linux, macOS and Windows use file locks).

The read-only handle is held for the entire copy or hash. This excludes QoreDB's normal
writable handle and gives a stable byte sequence for the duration. Multiple read-only
handles are fine; two writable copies are never authorized. Opening a store read-only
does not run the repair callback. If redb reports `RepairAborted`, the operation refuses
the store with `Corrupt` instead of repairing or modifying the source.

`Store::info` is read through `crate::inspect` on the same read-only handle, so the
manifest's committed counters are read under the same exclusion as the copied bytes.

## Backup sequence

1. Validate that the source is a real directory (not a symlink) containing only
   `store.qdb`, that the payload is a regular file with one hard link, that it is
   non-empty and within `max_bytes`, and that the destination is outside the store
   root and does not exist.
2. Open and hold the redb read-only handle; inspect the committed store info.
3. Create `destination` with create-new semantics; it must not exist. Sync its parent.
4. Create `store.qdb.partial` with `create_new`, stream and hash the payload,
   enforce the cap, then sync the file. For external stores instead use
   the [staged materialization](#stores-with-external-ranges) above and
   hash after publishing the self-contained payload.
5. Rename `store.qdb.partial` to `store.qdb` and sync the package directory. The payload
   is now durable before any manifest exists.
6. Create `manifest.json.partial`, write and sync it, rename it to `manifest.json`, and
   sync the package directory again.

If backup fails before completion, the package directory it created is removed. A
process kill can still leave a partial package; `verify` rejects it because a valid
package must contain exactly the payload and the manifest, and the partial names are
not accepted. The destination is never reused or overwritten.

## Verify sequence

1. Validate the package is a real directory containing exactly `manifest.json` and
   `store.qdb`, both regular files with one hard link.
2. Read the manifest with a 64 KiB bound, validate format/version/name and decode the
   declared SHA-256.
3. Open the payload with the redb read-only lock. This refuses a writable handle
   before any long scan begins.
4. Stream and hash the payload, enforcing the cap, and require the exact declared byte
   count and digest.
5. `inspect` the payload read-only and require equality with the manifest's committed
   `StoreInfo`.

Any mismatch is an error: wrong size, wrong digest, wrong store identity or counters,
unreadable/corrupt database, a symlink or extra entry, an over-cap payload, or a live
writable handle.

## Restore sequence and publication

1. Validate and read the package as in verify, and require `destination` not to exist
   and not to be inside the package.
2. Pin the package payload descriptor, open the same inode read-only, and hold both
   for the duration of the copy.
3. Create a fresh hidden staging directory as a sibling of `destination` (same
   filesystem for the final rename): `.<name>.qoredb-restore-<pid>-<sequence>`.
4. In staging, create `store.qdb.partial` with `create_new`, stream and hash from the
   pinned package descriptor, enforce the cap, compare the byte count and digest with
   the manifest, then `sync_all` the file.
5. Rename the partial to `store.qdb`, sync the staging directory, pin and open the
   staged file read-only, `inspect` it, and compare with the manifest's `StoreInfo`.
6. Re-check that `destination` does not exist, then publish with Linux
   `renameat2(RENAME_NOREPLACE)` (rustix `renameat_with`) from the staging directory to
   `destination`. The visible destination appears with its final content in one
   no-replace directory rename; an existing empty destination is not replaced. Sync
   the parent directory.

The checksum is compared before the restored store becomes visible. No writable
database handle is created for the staged or restored copy during these steps.

If a pre-publication step fails, the staging directory is removed and the destination
is not created. If the final parent-directory sync fails, the store may already be
visible; the error is returned as an explicit `Storage` error saying that the restore
was published but its parent sync failed. Do not treat that error as "not restored".

## Explicit boundaries

- **Same filesystem.** The staging directory is a sibling of the destination so the
  final directory rename stays on one filesystem. Cross-device rename is not attempted.
- **Destination publication.** Existence is checked immediately before publication, and
  the publish is `renameat2(RENAME_NOREPLACE)`, which fails with `EEXIST` instead of
  replacing any destination, including an empty directory created concurrently by a
  cooperating process. The staging directory is then removed and the destination is
  left untouched. If the kernel or filesystem does not support `RENAME_NOREPLACE`, the
  publish fails closed rather than falling back to an ordinary rename.
- **Linux procfs.** Descriptor pinning uses `/proc/self/fd/<fd>` to reopen the selected
  inode for redb. If procfs is unavailable, the operation fails rather than falling back
  to a path reopen. The engine is Linux-only and this dependency is part of its profile.
- **Trust model.** The store root, package, destination parent, `/proc`, and the local
  filesystem are trusted to be used only by cooperating operators for the duration of
  the operation. The pinned descriptor prevents a cooperating rename from selecting a
  different inode between locking and copying, and no-replace publication prevents a
  cooperating empty destination from being replaced. This is **not** a defense against
  a hostile process with write access to the parent directories: such a process can
  rename or unlink staging/destination names, replace path components, or modify the
  pinned inode itself (the redb lock excludes cooperating writable database handles,
  not arbitrary file writes).
- **Kill residue.** A killed backup or restore can leave a `.partial`, staging, or
  incomplete package directory. `verify` rejects such packages; restore never reuses
  an existing destination. Clean leftovers explicitly rather than retrying into them.
- **Hard links and symlinks.** Store payloads with multiple hard links are refused
  because another path could mutate the bytes during the copy. Symlinked roots, payload
  files and extra package entries are refused.
- **Checksum scope.** The digest covers the payload bytes read from the source or
  package and written through the kernel. `sync_all` is issued before publication and
  the staged store is opened read-only and structurally inspected, but restore does not
  re-read the whole payload after writing. A later `verify` is the full read-back check;
  a silent write-media failure that survives `sync_all` is outside this boundary.
- **Sync semantics.** `sync_all` and directory sync use the host filesystem and device
  cache behaviour. They order and persist data as far as the kernel/filesystem offers;
  they do not prove survival of media power loss, firmware lies, or an untrusted
  filesystem.
- **No nested destinations.** A backup destination inside the source root and a restore
  destination inside the package are refused, so the operation cannot add a directory
  to the authority root or package it is reading.
- **Not recovery.** There is no repair, WAL replay, allocation repair, or source
  modification. An unclean source that redb cannot open read-only is refused.
- **Not authentication.** SHA-256 in the manifest is an integrity check against
  accidental change. An attacker who can rewrite both the payload and the manifest can
  produce a self-consistent package.
- **No second writable copy.** Backup packages and restored stores are only opened
  read-only during these operations. The caller must not open the source and restored
  store writable at the same time. This tool does not fence activation.

## Qualification scope

Covered by `crates/engine/tests/backup.rs` against a real committed redb store:

- backup, verify and restore round-trip of a non-empty committed store;
- re-opening the restored store and replaying the same request ID returns the same
  receipt without double-counting events;
- a live writable store is refused for backup, verify and restore;
- changed byte, truncation, tampered manifest checksum, and tampered manifest
  `StoreInfo` are detected;
- symlinked roots, symlinked payloads, extra package entries and missing manifests are
  refused;
- physical byte caps abort without leaving a package or publishing a restore;
- restore refuses an empty or non-empty existing destination and removes failed staging;
- `renameat2(RENAME_NOREPLACE)` negative and positive controls run at the publish
  primitive: an empty destination is not replaced, and a fresh staging directory moves;
- a pinned descriptor keeps the read-only lock, inspection and byte stream on the
  originally selected inode after the original path is replaced by another store;
- source bytes are unchanged by backup.

Not established here: joint multi-PB qualification, sustained device
throughput, power-loss and
firmware failure, network/filesystem-specific `sync` guarantees, cross-device restore,
hostile writable parent directories, concurrent local attackers, or data authenticity.
See [the multi-PB baseline](baseline-multipb.md).
