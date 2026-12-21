# D077 · Protection replay and invocation record

Companion to [D077 findings](protection-077.md) and the
[decision](protection-077.json). [Frozen protocol](protection-077-protocol.md) ·
[Sources](protection-sources.md) · [Plan](protection-plan.json)

## Public Rust API

`qoredb_goals::tournament::protection` exports `PLAN`, `run`, `verify`,
`prices`, `Path`, `minimal_covers`, `interruptions`, `pressure`,
`Pressure`, `Duty`, `Observation` and `screen_panel`. `run(inputs)`
validates the embedded plan, predecessor and source pins and eight inputs,
then synthesizes the report. `verify(inputs, raw, pin)` checks the
nonempty, at-most-4 MiB raw report and SHA-256 pin, regenerates and
requires exact serialized-byte equality. `prices(layout, priced)`
rebuilds both direct D076 controls and couples predecessor, vote and
terminal duties for append, local and detached; its array holds queue,
traffic, service, 96 profiles and calendars.

* `minimal_covers(allowed, views)` requires nonzero `allowed` and 1–256
  `views` masks; returns sorted inclusion-minimal `u16` placements
  intersecting every view (or empty), never adds bits outside `allowed`,
  and refuses invalid envelopes.
* `interruptions()` reports each path's covers, blackout reachability,
  deletion witnesses, five handoff steps, survivor/site pairs, copy
  stages 0–8, exact retries, eight-position union (max 8), four-row
  admission debt table and shortcut refusals.
* `pressure(arrivals, drain, stall, horizon, capacity)` books arrivals
  before each tick's drain (seconds 1..=horizon), requires arrivals
  1..=1,000,000, horizon ≤ 604,800, stall < horizon, and returns
  `Pressure { peak_slots, peak_second, unpaid_slots, first_refusal,
  empty_after_stall }`; drain begins after the stall. Debt keeps
  tracking offered work after refusal; it does not claim admission.
* `screen_panel(layout, priced, path, seal, link_gbps, observations)`
  requires exactly five unique observations—Predecessor, Guarded, Reply,
  Terminal, Occupancy—sharing one nonzero 32-byte setup ID, exact
  per-path byte sizes and positive ns (1..=10,000,000,000). `seal` is 0
  or 1; `link_gbps` is 100/200/400/800, with >100 only for detached.
  It returns `margin_ns`, binding row, `device_busy_ns` and
  `timing_only = (margin_ns >= 0 && device_busy_ns <= 800,000,000)`.
  Occupancy is busy ns per second at the stated byte volume, not
  another single-request latency. The setup ID checks matching only,
  never provenance or power safety.

## Plan dispatch, flags and replay commands

`converge_cli/tournament.rs` dispatches `tournament` and
`verify-tournament` on exact plan bytes to `protection::PLAN`,
`choice::PLAN`, `obligations::PLAN` or `tournament::PLAN`. Protection
reports use `qoredb-goals/protection/v1`, receipts
`qoredb-goals/protection-receipt/v1`; changed or other plan bytes fail
as `wrong tournament plan`. Both commands require `--plan`, `--prices`,
`--upstream`, `--owner`, `--layout`, `--lifecycle`, `--native`,
`--causal` and `--address`. `tournament` adds optional `--out` (fresh
file only) and `--json`; `verify-tournament` requires `--report` and
`--sha256`, rejecting `--out`. Reads are regular non-symlink files with
concurrent-change checks: plan ≤ 65,536 B; inputs and report ≤ 4 MiB.
Validation also runs shared tournament checks for the eight input pins
and the verified address-v3 prior receipt; underlying stores are never
re-read. A fresh `--out` receipt says `verified:false`; verified replay
says `verified:true`. Without `--out`, `--json` prints the raw report
(its newline is not pinned) or the verified receipt.

Run from the repository root; this syntax is shared by Nushell and Bash.
Use fresh, unused names; the CLI refuses to overwrite existing files.

```sh
cargo build --locked --release -p qoredb-goals --bin qoredb-goals
./target/release/qoredb-goals finite-prices --plan docs/research/finite-plan.json --inputs docs/research/finite-inputs.json --out /tmp/opencode/d077-prices.json
./target/release/qoredb-goals upstream-study --plan docs/research/upstream-plan.json --prices /tmp/opencode/d077-prices.json --out /tmp/opencode/d077-routes.json
./target/release/qoredb-goals tournament --plan docs/research/protection-plan.json --prices /tmp/opencode/d077-prices.json --upstream /tmp/opencode/d077-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --out /tmp/opencode/d077-protection.json --json
./target/release/qoredb-goals verify-tournament --plan docs/research/protection-plan.json --prices /tmp/opencode/d077-prices.json --upstream /tmp/opencode/d077-routes.json --owner crates/goals/tests/fixtures/owner-066.receipt.json --layout crates/goals/tests/fixtures/layout-069.receipt.json --lifecycle crates/goals/tests/fixtures/lifecycle-070.receipt.json --native crates/goals/tests/fixtures/native-071.receipt.json --causal crates/goals/tests/fixtures/causal-072.receipt.json --address crates/goals/tests/fixtures/address-073.receipt.json --report /tmp/opencode/d077-protection.json --sha256 39d593a8aec17c1a22fa979d5d29b623c71c0ddda3a185f853c0ec63c7b5782d --json
cargo test --locked --release -p qoredb-goals --test protection
cargo test --locked --release -p qoredb-goals --test portfolio protection
cargo test --locked --release -p qoredb-reference --test tournament physical_handoff_custody_requires_verified_publication -- --nocapture
```

Retained run substitutes `goals-discrete` under the evidence directory
and the pinned inputs below; never reuse an existing output name.

## Pins and retained artifacts

All pins were checked on disk on 2026-12-21. The report pin identifies
the raw report bytes; receipt hashes are different.

| Object | SHA-256 |
|---|---|
| `docs/research/protection-plan.json` | `1ad091598d8562c133c3a1bd0618e4a9dd1d4a1e6b5b6acf96c63fbab0e6bf34` |
| protocol / sources | `ff3657aa0a914ed30b2f02992be44286574183addb818397dcf91b0529fb12ce` / `340e9fdcb85378053bdc9cde1636c8b45766ab078ca7e6809447778a6c52a43e` |
| prior note / plan / report | `79348928efc63dea01772c279995be7f00225961cada3e6cf1fa66713cac268d` / `91efbd8dcda84a8a1450b106c5cc19534eff74b37d6c6d1b66fc1dca9c6c243b` / `80bddbc1b448cea4bc60816fc2ea3190ed0ee34e11e824bd7ee2bf332fcd49f6` |
| calendars / native / fabric | `690af11b525e4bbb9e91d9f327867851ede405545c3af15489c3f5a6e639c686` / `ad1c486f69b418dd844598cad42a483b234727fd2a08e3528a6513fa687f0c5c` / `9aa2c789cc1aeb32afa47960ecf4f7ffeb9f1345514ed7425a3a5e5bfc18814e` |
| priced / routed inputs | `4c511bd79752d82d487c7e024a96fd44c3ef97c7b5e24290fc4a6566a19bf322` / `499d1a1c6891c1357538d87b51b9436bb711fc712eacdcff94f9f88cca5a503d` |
| owner / layout / lifecycle fixtures | `0e4c19bd368004109cfc0061439ed6da2efe11ce8f110fea2c3a720a10628d70` / `16d669fdc364a5fe0beb39a5458a2ac7bde4bb4e346c739a9e5ea9f098b4a52f` / `6ab6e62b6ff6e925c37b69233bc5772a1bda20fe680ba2d3628f519e302959bb` |
| native / causal / address fixtures | `0d57c1cde85ac8182f710775250bf4a3c9f7b0903e4dbe85f21f1d0876bd40d6` / `2024a2b763955fc64f37a259ad405a17edf175278d521a70e05907803a023fb9` / `badc8f7d7050b2078ca172d7a7f90490985eab8b7dde620ef1f85992b3181178` |
| retained report `protection-discrete.json` | `39d593a8aec17c1a22fa979d5d29b623c71c0ddda3a185f853c0ec63c7b5782d` |
| report control / frozen | `9bef8141315146b8cdfa56b01aeaa7540d1b9a009a565b5e193006f090fe6b32` / `53cc7ad03dcb0c2392e1b572c1382ee8cf2e40bf803c10326ae5b6170768e9f5` |
| retained binary `goals-discrete` | `dde5661ae741498cbccb502388f2fb26015d03ef718f12da48ea8256968deee6` |
| second checker `goals-workspace` | `46c0e353990a1a1c707220ff5fd723ea13c472d83cdaf59e4f6ceb88b46387be` |
| ordinary package `qoredb` | `3c7bd05a33101b9a54153cd395153168663cebb5c8ae80415a4515f015e80c73` |
| retained `screen.out` / `verify.out` | `61ea4ac194b79b881164cb8575dbc0f5212b69d2549c3aee10f688ce3b10eb8a` / `021c3a2a71b5c1bd834ab8c3952cd41ee93c0e02345a5dd759ca489c1117509d` |
| retained `before.json` / `rounding.json` | `5dbb18d6f44fc1cc894ae29cdb563472149e8ea527a2d5b01a547cdeb9abfc47` / `8804c3f003ec612c41ac941ea9e44bb469b9dfb141e518c4ea3c161ae6d9359b` |
| physical test log `discrete-physical.out` | `2479a3ec67860c4f5c51bfafb99224a3362e479d39fb16c88c4eefdfa56c83eb` |
| superseded pilot `protection.json` | `6cf636bea655a1f6ad232e02f391489247c6b430aceaad5fe94638da0f4d9a28` |

Evidence is under `/tmp/opencode/qdb-custody.X0TyDfBO/`. The report
records 96 profiles (16 append, 16 local, 64 detached), zero uniform
16 µs fits or matched panels, 10/10/8 conditional finite profiles, ideal
starts 8669/8185/5298 ns, minimum dedicated shares 0%/95%/99%, and queue
reservations 118,691,219,456 B (local) and 237,382,407,680 B (detached)
per endpoint. Handoff records survivor cuts 1080/20088/180792, maximum
union 8 and only the installed index admitted at each closed depth.
The physical log records 18 cuts, 9 destination states, 2 source states,
768 reflink copies, zero fallback and 1 passed / 0 failed.

`before.json` records the original working filename. The D077
protocol now lives at `protection-077-protocol.md`, with the same
frozen bytes. `protocol-paths.json` distinguishes it from the
[D011 protocol](protection-protocol.md), whose original pin is unchanged.

`protection.json` is the superseded pilot, not a decision. `rounding.json`
records the arithmetic correction: local seal 0, rate 5 B/ns changes
3216 → 3215 ns, with transfer 519,244,393 ns and pooling undercharge
49,871 ns. All other joint limits are unchanged. Use the retained
`protection-discrete.json` report.

`cases.json` and `changes.json` record 43 repinned mutations.
`invalid-sources.json` records 12 further challenges, including the
pilot with a valid hash. `final-oracle.out` keeps the independent
timing counts and `final-handoff.out` the survivor and pressure checks.

## Limits

Replay reproduces only the deterministic model report from the pinned
plan, inputs and source-dependent binary; it executes no database,
hardware trial, deployment or engine build, and the CLI does not check
its own binary or build provenance. `screen_panel` prices time only; its
setup ID checks matching, not provenance. Energy and monetary cost are
unknown, not zero. The physical test only migrates an ephemeral temporary
directory of a full closed store, not per-window abstract slots or power
safety; it makes no latency or durability claim and proves no election or
fencing. The report marks `qualification_evidence`, `promotion`,
`hardware_verified`, `deployment_authorized` and `representative` false,
records zero complete panels and lists 49 mandatory checks unverified.
