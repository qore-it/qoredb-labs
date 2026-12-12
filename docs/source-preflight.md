# NDJSON source preflight

`qoredb source-check` is a **read-only structural preflight** of a caller-named,
normalized NDJSON source. It never opens a store, never writes the source, and
never uses an owner's data path. Use it on an approved copy before an import;
do not point it at a production authority or an old prototype directory.

```sh
qoredb source-check INPUT --max-bytes N
    [--max-line-bytes N] [--request-id-prefix PREFIX]
```

`INPUT` must be a named regular file. `-`/stdin is refused because a held
identity and a complete-file digest are part of the result. `--max-bytes` is
required and bounds both the source length and the bytes actually read.
`--max-line-bytes` is 1..=8 MiB and defaults to 8 MiB, the same portable line
bound as `ingest`. `--request-id-prefix` supplies stable IDs for lines without a
`request_id`, exactly as `ingest` does (`PREFIX/<physical line>`).

## What the check establishes

- **Same parser and guards as `ingest`.** Each non-blank line is decoded with the
  engine's typed schema: duplicate and unknown fields, an explicit `null` or
  non-string `request_id`, an empty `request_id`, malformed UTF-8, invalid JSON
  and engine shape violations are rejected. `CommitRequest::validate_shape()`
  checks the exact mutation bounds (1..=256 mutations, unique entities, ID and
  body limits, canonical request JSON at most 8 MiB) without reading store
  history. Supported operations are `put`, `delete` and `restore`.
- **A bounded stream.** The command holds one line at a time. Oversized lines are
  drained to the next newline without being materialized and counted.
- **A byte cap before reading.** For a regular file, a length greater than
  `--max-bytes` is refused from metadata, before any byte of content is read.
  The opened reader cannot read past the admitted length, even if the source
  grows within a single line.
- **Held-source identity.** Open the final path without following symlinks or
  blocking on a substituted pipe. Device, inode, length, mtime and ctime are
  compared across the named path and opened handle. A changed source is
  refused and its digest is not presented as a complete source digest.
- **An exact byte digest.** SHA-256 covers every raw byte consumed, in order:
  newlines, blank lines, UTF-8 BOMs, malformed records, drained oversized lines
  and a final line without a newline. The digest is complete only when the whole
  file was read, EOF was observed and the held source stayed unchanged.
- **Structural counts.** Lines, non-blank records, blank frames, valid records,
  parse failures, shape failures, oversized frames and invalid records are
  reported separately. Candidate transactions, candidate events and candidate
  logical payload bytes are counted from valid records only.

## What the check does not establish

`source-check` is not an import, a commit, a backup or a capacity result. In
particular it does **not** validate:

- duplicate `request_id` values across records, or a request ID that already
  binds different content in some store (`RequestConflict`);
- any existing store state, entity history, `restore` legality, or entity
  uniqueness across transactions;
- global retention, acknowledged durable work, replay behavior, or physical
  frame bytes;
- filesystem durability, sync behavior, crash recovery or multi-PB capacity.

Its result is structural evidence about the bytes read. `shape_valid` means
every non-blank record parsed and passed the engine's shape guard; it does not
mean those records will all commit. The operator run remains authoritative for
the effect, and the summary says so explicitly with a `claim` field.

`--max-bytes` is a caller-supplied bound for one input. A successful
preflight reads that input in full; it does not check a larger inventory.

The candidate numbers are **inputs**, not retained output:
`bytes.candidate_logical_payload` is the sum of live payload strings the engine
would account for (`delete` reasons are excluded), not a store size,
allocated-bytes estimate, or proof that those bytes were retained.

## Output

One JSON object is printed to stdout, whether the check passes, finds invalid
records, or refuses. Diagnostics for a failure also go to stderr. Exit status is
`0` for `shape_valid`, `2` for usage errors, and `1` for `refused` or `shape_invalid`.

```json
{"command":"source-check","input":"...","verdict":"shape_valid",
 "claim":"read-only structural preflight; not a retention, durability or capacity qualification",
 "limits":{"max_bytes":1000000,"max_line_bytes":8388608},
 "bytes":{"source":203,"read":203,"candidate_logical_payload":6},
 "frames":{"lines":2,"records":2,"blank":0,"valid":2,
           "malformed":0,"parse_failures":0,"shape_failures":0,
           "oversized":0,"invalid":0},
 "candidates":{"transactions":2,"events":2},
 "request_ids":{"explicit":2,"generated":0},
 "sha256":"d28d...a6c","input_complete":true,"sha256_complete":true,
 "source":{"regular_file":true,"stable":true,"changed":[]},
 "errors":[],"errors_reported":0,"errors_truncated":false,"refusal":null,
 "scope":{"validated":[...],"not_validated":[...]},
 "elapsed_ms":0}
```

Field meanings:

| Field | Meaning |
|---|---|
| `bytes.source` | Regular-file length observed before reading, or `null` |
| `bytes.read` | Exact bytes consumed; `0` when refused before reading |
| `bytes.candidate_logical_payload` | Live payload bytes in valid records |
| `frames.records` | Non-blank, newline-delimited frames (including oversized) |
| `frames.blank` | Whitespace-only frames skipped exactly as `ingest` skips them |
| `frames.parse_failures` | UTF-8/JSON/schema/request-ID decode failures |
| `frames.shape_failures` | Decoded requests rejected by `validate_shape` |
| `frames.oversized` | Frames drained for exceeding `--max-line-bytes` |
| `frames.invalid` | `parse_failures + shape_failures + oversized` |
| `sha256` | Lowercase hex digest of consumed bytes; `null` on refusal before opening a stream |
| `sha256_complete` | Admitted length consumed, bounded end observed, source unchanged |
| `source.stable` | Held identity and path identity did not change during the check |
| `refusal.class` | `cap_exceeded`, `not_regular_file`, `symlink_source`, `unreadable_source`, `source_replaced`, `read_error`, or `source_changed` |

`errors` is capped at 12 entries; `errors_truncated` notes further invalid
records. An error entry carries a physical line number, a structural class and a
message. Messages never echo a field value, request ID or payload, so a secret
placed in a malformed record is not copied into the report.

## Two files, same answer, different identity

Two sources that decode to the same requests have the same candidate counts and
payload bytes, but their SHA-256 values and `bytes.read` differ whenever their
raw bytes differ (spacing, key order, BOMs, trailing newline). That is
intentional: the digest identifies the **byte stream actually checked**, not a
canonical or logical form.

## Held-source limitation

The identity check is for ordinary changes while reading, not a sandbox or a
guarantee about any later import. Treat a successful check as a
statement about the bytes read by this process. For an import, pin an immutable
copy (or a source snapshot) and keep its digest with the operator run. A local
preflight on disposable fixtures is not evidence for the owner's multi-PB
dataset; see [the multi-PB baseline](baseline-multipb.md) for the inputs a real
joint qualification of the nine product goals over one whole domain's
authoritative history still needs.
