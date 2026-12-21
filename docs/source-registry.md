# Source registry and production feedback

**QoreDB Labs (`qoredb-labs`) registers source. The separate QoreDB
project (`qoredb`) builds and releases it.** The handoff is a commit and
an independently pinned record, not another copy of the code. The
[reference release process](production-releases.md) describes production
checks for one Linux node.
See [the paired project check](handoff.md) for ongoing impact review,
major notices and cross-project history anchors.

P001 is source pin `c181e9f161d259aa098753f100d69564c405450dcc091ef028809484f677635b` for revision `05d236057dd7b16a537d02e0b50945ea3f3e03ca` (version `0.1.0`, 2,811 files) in [registry/00000001.json](../registry/00000001.json).

## Two journals and authoritative metadata

- **Labs source registry** (`registry/`; workspace metadata `source-registry = "registry"`): schema `qoredb-labs/source-registry/v1`. Each numbered entry `00000001.json`… holds `name` and `source`: exact 40-hex lowercase `revision`, `version`, `tree_sha256`, `lock_sha256`, `manifest_sha256`, `verification_sha256` and `files`. Source names (case-insensitive) and revisions are unique.
- **Production history** (separate owner directory, disjoint from and not nested with the Labs registry): schema `qoredb/production-history/v1`; each entry wraps one `qoredb/production-event/v1` event with `installation`, `release`, `source_sha256`, `at_unix_seconds`, `evidence_sha256` and typed `action`.
- Both are append-only journals of **typed metadata and digests only**: no code, commands, secrets or raw logs. Local evidence stays outside the journals; only its SHA-256 enters the event. Every record is owner-written, numbered sequentially and chained by `previous_sha256`; fields are schema-checked with unknown fields rejected.

Keep the registry in Labs version control, **after** the commit it describes.
Retain that exact commit in the repository: a hash cannot recover a pruned
object. Do not rewrite registered revisions. Production needs a trusted
local copy of both the registry and the history containing the commit.
Its build checkout can be older than the registry, as it is for P001.
Use repository permissions and independent approval records to control
who can write each history. Give consumers read-only copies. There is no
network synchronization, authentication, signing or execution of commands
from entries. Hashes bind bytes, not their author's identity or truth.

`verify-source` reads an explicit local workspace root with a trusted
`jj --ignore-working-copy`. It rejects aliases, missing or conflicted commits,
unexpected product manifests and unsupported file types. It does **not**
check the working tree or attest to a build. For the VCS format used here:

* `tree_sha256` hashes the sorted UTF-8 inventory, one row per regular file:
  `path<TAB>file<TAB>0-or-1<TAB>40-hex-object-ID<LF>`. Sort by full
  repository-relative path, with `1` for executable. The input records use
  NUL separators; paths containing control characters are rejected. Limit:
  200,000 files and 16 MiB of listing output.
* `lock_sha256`, `manifest_sha256` and `verification_sha256` hash the
  committed bytes of `Cargo.lock`, `Cargo.toml` and `docs/verification.md`,
  respectively. Each text input is at most 4 MiB. The numeric workspace
  version is distinct from the owner's release ID.

## Pins, heads and incremental reads

1. **Source pin**: SHA-256 of the entire raw numbered registry JSON file, including its trailing newline. The feed also lists each entry's `sha256` (same raw-entry digest). P001 above is such a pin, not the commit ID.
2. **Event pin (`--sha256`)**: SHA-256 of the exact input production-event JSON bytes, including whatever trailing newline the file has; changing one byte rejects the record. **Evidence pin (`evidence_sha256`)**: SHA-256 of local evidence bytes. `--evidence` must name a regular non-symlink, non-whitespace file up to 4 MiB whose digest matches the event; event files are regular non-symlink up to 64 KiB. Evidence digests must be unique across history and differ from the event's source pin.
3. **Journal head / entry pin**: SHA-256 of the entire persisted numbered JSON file, including trailing newline. `record-release` returns the new history `head`; `sources.head` / `events.head` are the latest such digests. `empty` starts a journal. A read of a missing directory fails; it never creates one.

`release-registry --since SOURCE_HEAD` treats `SOURCE_HEAD` as a **previous source journal head**; `--since-event EVENT_HEAD` treats `EVENT_HEAD` as a **previous event journal head** (or `"empty"` to return everything). These are not evidence digests and are not input event-file digests. A pinned anchor must be an exact prefix entry in the current journal; otherwise the read fails `pinned history is not a prefix; check for truncation or divergence`. Filtered reads still validate the whole chain and return full `total`, full `head` and full reconstructed production state; `--since-event` requires `--history`, while `--since` works with registry-only discovery. Read-only output has `deployment_authorized: false` and `events`/`production` null without `--history`.

## Exact production transitions

Use a separate history per installation. Times are positive, non-decreasing
Unix seconds. Identifiers are 1–120 ASCII letters, digits, dots, hyphens
or underscores, excluding `.` and `..`. The release ID `offline` is
reserved. Every action on a release must reference its original source pin.

- `built`: creates a new release ID for a registered source; `production_revision` is a nonzero 40-hex lowercase ID, `binary_sha256` a nonzero digest distinct from evidence and source. A release ID can never be rebuilt or rebound.
- `reviewed`: requires an existing build and same source, not rolled back; stores outcome (`eligible_for_review`, `incomplete`, `refuted`), clears approval; `eligible_for_review` is rejected with open regressions.
- `approved`: requires current `eligible_for_review`, no open regressions, not rolled back, no prior approval; records `approval_sha256 = evidence_sha256`.
- `deployed`: requires an approved release that is not active or in the predecessor list. The previous active release becomes its predecessor.
- `rolled_back`: only the active release may roll back. Mark it rolled back and clear review/approval. `to` must be `offline` (clear active/predecessors) or the immediate predecessor, which must still be approved. Do not skip an unsafe predecessor.
- `regression`: opens `case` on an existing release, records its evidence pin and invalidates review/approval; duplicate open cases are rejected.
- `resolved`: closes an open case and invalidates review/approval; resolution never reinstates approval—fresh review and approval are required.

These actions describe **reported facts**, not permissions or commands.
A regression does not automatically stop the active installation. The
owner must act. `record-release` returns `record_only: true` and
`deployment_authorized: false`. Its `evidence_check` distinguishes:

* `external_pin_only`: an independent owner's document or observation.
  Only its byte hash was checked. Review its provenance and applicability
  separately. This allows the owner to qualify against its own requirements.
* `manifest_binding`: the owner's v2 `manifest.json` matches the `built`
  event's release, binary and Labs source.
* `review_binding`: v2 `verify-release --json` matches the `reviewed`
  outcome, recorded manifest and build. This checks references, not a
  second run of the field tests. Do not use a stage receipt, v1 packet
  or Labs metadata as approval. Retain the evidence in production.

## Operator workflow

Placeholders are explicit: `LABS_ROOT` is the current Labs checkout root, and `OWNER_HISTORY` is the production project's own history directory outside `LABS_ROOT/registry` (illustrative paths: `/srv/qoredb-labs` and `/srv/qoredb/registry/production-history`). Commands work unchanged in Nushell and Bash. Build the CLI from the **current Labs tool**, not an older P001 binary or package:

```sh
cargo build --locked --release --manifest-path LABS_ROOT/Cargo.toml -p qoredb-goals --bin qoredb-goals
LABS_ROOT/target/release/qoredb-goals release-registry --registry LABS_ROOT/registry --json
LABS_ROOT/target/release/qoredb-goals verify-source --repo LABS_ROOT --registry LABS_ROOT/registry --sha256 c181e9f161d259aa098753f100d69564c405450dcc091ef028809484f677635b --json
```

1. **Register a new immutable source** after committing the reviewed revision with no unresolved conflicts. Substitute a full lowercase 40-hex `NEW_REVISION`, a new `NEW_NAME`, and `SOURCE_HEAD` from the discovery output (`sources.head`, or `empty` for a fresh registry). Keep the returned `source_sha256`; verify it by re-reading the same revision. Registration never edits existing entries.

```sh
LABS_ROOT/target/release/qoredb-goals register-source --repo LABS_ROOT --registry LABS_ROOT/registry --name NEW_NAME --revision NEW_REVISION --head SOURCE_HEAD --json
LABS_ROOT/target/release/qoredb-goals verify-source --repo LABS_ROOT --registry LABS_ROOT/registry --sha256 NEW_SOURCE_PIN --json
```

2. **Record a build** in the owner's history. Replace the placeholders
and illustrative timestamp. `production_revision` is the owner's build
recipe commit, **not** a second field for the Labs commit. Set
`evidence_sha256` to the hash of `EVIDENCE_FILE` before hashing
`EVENT_JSON`. Use the previous `events.head` for `HISTORY_HEAD` (`empty`
for a new history) and retain the returned head.

```json
{
  "schema": "qoredb/production-event/v1",
  "installation": "INSTALLATION_ID",
  "release": "RELEASE_ID",
  "source_sha256": "SOURCE_PIN",
  "at_unix_seconds": 1797854400,
  "evidence_sha256": "EVIDENCE_SHA256",
  "action": {
    "kind": "built",
    "production_revision": "PRODUCTION_REVISION_40",
    "binary_sha256": "BINARY_SHA256"
  }
}
```

```sh
sha256sum EVENT_JSON EVIDENCE_FILE
LABS_ROOT/target/release/qoredb-goals record-release --registry LABS_ROOT/registry --history OWNER_HISTORY --head HISTORY_HEAD --event EVENT_JSON --sha256 EVENT_SHA256 --evidence EVIDENCE_FILE --json
```

For a subsequent review, replace `action` with, for example,
`{"kind":"reviewed","outcome":"incomplete"}`. For an incident use
`{"kind":"regression","case":"CASE_ID"}`. Supply a new observation,
timestamp, evidence digest, event digest and prior head each time.

3. **Feed findings back into Labs** using the owner's read-only metadata
and previous journal heads. Check `production.releases` for open cases
and `events.entries` for changes. Reproduce a case independently with
authorized data. Never put credentials, customer identifiers or raw
workloads in these labels. Resolving a case is a production decision.

```sh
LABS_ROOT/target/release/qoredb-goals release-registry --registry LABS_ROOT/registry --history OWNER_HISTORY --json
LABS_ROOT/target/release/qoredb-goals release-registry --registry LABS_ROOT/registry --history OWNER_HISTORY --since SOURCE_HEAD --since-event HISTORY_HEAD --json
```

## Safety and competing heads

Journal directories must be real non-symlink directories; entries must be regular, non-hardlinked, contiguous `%08d.json` files without extras, each newline-terminated and byte-exact canonical JSON within 64 KiB/entry, 4,096 entries and 16 MiB total. Schema, sequence, predecessor and canonical bytes are checked on every read/write. Reads take a shared lock and recheck file/directory identity; writes take a non-blocking exclusive lock, require exact `--head` (otherwise `head mismatch`), write a synced temporary file, `renameat` no-replace and sync the directory. Existing entries are never overwritten; a failed publish can report an uncertain state—inspect before retrying. A new directory is created only for expected `empty` head and fails if another writer creates it first.

On contention, re-read the head and revalidate. Never blindly replay an
uncertain write, edit numbered files or merge divergent copies. Preserve
trusted heads independently: **unanchored reads cannot detect removal of
a valid suffix or replacement by another internally consistent history**.
Keep the directories disjoint; `record-release` rejects overlap or nesting
in either direction.
