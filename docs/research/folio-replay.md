# Replay the folio checks

[Findings](folio.md) · [Service prices](folio-service.md) ·
[Initial comparison](folio-protocol.md) · [Weekly challenge](folio-growth-protocol.md)

From Labs with the project toolchain and cached dependencies. Identical
in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --locked --offline -p qoredb-goals -p qoredb-reference --test folio_price --test folio_pilot --test folio -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test folio_price --test folio_pilot --test folio -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-goals -p qoredb-reference --test folio_price --test folio_pilot --test folio -- --test-threads 1 --nocapture
```

Require 14 passing tests per profile. Keep stdout separate. Require
one complete line for each `QOREDB_FOLIO_` marker below. Hash the
compact JSON after the single separating space, without the newline
or any reserialization. Compare debug and release byte for byte.
Require `synthetic: true`, and `qualification_evidence`, `promotion`,
`hardware_timing` and `deployment_authorized` false. The selected
archive files live in disposable local directories on one host;
their random store identities are not in the reports.

| Marker suffix and producer | Compact SHA-256 |
|---|---|
| [FILES](../../crates/reference/tests/folio.rs) | `2605b306d0ba9fd71aaa19d8c1d683fe2fd30365f7018f12ee86f2597551db20` |
| [PRICE](../../crates/goals/tests/folio_price.rs) | `cf846cf66eaf5bc49df8332f350ac9db17b83c5800c8452c98ef56256f966eec` |
| [PILOTS](../../crates/goals/tests/folio_pilot.rs) | `1a837012e865e79606961954c274bb845f48a053f78cb91a4e687143520b52e7` |
| [GROWTH](../../crates/goals/tests/folio_price/growth.rs) | `2c82d019425395dae13b8ba3e95b9e9fac01887a6fcf471958730b4fb4b9002f` |

`protocol_sha256` binds the initial protocol except in GROWTH, where
it binds the weekly challenge and `base_protocol_sha256` binds the
initial one. PRICE also pins the two planning inputs.

| Input | SHA-256 |
|---|---|
| Initial | `2f93645f30d630e6bf4f052950fbe408a2a201fa8ceecf9f97627329ee447f32` |
| Weekly | `c9e4a58642b250e1788fc85202e8b719e5fc52c49d4c930479f9c81573d4c09c` |
| [Repair](repair-plan.json) | `f68c3b835a4b357169b250a3fd9cd6af98999ac55f0da46855b734bc406ff308` |
| [Frontier](frontier-plan.json) | `cacdbb80c7f175fe5985047b741766d0edf7951eb7d8dc7407e072f33b5d81f7` |

The models have no observed service intervals. The file check uses
ordinary public queries as an oracle, not as a source available to
the archive reader. It is not a crash, power, concurrent operation or
multi-PB installation test.
