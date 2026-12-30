# Freeze experiment replay

Run these deterministic freeze checks from the Labs repository root. The same
commands work unchanged in Nushell and Bash:

```sh
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test freeze_codes --test freeze_cost --test freeze_tiles --test freeze_spread --test freeze_home -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-goals -p qoredb-reference --test freeze_codes --test freeze_cost --test freeze_tiles --test freeze_spread --test freeze_home -- --test-threads 1 --nocapture
```

All five targets are synthetic, local checks. Codes, cost, tiles and spread are
combinatorial models; tiles compares offline optima with an online admission
control, and spread gives a conservative offline lower bound, not an
achievability result. They are not hardware timing, live-service
measurements, qualification evidence, promotion or deployment approval.
`freeze_home` exercises reopened generated files and an independent oracle
through ordinary public APIs using temporary local directories; it makes no
real-service contact and grants no authority.

## Markers and protocols

| Marker | Protocol | Rust source |
| --- | --- | --- |
| `QOREDB_FREEZE_CODES` | [freeze-protocol.md](freeze-protocol.md) | [freeze_codes.rs](../../crates/goals/tests/freeze_codes.rs), [cover.rs](../../crates/goals/tests/freeze_codes/cover.rs), [model.rs](../../crates/goals/tests/freeze_codes/model.rs) |
| `QOREDB_FREEZE_COST` | [freeze-protocol.md](freeze-protocol.md) | [freeze_cost.rs](../../crates/goals/tests/freeze_cost.rs), [report.rs](../../crates/goals/tests/freeze_cost/report.rs), [model.rs](../../crates/goals/tests/freeze_cost/model.rs), [checks.rs](../../crates/goals/tests/freeze_cost/checks.rs), [controls.rs](../../crates/goals/tests/freeze_cost/controls.rs) |
| `QOREDB_FREEZE_TILES` | [freeze-protocol.md](freeze-protocol.md) | [freeze_tiles.rs](../../crates/goals/tests/freeze_tiles.rs) |
| `QOREDB_FREEZE_SPREAD` | [freeze-spread-protocol.md](freeze-spread-protocol.md) | [freeze_spread.rs](../../crates/goals/tests/freeze_spread.rs) |
| `QOREDB_FREEZE_FILES` | [freeze-protocol.md](freeze-protocol.md) | [freeze_home.rs](../../crates/reference/tests/freeze_home.rs), [files.rs](../../crates/reference/tests/freeze_home/files.rs), [placement.rs](../../crates/reference/tests/freeze_home/placement.rs), [oracle.rs](../../crates/reference/tests/freeze_home/oracle.rs) |

Each marker is followed by one compact JSON payload after a leading newline.
To hash a reported payload, take the exact stdout bytes from the opening `{`
through the closing `}`, excluding the marker, the single separating space and
the leading or trailing LF, then compute SHA-256 over those compact bytes.
Do not reserialize or pretty-print the JSON. Tests bind their embedded protocol
bytes with `qoredb_goals::canonical::sha256_hex` and report `protocol_sha256`
in the payload.

Check [the replacement protocol](freeze-repair-protocol.md) against
`repair_protocol_sha256` in COST and FILES. Require exit zero, one of
each report, `synthetic: true`, and `qualification_evidence`, `promotion`,
`deployment_authorized` and `hardware_timing` false. Compare the reports
byte for byte across profiles. The shared [planner](../../crates/goals/src/synthesis/freeze.rs)
does not establish durable admission. See the [decision](freeze.md).

| Input | SHA-256 |
|---|---|
| Freeze | `216a36eda95e1546e2f9bf6baa267354d70f32394a4ae51eccde136536b2646c` |
| Spread | `b98e99d29797eb951aed1573d50ff4526fec567345065891abe3724e5c73727d` |
| Repair | `99d3c27327bc4a38d26b2f839f4560e3b832f442839b2e6d44d0291b094ac23f` |

| Marker suffix | Compact SHA-256 |
|---|---|
| CODES | `eabb50a5072b79ce25cc0a5dba37c8bd1a93a6918681a5752190ea603ab92873` |
| COST | `70d1a683dbb593f76444cb700e9c9ac7efe91f1d3669e6a0276fea0417ba0912` |
| TILES | `2bc3cc5c88d8f4623da53039b12c5b83041cc007089bdf901bfd68b225a593dc` |
| SPREAD | `14b71959ff1335324aa4305ab487630ac217e0f407a91e2460cf16b39d26e5cf` |
| FILES | `e257f8d352177ba074e0dcc877a98e631c396aef88cdce1a7bde3bb60fbf4746` |
