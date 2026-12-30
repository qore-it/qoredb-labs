# Replay the open-ended storage comparison

[Positions and formats](rollover.md) · [Run labels and the joint price](run-labels.md) ·
[Two time axes](page-colours.md) · [Ranked join](rank-bridge.md)

From the Labs root with the project toolchain and cached dependencies;
the same commands work in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --locked --offline -p qoredb-goals -p qoredb-reference --test run_labels --test run_bounds --test rank_bridge --test rollover --test page_colours -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test run_labels --test run_bounds --test rank_bridge --test rollover --test page_colours -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test run_labels --test run_bounds --test rank_bridge --test rollover --test page_colours -- --test-threads 1 --nocapture
```

Expect 20 passing tests per profile. Require exactly one line per
marker below, prefixed `QOREDB_` and followed by a single space and
compact JSON. Compare bytes across profiles and hash from `{` to
`}` inclusive, not the marker, newline or reserialized JSON. Check
`synthetic: true` and `qualification_evidence`, `hardware_timing`,
`promotion`, `deployment_authorized` all false.

| Suffix and source | Compact SHA-256 |
|---|---|
| [ROLLOVER](../../crates/reference/tests/rollover.rs) | `6e2f03030b95760ca155f44253b883921177bce025096858ddef0844d95737f4` |
| [RUN_BOUNDS](../../crates/goals/tests/run_bounds.rs) | `4fedd8c8baa0a7a6cc28f420ca4263c814314b858da035782fcf2dd74b973d93` |
| [RUN_FILES](../../crates/reference/tests/run_labels.rs) | `b0357db941180b88bebb771722c1c2f5571d594d1e84a71fe7a25f29e1b88db1` |
| [PAGE_COLOURS](../../crates/goals/tests/page_colours.rs) | `9ac4fc2e843591b7ddfe9b5572f54c6bff0bae6d0efdb23a070b0f0b52eecfe8` |
| [RANK_BRIDGE](../../crates/reference/tests/rank_bridge.rs) | `516811c85dab3f64b6b8bbe3b030803672256c77132687715c033247b9a07c48` |

Match `protocol_sha256` to the appropriate file. Both RUN reports
use the run-labels protocol. RUN_BOUNDS additionally binds the
temporal, growth and fresh-batch protocols below.

| Plan | SHA-256 |
|---|---|
| [Rollover](rollover-protocol.md) | `390cb9a6cfca396558bc284604b47ec49b819aa7d848db395bc0836979c05b35` |
| [Run labels](run-labels-protocol.md) | `b52d6b4af267d21e671cfe8ec0f8a132186fbb8b892ce1a57e1102795adeacab` |
| [Fresh-batch diagnostic](run-labels-stress.md) | `15e7896452d14639bb3f5b5f09a5f145ad94021e4740b6dd1274b863327f37ce` |
| [Two time axes](page-colours-protocol.md) | `273e2396d50f0290cb943720dd5771383898acd646492c9bc818217842ede9f5` |
| [Ranking](rank-bridge-protocol.md) | `5d419337821d8723c4bfdcef89d28a29d9783010d33ebfc88a9a042807fcc844` |

The file trials use fresh temporary directories and generated input.
These are separate fixtures. A combined information bound is not a
combined deployment, and the results do not certify old client
interoperability, power-loss safety or any capacity level.
