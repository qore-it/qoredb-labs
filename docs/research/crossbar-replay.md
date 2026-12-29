# Crossbar replay

Replay frozen [crossbar protocol](crossbar-protocol.md) with the
[geometry test](../../crates/goals/tests/crossbar.rs) and
[routing test](../../crates/reference/tests/crossbar.rs), including modules
[bank.rs](../../crates/reference/tests/crossbar/bank.rs),
[layout.rs](../../crates/reference/tests/crossbar/layout.rs),
[history.rs](../../crates/reference/tests/crossbar/history.rs),
[routing.rs](../../crates/reference/tests/crossbar/routing.rs),
[faults.rs](../../crates/reference/tests/crossbar/faults.rs) and
[scale.rs](../../crates/reference/tests/crossbar/scale.rs). Cases are locally
generated temporary files, not a live cluster; no inputs are retained. Not
qualification, promotion, field benchmark or deployment approval.

## Commands

From Labs root; identical in Nushell and Bash:

```sh
cargo test --locked --offline -p qoredb-goals --test crossbar -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-goals --test crossbar -- --test-threads 1 --nocapture
cargo test --locked --offline -p qoredb-reference --test crossbar -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-reference --test crossbar -- --test-threads 1 --nocapture
```

Require exit zero, two geometry tests and three routing tests per profile.
Keep raw stdout and stderr separate.

## Markers and hashing

From full stdout take complete lines beginning exactly with
`QOREDB_CROSSBAR_GEOMETRY ` or `QOREDB_CROSSBAR_ROUTES `, marker plus one
space and compact JSON. Require one matching line per emitted report. Strip the
marker and one final LF; keep JSON unchanged with no trailing LF. Reject zero
or multiple matches, partial lines and extra bytes; never substring-match
diagnostic prefixes. Compare SHA-256 and exact report bytes across profiles.
Store and branch IDs are freshly generated. The serializer pads each numeric
ID byte to three columns. The IDs and digests are checked, but only widths
and counts appear in the reports.

Both tests use `include_bytes!`: `protocol_sha256` hashes exact on-disk bytes
including stored LF or CRLF line endings. Do not normalize, strip or re-encode
line endings. Compare its lowercase digest to `protocol_sha256` in both
reports and check the [resident cost control](resident-replay.md)
separately for the zero-extra-latency ceilings.

| Input or compact output | SHA-256 |
|---|---|
| `crossbar-protocol.md` | `b0c58a5b450bb15ee70e0a0417c21af0c9ed4b4b3d38a9d6d1c06588c32d3a92` |
| `QOREDB_CROSSBAR_GEOMETRY` | `369324ca0fd2cd1b9e9bf2c39783533a0e41204727cca52809e396c62c484f88` |
| `QOREDB_CROSSBAR_ROUTES` | `48145370eb82231189b7f0d77f79495644a623bfc1a8b2e24c726986aeab699c` |

See the [routing decision](crossbar.md) for the distinction between
line coverage, payload contacts and proof of absence.

## Limits

* Geometry is finite deterministic enumeration and conditional 2 PB arithmetic
  over synthetic payloads and ideal directories, not coded/correlated data,
  live service or measured timing.
* Routing uses reopened temporary stores to check exact oracle answers, retry
  binding, faults, refusals and generation agreement; not production scale,
  durability or live safety.
* `synthetic` is true. `qualification_evidence`, `promotion` and
  `deployment_authorized` must be false. Neither `timing` (geometry) nor
  `hardware_timing` (routing) is enabled.
