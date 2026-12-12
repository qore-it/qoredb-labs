# Disposable import rehearsal

`tools/import-rehearsal.nu` rehearses the QoreDB import path end to end on a
**deliberately reduced, disposable** source: pinned metadata and manifest,
independent logical inventory, an interrupted `--start --limit` chunk import, a
resumed completion with stable request identities, reconciliation of retained
transactions/events/payload against the pinned inventory, verified backup, a
separate `verify`, restore to a fresh path and logical rechecks, plus negative
guards. It is a mechanism rehearsal, not a multi-PB capacity, retention,
durability, production-SLO, representative-data or device-I/O qualification.

It uses the existing operator interfaces and preserves their contracts:
[source preflight](source-preflight.md), [import plan](import-plan.md),
[resumable chunk import](import.md),
[offline backup/verify/restore](backup.md), and the
[operator CLI](operator.md). It does not change engine, import or backup
semantics.

Files: `tools/import-rehearsal.nu` (entry), `tools/import-rehearsal-bounded.nu`
(mandatory wall-bound launcher), `tools/import-rehearsal-source.nu` (manifest,
metadata, streamed hash and synthetic export helpers),
`tools/import-rehearsal-run.nu` (CLI observation and guards),
`tools/import-rehearsal-lib.nu` (independent inventory/reconciliation) and
`tools/import-rehearsal-tests.nu`.

## Safe defaults and authorization

The default profile is `fixtures/import-rehearsal/synthetic-profile.json`:
generated fixtures only, with a `synthetic-only` authorization record. It is
never a real dataset and never authorizes one. The script refuses before reading
any chunk content when the profile is missing a schema, source format,
total-input cap, rehearsal scope, authorization record, or (for approved-shaped
profiles) a pinned manifest digest and matching signoff.

A profile is `qoredb.import-rehearsal-profile/v1`:

```json
{
  "schema": "qoredb.import-rehearsal-profile/v1",
  "source": {
    "kind": "synthetic",
    "format": "normalized-ndjson",
    "path": null,
    "manifest": null,
    "namespace": "rehearsal-001",
    "chunks": ["part-00001.ndjson", "part-00002.ndjson", "part-00003.ndjson"]
  },
  "limits": {
    "cap_bytes": 1048576,
    "max_transactions": 64,
    "max_events": 128,
    "max_line_bytes": 8388608
  },
  "authorization": {
    "kind": "synthetic-only",
    "approval_id": "synthetic-no-user-data",
    "approved_by": "repo-fixtures",
    "record": "Generated fixtures only."
  }
}
```

An **approved-shaped** run is the same profile with
`source.kind: "approved"`, an existing `source.path` directory, an existing
`source.manifest` whose parent is that directory, a required
`source.manifest_sha256` pin, `limits.cap_bytes`, and an authorization kind of
`"approved"` or `"synthetic-approved-shape"`. It also needs `--signoff FILE`
whose trimmed content equals `authorization.approval_id`.

```json
{
  "source": {
    "kind": "approved",
    "format": "normalized-ndjson",
    "path": "/tmp/opencode/example-export",
    "manifest": "/tmp/opencode/example-export/manifest.json",
    "manifest_sha256": "<64 lowercase hex>",
    "namespace": "rehearsal-approved-001",
    "chunks": ["part-00001.ndjson", "part-00002.ndjson", "part-00003.ndjson"]
  },
  "authorization": {
    "kind": "synthetic-approved-shape",
    "approval_id": "synthetic-approved-shape-no-user-data",
    "approved_by": "repo-fixtures",
    "record": "Explicitly synthetic approved-shaped rehearsal. No owner export or real authorization."
  }
}
```

`"synthetic-approved-shape"` is an explicit statement that the export is a
disposable synthetic shape, not owner data and not a real authorization. A real
`"approved"` record is implemented but has **not** been run: no owner export,
authorization record, signoff or SLO was supplied. The manifest's chunk list and
order are the authority for an approved-shaped run; the profile's `chunks` field
is descriptive.

The rehearsal **does not build a mapping, split a source or write to it**; an
absent manifest or approval record is a refusal, not something to invent.

These inputs stay separate and must not be conflated:

- profile `limits.cap_bytes` — admitted total input bytes, checked from file
  lengths before any content read;
- `max_transactions`/`max_events` — rehearsal scope caps, checked on the
  independent inventory;
- `--show-lines` — observed rows echoed into the markdown preview only;
- `--signoff` — the explicit approval token for an approved-shaped profile;
- `--deadline-sec` — the inner process deadline and the outer launcher bound.

Independently of `cap_bytes`, the rehearsal refuses total input above a fixed
**64 MiB inventory bound**: it parses chunks into one pinned logical inventory
and never holds a full dataset in memory.

## Validation before content, paths and hashes

For approved-shaped profiles, the entry point performs these checks in order:

1. profile schema, source format, positive cap, rehearsal scope, authorization
   kind and matching signoff;
2. admission separation: the work path, profile and signoff must be outside the
   admitted source, and the source must be outside the work path;
3. manifest binding: the manifest is a regular non-symlink file in the admitted
   source directory, within 64 MiB, and its streamed SHA-256 must equal the
   required `source.manifest_sha256` pin;
4. every manifest chunk name must be a flat `.ndjson` basename (ASCII letters,
   digits, `.`, `-`, `_`, at most 200 bytes), each resolved file must be a
   regular non-symlink file whose expanded parent is the admitted source, and
   each actual size must equal the declared size (1..=128 MiB);
5. total input and manifest/declared caps must pass using metadata only.

Only then does a full run atomically reserve a fresh work directory (`mkdir`
create-new, mode `0700`), create private subdirectories, build a synthetic
export if needed, and stream SHA-256 over every chunk to verify its declared
digest. A traversal name, a symlink/FIFO/device chunk, a size mismatch or an
unpinned/changed manifest is refused before chunk content is hashed. The
existing importer remains the authority for its own `O_NOFOLLOW` spool opening;
the rehearsal does not override it.

Hashes are streamed with `sha256sum` (source chunks, manifest copies and the raw
backup payload); no whole backup or store payload is read into memory to hash
it. Backup verification remains a separate CLI invocation; the package payload
is independently hashed and a truncated package copy is used as a negative
control.

## Deadline enforcement

A declared deadline is not only checked after the fact. Run every rehearsal
through `tools/import-rehearsal-bounded.nu`, which wraps the entry point in GNU
`timeout`:

```sh
nu tools/import-rehearsal-bounded.nu --work DIR --deadline-sec N ...
```

The whole process is bounded by `N` plus a 5 s `SIGTERM`/`SIGKILL` grace. If the
bound expires, the launcher kills the child, prints a `deadline_exceeded` JSON
refusal and exits 1. The launcher reserves a fresh private `DIR.bounded-logs/`
for child stdout and stderr. It refuses existing work or log directories
without overwriting their evidence. Child refusals and their JSON are
re-emitted unchanged with child logs preserved.
The inner `--deadline-sec` check remains as an ex-post assertion in the summary.
`tools/import-rehearsal-tests.nu` exercises the launcher, including a 1 s bound
that is actually killed.

## Commands

```sh
direnv reload
cargo build --release --locked -p qoredb-cli --bin qoredb --bin qoredb-import-plan

nu tools/import-rehearsal-tests.nu

nu tools/import-rehearsal-bounded.nu \
  --work /tmp/opencode/qoredb-import-rehearsal.1 \
  --deadline-sec 300 --show-lines 5
```

Use [the campaign receipt](campaign.md#record-rehearsal-evidence)
to record a completed packet in the goal archive. This checks the reports for
agreement; it does not replace independent `verify` and restore.

`--work` must be a **fresh** path. The entry point refuses an existing work area
and reserves the path atomically; it never resets or reuses one. It creates
`cursor/`, `negative/` and `evidence/` mode `0700`; `source/` (synthetic only),
`store/`, `backup/` and `restore/` are fresh and created by the rehearsal or the
operator commands. The cursor directory is private (`cursor.json` mode `0600`)
and is outside both store and source.

Synthetic runs copy fixture chunks into a private export, make them `0444`, make
the source directory `0555` and run `qoredb-import-plan` to produce the explicit
`manifest.json`. Approved-shaped runs use their pinned manifest unchanged and
never copy, rewrite or create anything in the admitted source.

## What the rehearsal actually does

1. Validates authorization, format, caps, path separation, manifest pin and
   chunk metadata, then records an authorization document with the profile
   digest.
2. Atomically reserves the work path, creates private directories, and prepares
   a synthetic export when the profile is synthetic.
3. Binds chunks to the source/manifest, checks sizes and caps, streams SHA-256
   over each chunk, and records the exact verification.
4. Runs `qoredb source-check` on every chunk and parses the NDJSON **in the
   rehearsal itself** to build a pinned inventory: physical and blank lines,
   explicit and generated request IDs, transactions, events, puts/deletes/
   restores, multi-mutation transactions, per-entity version chains, predecessor
   and prior-live links, live entities, logical payload bytes and effective-time
   expectations.
5. Refuses when the inventory exceeds `max_transactions`/`max_events`.
6. Initializes a new store, runs `qoredb import ... --start --limit N` to stop
   mid-chunk, then resumes without `--start` to `complete`; requires zero
   replays and exact sequence continuation.
7. Reads `status`, paged `feed`/`history`/`range`, `audit` and point reads and
   reconciles them with the pinned inventory, including generated IDs, delete
   tombstones, multi-mutation ordinal shape, intra-history and effective-time
   points.
8. Backs up, hashes the package payload with a stream, runs a separate
   `qoredb verify`, restores to a fresh path, rechecks the same inventory on the
   restored store, and compares store identity, counters and a canonical feed
   digest across expected/live/restored.
9. Runs negative guards: populated cursor reuse; same-length byte tamper;
   missing chunk; truncated package; altered expected inventory; profiles missing
   format/cap/authorization; existing work area. Tamper/missing guards operate on
   a **fresh disposable synthetic fixture export**, never on the admitted source.
10. Re-hashes the source, re-checks its sizes/modes, records `st_size`,
    `st_blocks * 512`, per-phase wall time and the deadline verdict.

`summary.source.dir` is the admitted `source.path` for approved-shaped runs and
the private `work/source` export for synthetic runs.

## Fixtures

`fixtures/import-rehearsal/` contains three normalized NDJSON chunks and an
explicit order file:

| Chunk | Physical lines | Transactions |
|---|---:|---:|
| `part-00001.ndjson` | 6 | 6 |
| `part-00002.ndjson` (starts with a blank line) | 7 | 6 |
| `part-00003.ndjson` | 4 | 4 |

Together: **16 transactions, 22 events, 10 entities, 15 puts, 5 deletes,
2 restores, 4 multi-mutation transactions, 1 blank line, 1 generated request
ID, 15 explicit IDs, 237 logical payload bytes**. The data includes
intra-history put/delete/restore chains, a multi-mutation delete, non-ASCII
payload bytes, absent and late event times, and one line with no `request_id`
(identity `rehearsal-001/0/5`). `tools/import-rehearsal-tests.nu` pins these
counts and the canonical fixture digest
`fbc32e441cdd9a8a26b21d9abe5f3e2ee507217382f7d0dce55c8606bd926178` and
exercises the refusal, rejection and deadline paths.

## First rehearsal (archived, unchanged)

Run 2026-12-11 with the release CLI, `--deadline-sec 300 --show-lines 5`:

```text
nu tools/import-rehearsal.nu --work /tmp/opencode/qoredb-import-rehearsal.15 \
  --deadline-sec 300 --show-lines 5
verdict pass, 147/147 checks, 4273.743065 ms
```

| Observed | Value |
|---|---|
| Source | 2,710 bytes, 3 chunks; manifest SHA-256 `9fc660a8eb617b85b3e05c9a74d0b2c8f417f9559c80c7012bfcbdef82192bb3` |
| Import | `--start --limit 8`: 8 committed, `in_progress`; resume: 8 committed, 0 replayed, `complete` |
| Retained store | head 16, events 22, logical payload 237, stored frame bytes 6,766 |
| Store file | 1,056,768 bytes; 122,880 allocated (`st_blocks * 512`) |
| Backup package | payload 1,056,768 physical bytes, SHA-256 `f9b7acb1323dbcf0ee38fe34540d8c3fbd206f0a0f85f1a49522040fcd40495a`; separate verify agreed |
| Restore | same store identity, head 16, events 22, logical 237 |
| Canonical feed | expected = live = restored = `fbc32e44…926178` |
| Phase times | preflight 14.8 ms, manifest 5.4, init 81.7, import-start 221.1, import-resume 193.2, observe 1373.2, backup 62.9, verify 3.0, restore+recheck 1796.1, guards 467.7 |

Store identity and the backup digest are per-run values (the store ID is random
per created store); the canonical digest and logical counts are fixture-stable.
Evidence for that run is in
`/tmp/opencode/qoredb-import-rehearsal.15/evidence/`:
`summary.json`, `checks.json`, `authorization.json`, `expected-inventory.json`,
`source-checks.json`, `source-identity-before/after.json`, `import-start.json`,
`import-resume.json`, `observed-live.json`, `observed-restored.json`,
`backup.json`, `verify.json`, `restore.json`, `sizes.json`, `guards.json` and
`rehearsal.md`. These scratch paths are disposable, not an archive guarantee.

## Finalized bounded runs (2026-12-11)

Both runs used `tools/import-rehearsal-bounded.nu`, fresh work paths and release
binaries. Evidence and hashes are mirrored under
`/tmp/opencode/qoredb-import-rehearsal-archive/` (`archive.json`,
`synthetic-summary.json`, `approved-shaped-summary.json`,
`approved-shaped-setup.json`, both `checks.json` copies).

### Synthetic default

```text
nu tools/import-rehearsal-bounded.nu \
  --work /tmp/opencode/qoredb-import-rehearsal-final-synthetic \
  --deadline-sec 300 --show-lines 5
verdict pass, 149/149 checks, 1764.892593 ms
```

| Observed | Value |
|---|---|
| Source | `/tmp/opencode/qoredb-import-rehearsal-final-synthetic/source`, 2,710 bytes, 3 chunks |
| Manifest | SHA-256 `9fc660a8eb617b85b3e05c9a74d0b2c8f417f9559c80c7012bfcbdef82192bb3`, 421 bytes |
| Chunk hashes | `4734aa3e304c7a74dca26219b2d3df12d6498becd554f9d80e9af89b95c7f9b2` (995), `6bd25029005574d666f4d80dc52cbe56c52f16a7f684b217ce8ec896531d828e` (1002), `67564bde4e81eb7fe85508f0a926668aa80ddacdc39b96c455ad712c338db07b` (713) |
| Import | start 8 committed/in_progress; resume 8 committed/0 replayed/complete |
| Retained | head 16, events 22, logical 237, stored frame bytes 6,830 |
| Backup | 1,056,768 physical bytes, SHA-256 `155398986723edbe568119eb80b357e9d33c302859096ec7d9921cc978c8b6c1`; verify agreed |
| Restore | same store identity, head 16, events 22, logical 237 |
| Canonical feed | expected = live = restored = `fbc32e44…926178` |
| Sizes | store 1,056,768 / 122,880 allocated; restore 1,056,768 / 1,056,768; cursor 537 / 4,096 and mode 0600 |
| Phase times | source-resolve 23.7 ms, hash 18.8, source-check+inventory 7.2, init 42.6, import-start 83.3, import-resume 78.3, observe 529.8, backup 61.3, verify 2.8, restore+recheck 567.0, guards 294.0 |

### Approved-shaped synthetic

Fresh export copied from the fixtures, made read-only (`0555` directory,
`0444` chunks/manifest), with manifest pin
`088687fc57db33295799a46a12275760b3868f1aa19187b79d3fc2a6c1ad10c8` and explicit
synthetic signoff token `synthetic-approved-shape-no-user-data`:

```text
nu tools/import-rehearsal-bounded.nu \
  --work /tmp/opencode/qoredb-import-rehearsal-final-approved/work \
  --profile /tmp/opencode/qoredb-import-rehearsal-final-approved/profile.json \
  --signoff /tmp/opencode/qoredb-import-rehearsal-final-approved/signoff.txt \
  --deadline-sec 300 --show-lines 5
verdict pass, 149/149 checks, 1624.526286 ms
```

| Observed | Value |
|---|---|
| Source | `/tmp/opencode/qoredb-import-rehearsal-final-approved/source`; `summary.source.dir` equals this admitted path |
| Profile | `kind: approved`, `synthetic_only: true`, `authorization_kind: synthetic-approved-shape` (never a real authorization) |
| Manifest | SHA-256 `088687fc57db33295799a46a12275760b3868f1aa19187b79d3fc2a6c1ad10c8`, 432 bytes; pinned digest equal |
| Chunk hashes | same three fixture hashes and sizes as above |
| Import | start 8 committed/in_progress; resume 8 committed/0 replayed/complete |
| Retained | head 16, events 22, logical 237, stored frame bytes 6,809 |
| Backup | 1,056,768 physical bytes, SHA-256 `f8b9d3154602310dfc5a489d898351955aba4ced9c977cefdd3e4f8597971455`; verify agreed |
| Restore | same store identity, head 16, events 22, logical 237 |
| Canonical feed | expected = live = restored = `6ec1cfcd1f8e05eaacc3802ba20c968a6b4114034c1f5ef3cae7c3eb4ecb67df` |
| Source read-only | identity before/after equal; directory `0555`, files `0444`; source unchanged check passed |
| Sizes | store 1,056,768 / 122,880 allocated; restore 1,056,768 / 1,056,768; cursor 548 / 4,096 and mode 0600 |
| Phase times | source-resolve 0.1 ms, hash 6.6, source-check+inventory 8.7, init 44.0, import-start 78.8, import-resume 65.8, observe 506.2, backup 38.5, verify 2.8, restore+recheck 518.7, guards 292.5 |

The approved-shaped canonical digest differs from the synthetic default because
the manifest namespace is `rehearsal-approved-final`, changing the generated
request ID for the one line without an explicit ID.

## Malicious/rejection controls

`tools/import-rehearsal-tests.nu` additionally runs fresh approved-shaped
profiles whose export is a disposable synthetic copy:

- `../escape.ndjson` chunk name: refused `chunk_path_invalid` with **no work
  area created**;
- a chunk path that is a symlink to a mode-`0000` file: refused
  `chunk_not_regular` with **no work area created**, so the target could not have
  been opened;
- a same-length chunk byte change after manifest pinning: refused
  `chunk_digest_mismatch`; evidence contains only `authorization.json` and the
  manifest copy, with no source-check, inventory, store or import artifacts;
- a 1 s bounded run: launcher returns `deadline_exceeded`, logs preserved.

## What it establishes and what it does not

Established for these fixtures and explicitly synthetic shapes: the independent
inventory and canonical digest agree with the committed store and a restored
copy; interrupted and resumed imports keep stable identities and add no replay;
delete, multi-mutation and intra-history shapes are retained and readable;
manifest pins, flat/non-symlink/bounded chunk validation, caps-before-content,
atomic work reservation, streamed payload hashing and a separate `verify`
(read-back, truncated-copy refusal) behave as declared; refusals happen before
commits; and the admitted read-only source remains unchanged.

Not established: any real dataset, multi-PB capacity, representative
transaction/key/late-event distributions, physical or device I/O, power-loss or
media durability, sustained throughput, latency/SLO bounds, or an authenticated
source. `allocated` is filesystem block accounting, not device traffic.

The rehearsal's 64 MiB inventory bound is not a scaled model of a multi-PB
import or backup. See [resumable chunk import](import.md) for its separate
per-manifest limit.

Real qualification remains blocked on the owner's authorized read-only export,
pinned real manifest/mapping, authorization record and signoff, multi-PB
volume/restore space budget, declared thresholds/SLO and hardware envelope, as
described in [the multi-PB baseline](baseline-multipb.md). None was supplied;
no owner export or real authorization was read or implied.
