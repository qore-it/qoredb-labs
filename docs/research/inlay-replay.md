# Replay shared sectors and two-direction routing

[Inlay](inlay.md) · [Crowding](crowding.md) · [Tandem](tandem.md)

From Labs with the project toolchain and cached inputs. Identical
commands for Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test inlay --test crowding --test tandem -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test inlay --test crowding --test tandem -- --test-threads 1 --nocapture
cargo findings --check
```

Expect seven passing tests per profile (5, 1 and 1). Require one
complete line per marker, a space and compact JSON. Hash from the
opening `{` to closing `}` inclusive, excluding the newline. Compare
raw bytes before parsing; require `synthetic:true` and `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized` false.

| Marker and test | Compact JSON SHA-256 |
|---|---|
| [QOREDB_INLAY](../../crates/reference/tests/inlay.rs) | `d6b49bbbb8334db4e1cc263c3e9a180998d24a9e99b63ca2814b32e045086414` |
| [QOREDB_CROWDING](../../crates/goals/tests/crowding.rs) | `637a73fd7d3d6c900594dcd50758bc598a7bcc9686a4d318e73ff918887152b1` |
| [QOREDB_TANDEM](../../crates/goals/tests/tandem.rs) | `3501929f8046a6fcd6d852e7b4cea5c9e05d8e5368ea8e20b6da8ad92c5dc333` |

| Input | Protocol SHA-256 |
|---|---|
| [Inlay](inlay-protocol.md) | `2b259b2bd45c08bb6b838e7daae7ee6e88ea75acaafb9cde609106a571fbc82c` |
| [Crowding](crowding-protocol.md) | `8fa076418d78cab654efcd538beba83a0ce94863e15050df3c60f596a55d5fec` |
| [Tandem](tandem-protocol.md) | `aaabbe02a1702502efaeff3a36367d1bacca2f1538631c7efa6c72d1183066dd` |

Check both models' `inlay_protocol_sha256` and the common counts of
old names (`panels[].control.old_names` versus `rows[].old_names`).
CROWDING pins [Recompose](recompose-protocol.md), the repair and
frontier inputs from [Folio](folio-replay.md) and shares `star_inputs`
with [SLOT_PRICE](slot-replay.md). Its `panels[].control` must equal
RECOMPOSE `results[].control`.

The regression panel adds [page_colours](expansion-replay.md) and
the five [Bobbin targets](bobbin-replay.md) plus their 18 previous
targets: 83 more checks and 25 pinned reports per profile. The test
files are generated locally. The rate and information comparisons
are not one deployment, certification or representative history.
