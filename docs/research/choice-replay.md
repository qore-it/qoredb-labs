# D076 · Choice replay and invocation record

Companion to [D076 findings](choice-076.md) and the
[decision](choice-076.json). [Frozen protocol](choice-protocol.md) ·
[Sources](choice-sources.md) · [Plan](choice-plan.json)

## Public Rust API

`qoredb_goals::tournament::choice` exports `PLAN`, `run`, `verify`, `ideal`,
`Encoding`, `Loss`, `distinguish`, `synthesize`, `prices` and `frontier`.
`run(inputs)` validates the embedded plan and eight pinned inputs, then
synthesizes the report. `verify(inputs, raw, pin)` checks the nonempty,
at-most-4 MiB raw report and its SHA-256 pin, regenerates and requires
exact serialized-byte equality.

* `distinguish(target, observations)`: `target` is 1–8 bytes; 1–64
  equal-length observation rows supply alternative surviving views. It
  links positions with different target symbols that some row leaves
  equal, and returns a minimum-alphabet label per position. Invalid table
  shape is refused.
* `synthesize(layout, ready, loss)`: `layout` is three normalized `[u8; 4]`
  content-site tables, `ready` masks 0–7, and `Loss` is `Paired`,
  `Independent` or `Blackout`. Observations over survivor/storage
  intersections produce an `Encoding` with public `vote` tables and
  `bits: [u8; 3]`.
  Coverage may influence the vote; the future lost site may not.
* `Encoding::decode(voter, symbol, fragments)`: `voter` is 0–2, and
  `[Option<u8>; 3]` fragments must be absent for sites outside `ready`.
  It returns the unique state 0–3 matching the vote symbol and supplied
  fragments. No match or multiple matches fail; the original request is
  never consulted.
* `Encoding::project(input, voter)`: input is 1–65,536 B and `voter` 0–2.
  Each byte becomes four 2-bit symbols in the voter vote alphabet and in
  each site's layout alphabet; returns `(vote, [fragments; 3])` with
  widths and byte lengths set by each alphabet.
* `Encoding::restore(n, voter, vote, parts)`: `n` is 1–65,536 B. It checks
  vote width at most 2, exact byte lengths and zero padding, then decodes
  each symbol from the vote plus supplied `ready` fragments. Insufficient,
  ambiguous, truncated or bad-padding evidence fails. The caller must
  check provenance; no digest selects a payload.

`channels.rs` unit tests cover collision separation and two-color
fallback. `transfer.rs` tests exact 257-byte reconstruction and reject bad
lengths, padding, voter, empty and oversized inputs. Retained `engine.out`
records two reference tests passing, 15 histories and 240 reflink copies
with no fallback.

## Plan dispatch, flags and replay commands

`converge_cli/tournament.rs` dispatches `tournament` and
`verify-tournament` on exact plan bytes to `choice::PLAN`,
`obligations::PLAN` or `tournament::PLAN`. Choice reports use
`qoredb-goals/choice/v1`; receipts use `qoredb-goals/choice-receipt/v1`.
A changed plan byte or other plan fails as `wrong tournament plan`.

Both commands require `--plan`, `--prices`, `--upstream`, `--owner`,
`--layout`, `--lifecycle`, `--native`, `--causal` and `--address`.
`tournament` adds optional `--out` (a fresh file only) and `--json`, while
`verify-tournament` instead requires `--report` and `--sha256` and does not
accept `--out`. Reads are regular non-symlink files with concurrent-change
checks: plan at most 65,536 B; inputs and report at most 4 MiB. Choice
validation also runs shared tournament validation for the eight input
pins and the verified address-v3 prior receipt; it never re-reads the
underlying stores. A fresh `--out` receipt says `verified:false`; verified
replay says `verified:true`. Without `--out`, `--json` prints the raw
report (its added newline is not pinned) or the verified receipt.

Run from the repository root; these commands work in both Nushell and
Bash. The inputs regenerate from the repository. Use fresh, unused
output names; the CLI refuses to overwrite existing files.

```sh
cargo build --locked --release -p qoredb-goals --bin qoredb-goals
./target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out /tmp/opencode/d076-prices.json
./target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices /tmp/opencode/d076-prices.json --out /tmp/opencode/d076-routes.json
./target/release/qoredb-goals tournament --plan docs/research/choice-plan.json --prices /tmp/opencode/d076-prices.json --upstream /tmp/opencode/d076-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --out /tmp/opencode/d076-choice.json --json
./target/release/qoredb-goals verify-tournament --plan docs/research/choice-plan.json --prices /tmp/opencode/d076-prices.json --upstream /tmp/opencode/d076-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --report /tmp/opencode/d076-choice.json --sha256 80bddbc1b448cea4bc60816fc2ea3190ed0ee34e11e824bd7ee2bf332fcd49f6 --json
cargo test --locked --release -p qoredb-goals --test choice
cargo test --locked --release -p qoredb-goals --test portfolio choice
cargo test --locked --release -p qoredb-reference --test tournament choice -- --nocapture
```

For the retained run, substitute the binary and report under the
evidence directory, `/tmp/opencode/qdb-prices.J8QqMZ9X/priced.json`
and `/tmp/opencode/qdb-upstream.cMti9WdD/routing.json`.

## Pins and retained artifacts

All pins below were checked on disk on 2026-12-21. Report pin
`80bddbc1b448cea4bc60816fc2ea3190ed0ee34e11e824bd7ee2bf332fcd49f6`
identifies `choice.json`. Both receipts name that report digest;
their own byte digests are different.

| Object | SHA-256 |
|---|---|
| `docs/research/choice-plan.json` | `91efbd8dcda84a8a1450b106c5cc19534eff74b37d6c6d1b66fc1dca9c6c243b` |
| protocol / sources | `90c7fa8ca60fc2b4e5c6f06aa6ab7f0a7c52154b878217a5c38e02ec2618849f` / `b0d8a498dc6f2628463d8ed1bdec857b45821c262b87a0906cd62786ebf06e81` |
| prior note / prior plan / origin | `19bdaa700bf09de88e1952ddfebeb9eabc5407dc830c91cac37cc536c964c48d` / `7e26eb63a3a33290e2378b101d3ffc3ac52f4aeb1fab0aefefddaf44b52d1f37` / `231408d0a76f7a6de9ed38013ac7b25f73d8e66ebf52af8ec71d6a2208163b6d` |
| priced / routed inputs | `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322` / `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d` |
| owner / layout / lifecycle fixtures | `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70` / `16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f` / `6ab6e62b6ff6e925c37b69233bc5772a1bda20fe680ba2d3628f519e302959bb` |
| native / causal / address fixtures | `0d57c1cde85ac8182f710775250bf4a3c9f7b0903e4dbe85f21f1d0876bd40d6` / `2024a2b763955fc64f37a259ad405a17edf175278d521a70e05907803a023fb9` / `badc8f7d7050b2078ca172d7a7f90490985eab8b7dde620ef1f85992b3181178` |
| retained `choice.json` report | `80bddbc1b448cea4bc60816fc2ea3190ed0ee34e11e824bd7ee2bf332fcd49f6` |
| report `frozen_sha256` / `plan_sha256` | `4d1f395be5e7cad3520b61dd03070a2ee8d9bc973178d74be4ec3fa86bcdcc9a` / `91efbd8dcda84a8a1450b106c5cc19534eff74b37d6c6d1b66fc1dca9c6c243b` |
| retained `qoredb-goals` / `before.json` | `e1156ad15290882598cb4a98203db4406ba8af186aacc01a2982211540474c12` / `8d48565c7a482cbd637b0378b368a3b4e7a55967dc2bc9b6a77b4fd14981d370` |
| retained `verify.out` / `auditpass-experiment.out` | `77e9edcc0b6cf93591a8837f8f639f4e122c6b144a4a9acaa01c009d7d6dab36` / `b1d5d801a9edad59b838ca309d50008127906753f334e9e5dec5d7dbb70a4cf7` |
| retained `engine.out` | `2bb71f15660b52422f661c127f2d06c7997ac87b01a0e2169dbf26b9a7e17b3a` |
| workspace `goals-workspace` checker | `fcc35206f2922ff29b608361ede639cb21109f0617f8686cdc872beba58934aa` |
| ordinary `qoredb`, both control and candidate | `3c7bd05a33101b9a54153cd395153168663cebb5c8ae80415a4515f015e80c73` |

Evidence is under `/tmp/opencode/qdb-choice.8LQ7zjcd/`.
`before.json` records the plan, protocol, prior document pins and the
input paths above. The report records 3,375 layouts, payload bound `[2,2,1,0]`,
115,200 survivor cuts, 84,480 recovered, 23,040 exact retries, 11,520
negative receipts and 69,120 altered retry refusals; nominal fits are only
`direct` with seal 0 or 1, `local_eliminated:true` and
`proposed_price:false`. `verify.out` is the `verified:true` receipt;
`auditpass-experiment.out` is a `verified:false` receipt for the same
report hash.

`cases.json` and `changed-results.json` retain the 34 repinned
mutations. `invalid-sources.json` records eleven bad preconditions.
`guard.json` fixes the performance plan and `paired-regression.out`
includes the ungated serial diagnostic as well as the concurrent gates.
`pilot.json` predates the full price-row evidence; it is not the
retained decision report.

## Limits

Replay reproduces only the deterministic model report from the pinned plan,
inputs and source-dependent binary. It executes no database, hardware
trial, deployment or engine build; the CLI does not check its own binary
or build provenance. The retained report marks `qualification_evidence`,
`promotion`, `hardware_verified`, `deployment_authorized`, `representative`
and `implementation_admitted` false, and lists 49 mandatory checks as
unverified.
