# Anchor rank replay

Synthetic Labs-only replay for the [anchor rank protocol](anchor-rank-protocol.md),
[restart protocol](anchor-restart-protocol.md) and
[selector protocol](anchor-selector-protocol.md). Not production behavior.

## Commands

From the Labs root; identical in Nushell and Bash. Keep stdout and stderr
separate. Require exit status zero and all listed tests to pass.

```sh
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test anchor_rank --test anchor_cost --test anchor_selector --test anchors -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-goals -p qoredb-reference --test anchor_rank --test anchor_cost --test anchor_selector --test anchors -- --test-threads 1 --nocapture
```

## Markers and exact hashing

From full stdout select complete lines beginning exactly with one marker
followed by one space and compact JSON. Require exactly one matching line per
emitted report. Strip the marker and one final LF; keep the JSON bytes
unchanged with no trailing LF. Hash the exact bytes with SHA-256; do not
normalize, strip or re-encode. Reject zero or multiple matches, partial lines
and extra bytes; never substring-match diagnostic prefixes. Protocol digests
use `include_bytes!` over the exact on-disk protocol bytes, including line
endings.

| Protocol | SHA-256 |
|---|---|
| Rank (CUTS, COST, FILES) | `0b3605b67169d999ba541ec0eb494e59e083b354ee5fd51fd4bd50c4c002208e` |
| Selector | `3b52d1c8d0ee3091dc8a7dbdc8a744551cdbc95b9a65b9998a9f659a1b2741a8` |
| Restart | `781577dfa406105a83c7826aa56427ab7af443c4d7f8ad83a07ee0410e57e249` |

| Marker | Test target | Compact SHA-256 |
|---|---|---|
| `QOREDB_ANCHOR_CUTS` | `anchor_rank` | `f90808cef8ed2063c403628fdeaa722d1194dcb2c44c9a1cb18700ea8faae7f3` |
| `QOREDB_ANCHOR_COST` | `anchor_cost` | `78cfc55b0ea77423e36ef7803f7709c5fbf83161aafd3784abf500a94cc36bcd` |
| `QOREDB_ANCHOR_SELECTOR` | `anchor_selector` | `8430cbe2d141b87203b9db674c9029b1c69522707aec7f24aa5e0ebdb064786f` |
| `QOREDB_ANCHOR_FILES` | `anchors` | `1af25423c4045fa6315deb9992b5aca57520d179070ded1abc30678123858b69` |
| `QOREDB_ANCHOR_RESTART` | `anchors` | `402ece5dc3b07389514c69071cf6edf464a5a7b1a36bfd5966011122a316229d` |

## Files and limits

- The `anchors` tests use temporary sparse private disposable test files in
  fresh `tempfile::tempdir()` directories, with positional writes including
  4096 colliding edits and `sync_all` writes around durable steps. They are
  not production storage. Sparse offsets for fresh writer terms can
  exceed 64 GiB of **apparent** size. Run only on a filesystem with
  appropriate sparse-file support and limits.
- The tests are deterministic synthetic checks with no timing claims. Matching
  marker or protocol digests does not establish durability, production
  behavior or qualification.

Sources: [anchor_rank.rs](../../crates/goals/tests/anchor_rank.rs),
[anchor_cost.rs](../../crates/goals/tests/anchor_cost.rs),
[anchor_selector.rs](../../crates/goals/tests/anchor_selector.rs),
[anchors.rs](../../crates/reference/tests/anchors.rs) and
[restart.rs](../../crates/reference/tests/anchors/restart.rs).
See the [decision](anchor-rank.md) for the assumptions separating
real file reads from symbolic interruptions and structural pricing.
