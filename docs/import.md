# Durable resumable chunk import

`qoredb import` is the operator path for importing a fixed, pre-hashed set of
normalized NDJSON chunks. It refuses untrusted or changed bytes before the first
line of a chunk reaches the store, checkpoints progress only after a durable
engine receipt, and never re-reads a completed chunk.

```text
qoredb import ROOT MANIFEST CURSOR_DIR [--start] [--limit N]
```

- `ROOT` - an existing QoreDB store directory (`store.qdb`).
- `MANIFEST` - a `qoredb.import/v1` JSON manifest. Its parent directory is the
  trusted source directory.
- `CURSOR_DIR` - a private operator directory for the durable cursor and the
  disposable spool. It must be a real directory with no group/other permission
  bits (`0700`), and it must not overlap `ROOT` or the source directory.
- `--start` - initialize a fresh cursor. `CURSOR_DIR` must contain no cursor
  state (`cursor.json`, a cursor temp file, or an owned spool); it never
  replaces or repairs existing state. To restart, use a different fresh
  directory.
- `--limit N` - stop after at most `N` *new* transactions in this invocation.
  Replays do not consume the limit. The default is unlimited.

The command writes one JSON summary to stdout and progress lines to stderr. It
exits 0 for `complete` and for `in_progress` (a limit stop), and 1 for a refusal
or failure. Usage errors exit 2 without a summary.

## Manifest schema (fixed v1)

```json
{
  "schema": "qoredb.import/v1",
  "namespace": "orders-2026-01",
  "chunks": [
    {"file": "000001.ndjson", "bytes": 134217728, "sha256": "0123...cdef"},
    {"file": "000002.ndjson", "bytes": 1048576, "sha256": "89ab...0123"}
  ]
}
```

- `schema` is exactly `qoredb.import/v1`.
- `namespace` is 1..=64 bytes of ASCII letters, digits, `-` and `_`.
- `chunks` preserves manifest order. Each entry has exactly:
  - `file`: a plain basename (no `/`, not `.` or `..`), ASCII letters, digits,
    `.`, `-`, `_`, ending in `.ndjson`, at most 200 bytes. Basenames are unique.
  - `bytes`: an unsigned integer, at most 128 MiB per chunk.
  - `sha256`: exactly 64 lowercase hexadecimal characters.
- At most 131072 chunks and at most 16 TiB (binary) of total declared raw
  chunk bytes. These bounds multiply exactly: 128 MiB x 131072 = 16 TiB. The
  manifest itself is capped at 64 MiB. A declared 10 TB raw sequence fits
  without large files, but that is local metadata coverage, not PB evidence.
  Even 2 PB of **raw input** would require at least 114 manifests. The
  [multi-PB baseline](baseline-multipb.md) instead counts **retained logical
  payload**, not declared bytes.
- Unknown fields, duplicate JSON keys, floats, negative numbers, uppercase
  digests and path escapes are rejected before any chunk is opened.

Chunk order and basenames are part of the request-ID identity. Do not reorder,
rename or insert chunks for an existing cursor; the cursor also stores the raw
manifest SHA-256, so any byte change is refused until a fresh cursor directory
is used.

## Source directory assumptions

The manifest's parent directory is held open as a directory file descriptor.
`file` is opened relative to it with `O_NOFOLLOW | O_NONBLOCK`, and the opened
object must be a regular file. Symbolic links, FIFOs, device files and
directories are refused. Chunks must be flat children of that directory.

The importer never writes to the source. It copies each active chunk into its
own private spool and computes SHA-256 over the bytes as they are copied. The
declared size and digest must both match before even the first line of that
chunk is parsed or committed. Parsing always reads the verified spool copy, not
the mutable source. A source that changes after the copy is irrelevant; a source
that changes during the copy fails the size/digest check. The source is trusted
only for being the operator-named input, not authenticated.

Blank lines are allowed and counted as physical lines. A UTF-8 BOM at the start
of a line is stripped, as in `qoredb ingest`. Lines are held to at most 8 MiB
(`MAX_LINE_BYTES`); an oversized line refuses the run rather than being skipped.
Each non-blank line is parsed with the strict `parse_request` used by `ingest`.

If a line has no `request_id`, the stable generated ID is:

```text
{namespace}/{chunk_index}/{physical_line}
```

`chunk_index` is 0-based manifest order; `physical_line` is 1-based within the
chunk and includes blank lines. Explicit IDs are used verbatim. Both forms are
stable across runs, so a lost-acknowledgement window replays exact requests.

## Verification, spooling and memory

For every chunk that is actually started:

1. The source is opened and checked to be a regular file no larger than its
   declared size.
2. Available space on the cursor filesystem is checked against the declared
   chunk size plus a 16 MiB reserve.
3. The bytes are copied into `CURSOR_DIR/qoredb-import-spool-*` (created with
   `O_EXCL`, mode `0600`) while a SHA-256 is computed.
4. The copied byte count and digest must equal the manifest entry. Only then is
   the offset validated and parsing started.

Only one spool exists at a time. Spool files are removed when a chunk completes,
when the run exits, and at the start of the next run. Cleanup only removes
files with the importer's own prefix inside its private directory; unknown
operator files are left alone. The spool is disposable and is never trusted
across runs.

Memory is bounded by one 8 MiB line buffer, one 64 KiB copy buffer, the parsed
manifest (64 MiB cap) and the engine's own bounded pages. Declared raw bytes
are bounded per manifest; the importer does not provide a cross-manifest
cursor or certify aggregate capacity.

### Raw bytes versus logical payload

The manifest `bytes` and the summary's `bytes.declared_raw_*` are **raw source
bytes**: the exact size and SHA-256 of the NDJSON chunk, including JSON framing,
request IDs, entity names and tombstone reasons. They are what is verified on
the spool before parsing.

The engine's `store_logical_payload_*` counters are **logical payload bytes**:
the cumulative sum of `put` and `restore` payload strings for the transactions
this invocation committed. JSON framing, request IDs, mutation metadata and
`delete` reasons are excluded. The summary reports before, after, delta and the
independently accumulated `logical_payload_committed`, and the final store check
requires the observed logical delta to match the new commits. A replayed
lost-ACK window changes neither counter.

Completed chunks (index below the cursor's `chunk_index`) are never opened,
hashed or parsed again. Their source files may be modified or removed between
runs; a resume still succeeds. Only the active, incomplete chunk is re-copied
and re-hashed on resume.

## Cursor directory and checkpoint

`CURSOR_DIR` contains:

- `cursor.json` - the durable checkpoint.
- `lock` - an advisory `flock` file.
- temporary spool files while a chunk is active.

The directory is created mode `0700` if absent. An existing directory must
already be a real directory with no group/other permission bits, and must not be
inside or contain `ROOT` or the source directory. A second process using the
same cursor directory is refused by a non-blocking exclusive lock.

`cursor.json` is strict JSON with this shape (unknown fields and duplicate keys
are refused):

```json
{
  "schema": "qoredb.import-cursor/v1",
  "manifest_sha256": "<64 hex, raw manifest bytes>",
  "manifest_bytes": 1234,
  "namespace": "orders-2026-01",
  "store_id": "<32 hex>",
  "chunk_count": 2,
  "chunk_index": 1,
  "byte_offset": 7134,
  "physical_line": 87,
  "ack_head": 3120,
  "ack_events": 4011,
  "last_request_id": "orders-2026-01/0/87",
  "last_receipt_digest": "<64 hex>",
  "state_checksum": "<64 hex>",
  "status": "in_progress"
}
```

- `byte_offset` is the next unread byte in the active chunk; it must be zero or
  follow a newline. `physical_line` counts all physical lines consumed in that
  chunk. `status` is `in_progress` or `done`.
- `ack_head` / `ack_events` describe this importer's durably acknowledged store
  prefix. `last_request_id` is the request ID of the transaction at `ack_head`.
- `last_receipt_digest` is a domain-separated SHA-256 of the transaction the
  engine feed decoded at exactly `ack_head`: store ID, sequence, request ID and
  every event's ID, entity, event time, predecessor, prior-live and operation.
  This binds resume to the exact acknowledged receipt at its sequence, not only
  to a store ID or a minimum head. An older restored copy with the same store ID
  and an equal or larger head but different transaction content at `ack_head`
  is refused.
- `state_checksum` is SHA-256 over the serialized cursor fields with this field
  blanked. A parseable but corrupted cursor is refused instead of skipping
  lines. This is corruption detection for a trusted local owner, not
  authentication against a malicious writer.

The cursor is replaced atomically: write a private temp file, `fsync` it,
`rename` it over `cursor.json`, then `fsync` the directory. A checkpoint is
written only after the engine returned `Ok` from a durable commit (or after a
line that performs no commit, such as a blank line). It is never advanced over a
line whose outcome is unknown.

Checkpoints occur:

- after every 1024 physical lines or 1 MiB consumed in a chunk;
- at every chunk boundary;
- when `--limit` stops the run;
- never on a parse, conflict or commit error.

At most 4096 unacknowledged transactions and one checkpoint window
(`CHECKPOINT_BYTES + MAX_LINE_BYTES`, about 9 MiB) are accepted on resume, and
the unacknowledged prefix must physically fit in the active chunk's remaining
bytes.

## Resume checks and the lost-acknowledgement window

Without `--start`, an existing cursor is validated against the manifest and the
store:

- cursor schema, consistency and payload checksum;
- raw manifest SHA-256 and length, namespace and chunk count;
- store ID;
- `ack_head <= store.head`, `ack_events <= store.events`; if `ack_head` equals
  the observed head, the event count must match;
- the transaction at `ack_head`, read with the engine `feed` at a pinned cut,
  must have the stored request ID and receipt digest.

The store is opened with `Store::open_without_full_repair`; a store that needs a
full backend repair refuses the import until the operator runs `qoredb recover`.

If the store's head is ahead of the cursor, the run is a candidate lost-ACK
window (for example, a crash after a durable commit but before the cursor
replacement). Before replaying, the importer reads the next records from the
verified active chunk, feeds the ahead transactions at a pinned cut, and
requires each sequence and request content to match those next records. A
mismatch is refused (`lost_ack_conflict` / `lost_ack_unmatched`) because the
store may have been replaced or advanced by unrelated work. Replayed receipts
are counted as `replayed`, never as new data; the store head and event count do
not change.

Replayed receipts must continue the acknowledged sequence exactly; a receipt
that jumps backward or repeats an older transaction out of order is refused,
never treated as new data.

The store is expected to be advanced by this importer while a cursor is active.
An unrelated concurrent writer can grow the prefix and will be detected by the
bounded replay window or by the final store check, which refuses
(`store_inconsistent`) instead of claiming a prefix that is not this importer's.
This is a safety refusal, not data loss: already-acknowledged transactions stay
in the store and the cursor remains at its last durable checkpoint.

## `--start`, manifest changes and recovery

- `--start` writes a fresh cursor at chunk 0, offset 0, with `ack_head` set to
  the store's current head and the receipt identity of that head. It requires a
  directory with no cursor state: an existing `cursor.json` (valid or corrupt),
  a cursor temp file, or an owned spool makes it refuse (`cursor_present` or
  `cursor_interrupted`) and leaves every byte unchanged. It never resets,
  repairs or deletes existing cursor state.
- To restart, or to use a corrected manifest, pass a **new, empty** `CURSOR_DIR`
  with `--start`. The same namespace in the same store deduplicates by exact
  request ID, so already-committed transactions replay as `replayed` rather than
  duplicating data; all chunks must then be present and hash-correct.
- Without `--start`, a missing cursor is refused (`missing_cursor`).
- Any byte change to the manifest changes its raw fingerprint. A resume refuses
  (`manifest_changed`).
- A wrong chunk digest or size refuses before any data from that chunk is
  written. A parse/conflict/limit error stops without skipping lines. Earlier
  committed lines may be ahead of the persisted cursor; the next run replays
  them, which the engine deduplicates by exact request ID.
- A completed chunk's source may be omitted on a later resume. A fresh cursor
  directory with `--start` is a fresh import and does need all chunks.

## Output summary

The stdout JSON contains, among other fields (counters are per invocation; the
cursor is the cross-invocation record):

- `verdict`: `complete`, `in_progress` (limit stop) or `refused`.
- `progress.committed`, `progress.replayed`, `progress.events_committed`,
  `progress.lines`, `progress.records`, `progress.replay_window`,
  `progress.replay_window_bytes`.
- `chunks.total`, `chunks.verified_this_run`, `chunks.completed_this_run`.
- `bytes.declared_raw_verified`, `bytes.declared_raw_spooled`,
  `bytes.store_logical_payload_before`, `bytes.store_logical_payload_after`,
  `bytes.store_logical_payload_delta`, `bytes.logical_payload_committed`, with a
  `distinction` note.
- `head_before`, `head_after`, `events_before`, `events_after`,
  `store_consistent`.
- `cursor` (in-memory working state) and `cursor_persisted` (last atomically
  written state). They differ when a run stops before its next checkpoint.
- `error.class` and `error.message` on refusal.
- `limits`, `assumptions` and `claim`, including the raw byte budget
  and the exclusion of capacity and retention qualification.

Progress lines use `{"progress": {...}}` with `phase` values
`chunk_verified`, `lost_ack_reconciled` and `checkpoint`.

## Crash model and what is proven

- A crash before a checkpoint leaves the cursor behind the store by at most one
  checkpoint window (1024 lines / 1 MiB within the active chunk). Resume
  re-verifies the active chunk, reconciles the store prefix against the chunk's
  next records, and replays exact request IDs.
- A crash during cursor replacement leaves either the old or the new cursor
  (rename is atomic) plus a disposable temp file. A resume removes the temp and
  uses the durable cursor. If a `--start` creation was interrupted before
  `cursor.json` existed, the directory fails closed (`cursor_interrupted`); use
  a new fresh directory.
- A crash while a spool is being written leaves only an owned spool file. A
  resume removes it; a fresh `--start` directory detects it and fails closed.
- A SIGKILL that lands inside a backend commit may leave the store requiring an
  explicit `qoredb recover`. The import then refuses until that operator action,
  after which it resumes from the last durable cursor. This is the engine's
  existing recovery contract; the import does not force a full repair.
- Verified: source bytes matching declared size and SHA-256 are what is parsed;
  completed chunks are not re-read; the acknowledged transaction at its exact
  sequence and content matches the cursor; replay of a lost-ACK window creates
  no new data; cursor and spool cleanup are scoped to owned files.
- Not proven here: multi-PB capacity, device durability under power loss beyond
  the engine's `Durability::Immediate` commits and directory `fsync`s, source authenticity,
  protection against a malicious local owner, or coordination with unrelated
  concurrent store writers.

## Operator commands

```sh
qoredb init ROOT
qoredb import ROOT source/manifest.json /var/lib/qoredb-import/orders-2026-01 \
  --start --limit 100000
qoredb import ROOT source/manifest.json /var/lib/qoredb-import/orders-2026-01
qoredb status ROOT
```

Run the first invocation once with `--start` in a fresh, empty `CURSOR_DIR`,
then repeat without `--start` until the summary reports `"verdict":"complete"`.
Keep `CURSOR_DIR` private and durable; it is the resume authority for this
import. Never reuse or reset a populated cursor directory: use a new fresh one
to start over.

## Verification in this repository

```sh
cargo test -p qoredb-cli --test import --test import_validation
cargo test -p qoredb-cli --lib import::
```

The integration suite covers valid chunks, stable generated IDs, limit/resume,
deterministic lost-ACK replay, SIGKILL plus explicit recovery, omitted completed
chunks, digest/size refusal before data, modified manifest/store refusal, strict
manifest caps (including a local metadata-only 10 TB declaration, an assertion
that one manifest cannot represent 2 PB, and 128 MiB/count controls),
symlink/FIFO refusal, cursor-directory privacy, missing cursor,
`--start` refusing existing or interrupted cursor state without changing bytes,
invalid-line refusal without skipping, request conflicts and cursor tamper
detection.
