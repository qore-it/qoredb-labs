# D074 · Tournament replay and invocation record

Companion to [D074 findings](tournament-074.md). Frozen design:
[tournament-protocol.md](tournament-protocol.md); mechanisms:
[tournament-sources.md](tournament-sources.md). This page records evidence,
CLI grammar and replay limits only.

## Source, versions and pins

Source: `crates/goals/src/tournament.rs` and `crates/goals/src/tournament/`
(`grammar.rs`, `protocol.rs`, `machine.rs`, `oracle.rs`, `arena.rs`,
`evaluation.rs`, `recovery.rs`, `search.rs`, `propose.rs`, `neural.rs`); CLI:
`crates/goals/src/converge_cli/tournament.rs`, `converge_cli.rs`, `usage.rs`;
tests: `crates/goals/tests/portfolio.rs`, `tournament_semantics.rs`,
`crates/reference/tests/tournament.rs`. Workspace package `qoredb-goals` 0.1.0,
rust-version 1.95, schemas `qoredb-goals/tournament-plan/v1`,
`qoredb-goals/tournament/v1`, `qoredb-goals/tournament-receipt/v1`; address
prerequisite schema `qoredb-goals/verify-address/v3`.

| Object | SHA-256 |
|---|---|
| `docs/research/tournament-plan.json` | `fe1725acfa47298f382ff1f957771c694153a47ea19adb1092fe93d7fb888a36` |
| protocol / sources / preorder | `9b4ee8ad88f7a912733d43ac1ebe55efaff0f8c1295cde1b84ca564c229cfaf8` / `25d96d1e16b18dd27e24a4b835589f73ea14ef618c229a75ce626e40748b69de` / `b9dabdb217b3a8129478200b0a0290d9048ca43c3724b87767ac05f8abf55708` |
| `crates/goals/tests/fixtures/address-073.receipt.json` | `badc8f7d7050b2078ca172d7a7f90490985eab8b7dde620ef1f85992b3181178` |
| retained `qoredb-goals` / `goals-final` | `56d7ce9912db37e4cc29e27bb99908b49a3a6977f94737475b833fe3917cc372` / `5a4de8d08fe49f82d9fab0f12e0ba22a01bbd53e87a1b668e12432804f13111e` |
| retained `tournament.json` / `before.json` / `screen.out` | `836cf46fa29c48738f8f52b2d6953df95e10deebba386d46dd87b54ed7fd5937` / `2ec4b96aec23f702d72eafea1322fd197bcafa8e372050b81d7732b7db49bc1c` / `c8ee4b7720e0801431860a7ad20519af1d6665b7493498358923767e3a787fd1` |

The retained directory is `/tmp/opencode/qdb-tournament.hG5BQFFk`. Its
`tournament.json` has `plan_sha256` `fe1725…`, `frozen_sha256`
`11158fbcdfc17b5e6082ebfeba0790ac6ca666086c0fe3c05edad214293f5146`, and embeds
the parsed plan. `screen.out` is the `tournament` receipt: `sha256` `836cf4…`,
`verified:false`, `qualification_evidence:false`, `promotion:false`.
`verify.out` and `final-replay.out` are the matching `verified:true`
receipts. The later build checks the same original report, not a new run.
`before.json` pins plan, frozen documents, engine binary and inputs and records
prior observation `observation-dd98a51fa6c3111cc0481193e1e817ab2318bcc8fb43129d29599ebb379f9cb9`.
The finite/upstream inputs still exist at
`/tmp/opencode/qdb-prices.J8QqMZ9X/priced.json` (`4c511b…`) and
`/tmp/opencode/qdb-upstream.cMti9WdD/routing.json` (`499d1a…`).

## Fresh versus retained invocation

`tournament` is the fresh run: it checks plan bytes against compiled-in `PLAN`,
protocol/sources/preorder/input hashes and the address-v3 prior, recomputes the
baseline, runs deterministic search, and with `--out` writes a fresh raw report
(without `--out`, `--json` prints it). Its receipt says `verified:false`.
`verify-tournament` is the retained-report check: it adds `--report` and
`--sha256`, requires the report hash pin, regenerates the report and asserts
exact serialized-byte equality; a passing receipt says `verified:true`. Both
accept only `--plan`, `--prices`, `--upstream`, `--owner`, `--layout`,
`--lifecycle`, `--native`, `--causal`, `--address` and optional `--json`;
`--out` is for `tournament` only. Plan reads are capped at 65,536 B and
inputs/report at 4 MiB; `--out` must name a new file. The retained binary can
replace `./target/debug/qoredb-goals`; clean-tree builds are not separately
hashed by the CLI.

Build (for example) with `cargo build -p qoredb-goals --bin qoredb-goals`.
Each command below is identical in Nushell and Bash (run from repo root):

```sh
./target/debug/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out /tmp/opencode/qdb-fresh-prices.json
./target/debug/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices /tmp/opencode/qdb-fresh-prices.json --out /tmp/opencode/qdb-fresh-routes.json
./target/debug/qoredb-goals tournament --plan docs/research/tournament-plan.json --prices /tmp/opencode/qdb-fresh-prices.json --upstream /tmp/opencode/qdb-fresh-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --out /tmp/opencode/qdb-fresh-tournament.json
./target/debug/qoredb-goals verify-tournament --plan docs/research/tournament-plan.json --prices /tmp/opencode/qdb-fresh-prices.json --upstream /tmp/opencode/qdb-fresh-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --report /tmp/opencode/qdb-fresh-tournament.json --sha256 836cf46fa29c48738f8f52b2d6953df95e10deebba386d46dd87b54ed7fd5937
```

The first two commands reproduce the inputs when those temp files are absent;
choose paths that do not already exist. `portfolio.rs` runs the equivalent pair
from `crates/goals` using `../../docs/research/…` paths and expects hashes
matching the plan pins above. For retained replay use the last command
with `--report /tmp/opencode/qdb-tournament.hG5BQFFk/tournament.json`.

## Public protocol grammar

`Protocol::compile(Task, Code)` takes `Code = [t0..t7]`, arity
`[3,3,2,2,5,5,5,5]`. Exported `TASKS` are six four-action graphs — development
`independent`, `hot`, `cross`; challenge `cycle`, `skew`, `mixed` — and
`CONTROLS` are four codes. `Fault` is `clean`, `lost_left`, `lost_right`,
`reterm`, `revoked`, `missing_input`; `Refusal` is `invalid`, `revoked`,
`missing_input`, `unavailable`, `ambiguous`, `unbound`.

- `t0` seal: 0 `outcomes`, 1 `inputs` (transcripts with deterministic replay), 2 `effects` (both owners' prepared effects plus a common decision).
- `t1` split: 0 left keys 0,1; 1 keys 0,2; 2 keys 0,3; the others are right.
- `t2` delivery: 0 materialized View, 1 exact field addresses.
- `t3` stage: 0 separate offer, 1 joined/folded body and vote request; effects always canonicalize to 0 since participant preparation precedes the close.
- `t4,t5` per-owner source: 0 `replica` (at voter), 1 `pull` (ask owner after ordering), 2 `early` (private early state), 3 `symbol` (early machine symbol), 4 `local_verdicts` (independent local verdict vector).
- `t6,t7` per-producer gap: 0 `stop`, 1 `trust` stale evidence, 2 `retry` (ask owner again), 3 `replay` protected state changes, 4 `shadow` checked voter shadow. A missing primary cannot supply a retry.

Normalization forces a replica lane's gap to 0 and, for non-effects programs
with two replica lanes, split to 0. Raw space is 22,500 codes, canonical
13,214, and dependency structures 1,155; the report exposes 18 task/split
templates. `decide(early, current, order, fault)` returns a bounded model
decision, never a quorum ACK. Checks run 81 states, 24 orders and fault
families; `safe` means zero wrong, unbound or unavailable outcomes (blanket
refusal is not availability). Crash checks use 180 cuts, 108 majorities, 36
exposed and 36 rival cases with at most 8 positions — finite protocol-model
checks, not an election or liveness proof.

## Status, metrics and replay scope

The report (`qoredb-goals/tournament/v1`) records grammar 22,500 raw / 13,214
canonical / 1,155 structural, 12 runs (four methods × seeds 29, 71, 113; 32
feedback and 16 frozen proposals each), 540 unique development evaluations,
186 unique challenge evaluations, 294 unique quotes, 182 frozen programs, 26
conditionally funded programs, 14 new structures; `stronger_than_best_control`
is empty, `implementation_admitted` is false, and `best_new` is code
`[0,1,1,1,0,2,0,4]` with 3 fits and 1365 ns margin versus best control 1568 ns.
It also exposes 8 headroom witnesses, `trained:true`, and `search_cost`
explicitly measured as bounded proposal work (2,000,000 per-seed cap), not wall
time or money. The embedded control retains 144 measured windows and 0 complete
fits even though its conditional price screen is admitted. Report booleans
`qualification_evidence`, `deployment_authorized`, `representative`,
`hardware_verified` and `promotion` are all false; G01–G09 carry bounded
obligations and 49 mandatory gate checks remain listed as unverified; `safe`,
`conditional` and `fits` are limited-model/conditional-price results, not
product admission.

Replay establishes only deterministic byte reproduction of this report from
the pinned plan, inputs and source-dependent binary, plus rejection of changed
digests, plan bytes or prerequisites; it lists mandatory gate IDs without
passing them. It executes no arbitrary generated code or database, build,
device trial or deployment. The challenge is synthetic and public: `cycle`,
`skew`, `mixed` are hard-coded in `TASKS` and plan graphs, frozen locally
before scoring; it is not an unexposed holdout and gives no generalization
evidence. Replay neither qualifies the conditional search result as
representative nor authorizes promotion.

The later [intervention](tournament-intervention.md) is separate.
The checked-in [shortlist](../../crates/goals/tests/fixtures/tournament-074.json)
binds it to the frozen proposals. The tests rebuild the pricing inputs
from repository files. Run in Nushell or Bash:

```nu
cargo test --locked --offline --release -p qoredb-goals --test portfolio -- --nocapture
cargo test --locked --offline -p qoredb-goals --test tournament_semantics
cargo test --locked --offline -p qoredb-reference --test tournament
```
