# D075 · Obligations replay and invocation record

Companion to [D075 findings](obligations-075.md) and the
[decision](obligations-075.json). [Frozen protocol](obligations-protocol.md)
· [Sources](obligations-sources.md) · [Plan](obligations-plan.json)

## Reproduce from repository inputs

These commands work in Nushell and Bash from the repository root. The
tests regenerate both priced inputs from repository files. The receipt
test runs the CLI, checks the raw digest against the decision, reconciles
the ranking, counts and vote limits, and challenges a wrong external pin.
The reference suite is separate.

```sh
cargo test --offline --locked --release -p qoredb-goals --test portfolio
cargo test --offline --locked --release -p qoredb-goals --lib tournament::obligations
cargo test --offline --locked -p qoredb-reference --test tournament
```

To create standalone files instead, use the
[D074 input and CLI commands](tournament-replay.md#fresh-versus-retained-invocation)
with `docs/research/obligations-plan.json` as the **tournament**
plan, fresh output paths and the D075 raw report pin below. The
`finite-prices` and `upstream-study` plans are unchanged.

## Sources, pins and retained artifacts

Source: [public entry](../../crates/goals/src/tournament/obligations.rs),
[input races](../../crates/goals/src/tournament/protocol/overlap.rs),
[CLI](../../crates/goals/src/converge_cli/tournament.rs),
[independent costs](../../crates/goals/tests/portfolio/obligations/oracle.rs)
and [receipt tests](../../crates/goals/tests/portfolio/replay.rs).
Schemas: `qoredb-goals/obligations-plan/v1`, `qoredb-goals/obligations/v1`,
`qoredb-goals/obligations-receipt/v1`.

| Object | SHA-256 |
|---|---|
| `docs/research/obligations-plan.json` | `7e26eb63a3a33290e2378b101d3ffc3ac52f4aeb1fab0aefefddaf44b52d1f37` |
| protocol / sources | `47033d2f6dfd1706f5e9064a64de4aad281156e5813328102b2c4256882a193a` / `d9d350da8633a5f4a0ca2a046e8fab4c917852aefb24164f4843d8016c25a8d6` |
| prior note / prior plan / shortlist | `fd0201d45dfc56dd8acc266ec67878f17174ec9b09a6b813e3d020686b260534` / `fe1725acfa47298f382ff1f957771c694153a47ea19adb1092fe93d7fb888a36` / `82151e87337dc0c9153f67619d10752e08278cc05b54b3eb03f9356bdde20047` |
| priced / routed inputs | `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322` / `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d` |
| six receipt fixtures (owner/layout/lifecycle/native/causal/address) | `0e4c19bd…` / `16d669fd…` / `6ab6e62b…` / `0d57c1cd…` / `2024a2b7…` / `badc8f7d…` |
| retained `qoredb-goals` binary | `83e7613ed3d8b4ac3f04d28af298dbf84ea6600434384f24d3e0f979a8bef1d6` |
| workspace `goals-workspace` checker | `d276fbb6fd56fab5aff12f81e3af9217a38152d57cdee4cf9bdc521f50611dd1` |
| isolated ordinary `qoredb` | `3c7bd05a33101b9a54153cd395153168663cebb5c8ae80415a4515f015e80c73` |
| retained raw `obligations.json` report | `4cd76b240d1f933207b707cba810e3b52be4c3121b9d14d37204ce9a071eccbb` |
| retained `screen.out` receipt | `3b6ceaf4456d23441861d981d9705d0f22d686294e4ac6f9352ef03b8618ea03` |
| producer `before.json` / `admission.out` / `admitted.json` | `a3e32ac9…` / `2375c243…` / `b0ba4c0d…` |
| embedded `frozen_sha256` / prior report pin | `c9bf61b2aa4019d9da5b223db922d7584f0d54dfe2520c308c10a17c0ea7157c` / `836cf46f…` |

The fixtures match the full hashes in the [prior plan](tournament-plan.json).
Local evidence is under `/tmp/opencode/qdb-obligations.BtpwlCqC`. The
original `admission.out` records **only** the pre-search controls. The
final report also checks adjacent protected-service limits. The earlier
`preliminary.json` omits the final sharing and race checks and is **not**
the evidence pin.

## Plan-byte dispatch, inputs and CLI grammar

The plan must match compiled-in `obligations::PLAN` or `tournament::PLAN`
**byte for byte**. A different filename is fine; changed whitespace
is not. The plan cap is 65,536 B. The eight inputs and report each have
a 4 MiB cap. Use regular, non-symlink files.

`contract()` checks embedded source and prior pins, options, grids,
four contexts, 20% reserve, eight positions, seal period three and the
six fresh graphs. The eight inputs must also match the tournament-plan
pins and the address-v3 prior checks. D075 consumes that pinned receipt;
it does **not** re-read the 768 underlying stores.

* `tournament` takes the same plan and eight inputs as the command below.
  Replace `--report FILE --sha256 PIN` with `--out NEW` to create a
  compact report. The new receipt has `verified:false`. Without `--out`,
  `--json` prints the report to stdout; do not pin the added newline.
* `verify-tournament` requires the existing report and external lowercase
  digest. It forbids `--out`, checks the pin, regenerates all bytes and
  requires exact equality. Success produces a `verified:true` receipt.
  Pin `obligations.json`, not `screen.out`. The CLI does not verify its
  own binary or build provenance.
* `wrong-inputs.json` records eight changed prerequisites, one changed
  plan and two bad report/pin pairs. `cases.json` and `altered-results.json`
  record 29 altered reports with **recomputed** digests, including a
  missing vote dependency, an early ACK and a forged vote ceiling.

## Public Rust API and actual test coverage

`qoredb_goals::tournament::obligations` exports `PLAN`, `FRESH`,
`codes()`, `run(inputs)`, `verify(inputs, raw, pin)` and:

* `admission(layout, priced)` reconstructs historical prices and requires
  a strict crossover and adjacent threshold before any proposal runs.
  Use `layout::space(priced, routed, owner)` to regenerate the layout.
* `explain(task, code, row, service, lanes, independent)` returns
  operations, edges, node clocks, elapsed and CPU totals, incremental
  wire/hot bytes, compilation passes, demand and margin. Service order:
  check, write, bytes/ns, flight, protected vote, local protection,
  predicate. Use `causal::portfolio::inventory::rows` for pinned rows.
  Arbitrary bounded rows are exploratory only.
* The independent test oracle covers 442 codes × six tasks, rotating
  among three rows and two service vectors and exercising both lane
  counts and write modes. It reconstructs partition passes. Other tests
  challenge sharing, dependencies, probe counts and adjacent prices.
* The separate local `arithmetic.rs` (SHA-256
  `f72ae2ddfe51429059e1cd4dd4d5c95d6c3fc9c1e702906a1e8f0f2f9ed57329`)
  uses the report's inventory, grid and calendar verdicts, not its
  scheduler. It expects two refinement passes for these templates.
  `independent-final.out` records 3,536 matching quotes and 450 matching
  adjacent vote limits on the final report. This cross-check is not
  the CLI verifier and does not re-estimate the cold calendar service.

## Replay without new files

Read retained inputs; omit `--out` so only stdout receipt is produced. This checks the raw report pin, regenerates and compares exact bytes; success is `verified:true`:

```sh
/tmp/opencode/qdb-obligations.BtpwlCqC/qoredb-goals verify-tournament --plan docs/research/obligations-plan.json --prices /tmp/opencode/qdb-prices.J8QqMZ9X/priced.json --upstream /tmp/opencode/qdb-upstream.cMti9WdD/routing.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --report /tmp/opencode/qdb-obligations.BtpwlCqC/obligations.json --sha256 4cd76b240d1f933207b707cba810e3b52be4c3121b9d14d37204ce9a071eccbb --json
```

Replay runs the model, not a database, hardware trial or deployment.
Promotion, qualification, representative evidence, measured replacement,
implementation admission and hardware verification remain false.
The report lists the 49 mandatory checks as **unverified**.
