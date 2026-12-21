# Single-node release field evidence

Companion to the [release process](../production-releases.md).
Profile `qoredb.single-node.v1`,
domain `qoredb.single-node`, gate `qoredb.single-node.v1`; separate from
[multi-PB qualification](../contract.md) and [campaign](../campaign.md). It
never qualifies G01–G09 or approves deployment; no `--profile` is used and
plan limits are declarations, not user approvals.

## Plan, limits and reserve

`Plan` (`qoredb-goals/single-node-plan/v1`) strict: unknown fields/`approved`
refused. `schema` exact; `candidate` >0 (`<CARGO_PKG_VERSION>-rc.<n>`);
`target_logical_bytes` retained main-history application payload integer
1–10 decimal TB inclusive (10^12 B), not import size; `reserve_percent` 20–80;
`limits` null or object with all of: `setup_sha256`, `dataset_sha256`
(distinct 64 lowercase hex), `suite_cases` (map of exactly the six suite names
`build`, `history`, `load`, `recovery`, `compatibility`, `operations`, each to
a non-empty array of distinct safe case IDs: ASCII letters/digits/`.`/`-`/`_`,
length 1–120, not `.` or `..`), `min_soak_seconds` (>=86400),
`min_durable_payload_bps`, `max_commit_p99_us`, `max_point_p99_us`,
`max_cold_open_ms`, `max_recovery_ms`, `max_audit_ms`, `max_backup_ms`,
`max_restore_ms`, `max_peak_rss_bytes`, `provisioned_bytes`. All metric limits
(declared/derived) and `provisioned_bytes` are exact integers 1..=2^53. Null
limits block review (`limits_configured: false`). Example shape only;
replace the example limits, case IDs and both placeholder hashes before
use. The hashes are intentionally invalid. These are not approved SLOs:

```json
{
  "schema": "qoredb-goals/single-node-plan/v1",
  "candidate": 2,
  "target_logical_bytes": 3000000000000,
  "reserve_percent": 20,
  "limits": {
    "setup_sha256": "REPLACE_WITH_INSTALLATION_DIGEST",
    "dataset_sha256": "REPLACE_WITH_READ_ONLY_SOURCE_DIGEST",
    "suite_cases": {
      "build": ["source-and-package", "locked-tests"],
      "history": ["inventory", "temporal", "ranked", "feed"],
      "load": ["mixed-peak", "maintenance"],
      "recovery": ["power-loss", "lost-ack", "corruption", "restore"],
      "compatibility": ["upgrade", "rollback"],
      "operations": ["access", "retention", "alerts"]
    },
    "min_soak_seconds": 86400,
    "min_durable_payload_bps": 1000000,
    "max_commit_p99_us": 20000,
    "max_point_p99_us": 5000,
    "max_cold_open_ms": 120000,
    "max_recovery_ms": 3600000,
    "max_audit_ms": 86400000,
    "max_backup_ms": 43200000,
    "max_restore_ms": 43200000,
    "max_peak_rss_bytes": 16000000000,
    "provisioned_bytes": 24000000000000
  }
}
```

The `release-plan` CLI (`qoredb-goals/release-plan/v1`) adds `plan_sha256` (raw plan
bytes) and `sizing_scenarios_not_evidence` for factors 1, 2, 4 with `each_copy
= target*factor`, `three_copies = 3*each_copy`, `provisioned_before_scratch =
ceil(three_copies*100/(100-reserve))`; estimates only before scratch, not
evidence. It also emits `field_gate`, `required_bounds`,
`qualification_evidence: false`, `deployment_authorized: false`, scope.
Reserve: `usable = floor(provisioned_bytes*(100-reserve_percent)/100)`
integer; `peak_disk_bytes` AtMost = `usable`. Review Refuted if
`minimum_peak_bytes*100 > provisioned_bytes*(100-reserve_percent)`, with
`minimum_peak_bytes = 3*backup.physical_bytes`.

## Gate

All checks mandatory: null limits 24 base checks (18 + 6 suites); limits add
`<metric>.unit` and `<metric>.bound` per 11 metrics (46 total). Base/suite
IDs: `structure`, `capacity`, `source`, `read_only`, `review`, `semantics`,
`runner`, `labels`, `sync`, `cold`, `modes`, `boundary`, `integrity`,
`restore`, `coverage`, `outcomes`, `cost`, `safety`, `build`, `history`,
`load`, `recovery`, `compatibility`, `operations`. Required: source
`representative_copy`/`approved_trace` (synthetic Refuted), read-only;
representative review + all 9 dataset semantics; audited runner; runner labels
cover holdout; `fs_sync` true; cold `cold_open`/`mixed`; modes `cold_open`,
`mixed_sustained`, `background`, `recovery`, `lost_ack_retry`, `corrupt_input`,
`backup_restore`; boundary, integrity, backup/restore, coverage/outcomes
declared/completed; cost `primary`, `indexes`, `backup`, `restore`,
`temporary`, `maintenance`, `compute`; 17 `SAFETY` checks in `release.rs`, all
passed. Metrics/units: `soak_seconds` (`s`, AtLeast), `durable_payload_bps` (`B/s`,
AtLeast), `commit_p99_us`/`point_p99_us` (`us`), `cold_open_ms`/`recovery_ms`/
`audit_ms`/`backup_ms`/`restore_ms` (`ms`), `peak_rss_bytes`/`peak_disk_bytes`
(`B`), others AtMost. Evidence bounds equal staged plan direction/limit;
weaker/changed refused; missing is Missing; wrong unit/failed bound Refuted.

## Drill and release audit

`--drill DIR` five regular files, exact `Drill::FILES`: `source-audit.json`,
`backup.json`, `verify.json`, `restore.json`, `restored-audit.json`;
non-empty, non-symlink, stable, at most 65,536 B each. Both audits flat
`qoredb/release-audit/v1`, all 13 keys: `schema`, `version` (package
version), `binary_sha256` (64 hex of running executable), `scope` (`main`),
`store_id` (16-byte array), `head`, `events`, `logical_payload_bytes`,
`stored_frame_bytes`, `audit_pages`, `feed_pages`, `decoded_bytes`,
`feed_sha256`. Source and restored must be identical and **both include
`binary_sha256`**, equal to candidate binary via drill; also `head > 0`,
`events >= head`, positive payload/frame counts, equal audit/feed pages,
page/decoded/event bounds, `decoded_bytes >= logical payload`. `backup.json`,
`verify.json`, `restore.json` identical `{store:{store_id,head,events,
logical_payload_bytes,stored_frame_bytes,recovery_mode},physical_bytes,
sha256}` with `recovery_mode` `scan`/`allocator_snapshot`; matches audits,
`physical_bytes > 0`, `minimum_peak_bytes = 3*physical_bytes`. `release-audit`
offline `main`: stop server; no tiers/branches/cuts/raw payloads. Feed digest
SHA-256 starts with ASCII `qoredb/release-audit/feed/v1\0`; transactions
1..head append BE u64 record length and canonical transaction bytes (see
`crates/cli/src/release_audit.rs`). Reopen/restored reports equal.

## Evidence directory and six result files

`--evidence DIR` holds `evidence.json` plus exactly six results:
`build.json`, `history.json`, `load.json`, `recovery.json`,
`compatibility.json`, `operations.json`; non-symlink regular stable files.
Bounds: plan 65536 B, binary 128 MiB, each evidence/report 4 MiB.
`evidence.json` (`qoredb-goals/evidence/v1`) is pinned by
`--evidence-sha256` equal to raw byte SHA-256; evidence also requires a
matching `--drill`. Six results use strict
`qoredb-goals/release-results/v1`: `{schema, name, run_id, subject_sha256,
plan_sha256, setup_sha256, dataset_sha256, cases:[{id,passed,observation}]}`.
Unknown fields refused; `name`=suite/file; `run_id`=`evidence.run_id`;
`subject_sha256`=manifest digest; plan/setup/dataset=pins. Case `id` values
are distinct and must appear in `limits.suite_cases[name]` (results may be a
subset of listed IDs only); observations non-empty; `cases.len()`=report
`checked`, false count=`failed`. `evidence.verification` has `plan_sha256`,
`subject_sha256` (manifest), exactly six reports
`{name, planned, checked, failed, results_sha256}` one per suite; `planned`
must equal the frozen `suite_cases[name].len()`; `results_sha256` hashes raw
result bytes; `planned > 0`, `checked <= planned`, `failed <= checked`;
`failed > 0` Refuted, `checked < planned` Missing, else Eligible; altered
digest/duplicate/unknown case ID or missing suite refused. Example shape
(replace `SAFE_...`):

```json
{
  "schema":"qoredb-goals/release-results/v1",
  "name":"SAFE_SUITE_NAME",
  "run_id":"SAFE_RUN_ID",
  "subject_sha256":"SAFE_64_HEX_MANIFEST",
  "plan_sha256":"SAFE_64_HEX_PLAN",
  "setup_sha256":"SAFE_64_HEX_SETUP",
  "dataset_sha256":"SAFE_64_HEX_DATASET",
  "cases":[{"id":"SAFE_CASE_ID","passed":true,"observation":"SAFE_OBSERVATION"}]
}
```

## Pins, canonical digests and anti-mixing

Keep the review manifest `--sha256` separate from `--evidence-sha256`
(`evidence.json`), the [source pin](../source-registry.md) and the
matching `--drill`. Manifest `qoredb-goals/release-bundle/v2` pins
`source_sha256`, the registered source inventory, `binary_sha256`,
`binary_bytes`, `binary_included: false`, `plan_sha256`, full revision,
target, store/performance summaries and each member's SHA-256 and size.
`stage-release` checks `--revision` against the source pin and checks the
trusted external `--bin` version and stable hash. Verification reconstructs
the exact inventory and manifest with the registry and the separately
held binary. Old v1 packets with the binary inside are read-only.
Hashes detect change, not signatures, build provenance or approval. Check
the source checkout and production build independently.
`integrity.artifact_digests` unique and includes binary, manifest, plan,
setup, dataset; `drill_sha256`; verification `plan_sha256`/`subject_sha256`;
each suite `results_sha256` and receipt. Canonical refs:
`canonical.rs`, `release/drill.rs`, `evidence/verification.rs`,
`release_cli/bundle.rs`, `evidence.rs` under `crates/goals/src/`. `digest_of`
= SHA-256 of compact `serde_json` (sorted `BTreeMap`), lowercase hex;
`is_sha256` = 64 lowercase hex. Raw-byte hashes: manifest, plan, member/file,
results; `subject_sha256`=manifest. `drill_sha256 = digest_of` ordered five
`[filename, sha256_hex(raw)]` in `Drill::FILES` order. Receipt = `digest_of`
tuple `("qoredb-goals/verification/v1", run_id, nomination_id, task, runner,
environment, dataset, boundary, coverage, verification.plan_sha256,
verification.subject_sha256, report)` (`Verification::receipt_sha256`).
`label_digest` sets `observation_digest = digest_of({run_id, case_digest,
label})`; only `source: "runner"`, must cover holdout. Anti-mixing: evidence
`task` = `qoredb.single-node` + `release`;
`environment.profile` and `boundary.qualified_profile` =
`qoredb.single-node.v1`; `dataset.digest`=`dataset_sha256`;
`dataset.logical_retained_bytes`=`drill.logical_payload_bytes`; verification
subject/plan match; six results match run/subject/plan/setup/dataset; drill
binary=candidate binary; bounds=staged plan; setup!=dataset pin. Any other
run, installation, profile, dataset, plan, revision or subject refused.
Field review additionally requires
`outcomes.accepted == outcomes.independently_accepted` and no safety entry
with `passed: false`; otherwise it is Refuted with blockers "not all accepted
outcomes were independently reconciled" or "a declared safety check failed".

## Operating preconditions and manual decisions

Scope: Linux, one ordinary standalone local store, one main history, one same
OS user/local authority, sync-honoring storage, exclusive offline backup; no
voters, external tiers/placement, cross-site availability or multi-PB claim.
Representative copy/approved trace read-only; declared soak and all modes;
disposable restore copy; independently verified recoverable pre-upgrade backup
and previous executable. Stop writer for audit/backup/verify/restore; never
downgrade changed store with older binary; fence writes and reconcile newer
acknowledged history before restore/switch. Runner audit, labels, limits and
cost categories are self-declared: check provenance separately.
Without field evidence, missing limits, a small drill or absent drill leave
review `incomplete` (CLI exit 3). A well-formed but partial suite or missing
metric also blocks review. Negative regressions, violating reserve or service
limits, a synthetic field source or a below-target field run are `refuted`
(exit 3). Malformed files, mixed subjects, missing required suite files or
submitting field evidence without frozen limits or a drill fail with exit 1.
`eligible_for_review` (exit 0) needs all mandatory checks Eligible and no
blockers; not approval. Stage reports `staged` (0) or `regression_failed` (3).
Review has only `outcome`, `blockers`, `assessment`, `missing_logical_bytes`;
stage/verify emit `production_approved: false`, `deployment_authorized: false`,
`qualification_evidence: false`. Local smoke alone incomplete. Config review,
approval decision, deployment, publishing and upgrade fencing remain explicit
human work.

## References and runnable checks

CLI: [operator CLI](../operator.md) (`qoredb release-audit`, `backup`,
`verify`, `restore`, `ingest`, `transact`), `crates/goals/src/usage.rs`,
[review notice](REVIEW.md), `examples/release-single-node.json` (limits
null, not approved). Implementation: `crates/goals/src/release.rs`,
`release/review.rs`, `release/drill.rs`, `release_cli.rs`,
`release_cli/bundle.rs`, `release_cli/files.rs`, `evidence.rs`,
`evidence/verification.rs`, `canonical.rs`, `crates/cli/src/release_audit.rs`.
Runnable tests (synthetic fixtures, not production evidence).
The same commands work in Nushell and Bash:

```sh
cargo test -p qoredb-goals --test release_gate
cargo test -p qoredb-goals --test registry
cargo test -p qoredb-goals --lib release::tests
cargo test -p qoredb-cli --test release_audit
```
