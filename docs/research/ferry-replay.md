# Replay temporary placement and one-time settlement

[Calendar proof](ferry.md) · [File trial](prefix-route.md) ·
[Offset codec](landing-codec.md) · [Service comparison](landing.md)

From Labs with its project environment and cached inputs, identical
in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test ferry --test landing --test prefix_route -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test ferry --test landing --test prefix_route -- --test-threads 1 --nocapture
cargo findings --check
```

Expect 11 checks per profile (1, 2 and 8 respectively). Require one
line per marker. Compare raw compact JSON bytes after the single
separating space, excluding the newline, **before** reserialization.
Require `synthetic:true` and `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized` false.

| Marker and source | Compact JSON SHA-256 |
|---|---|
| [QOREDB_FERRY](../../crates/goals/tests/ferry.rs) | `1c71a10b792ba832edd020ca2e65a336d57d0384937dab2bc3e3a02913940e98` |
| [QOREDB_LANDING](../../crates/goals/tests/landing.rs) | `e01fae17a15f1631796c4d0f653b4d2c450b468970c7932e530362a1bee2e0c6` |
| [QOREDB_PREFIX_ROUTE](../../crates/reference/tests/prefix_route.rs) | `b60d42c9a290bb45c5b642a482f4b348f7d8c60a31282fbc3bb4ba257ad141e1` |

| Input | File SHA-256 |
|---|---|
| [Ferry](ferry-protocol.md) | `63d35679a7128993cd5e1f4d90303a99ef1aa643140c82d025bf038fc4f3a5c7` |
| [Landing](landing-protocol.md) | `050d829b8a7dad858e1d97f27c96cff10b8b50ac5efbb4baa2cf91bb06e63819` |
| [Prefix route](prefix-route-protocol.md) | `03b2d864e7ac83391606639994219853bdd19bbd16a3efb06272eead7af89c64` |

Match each `protocol_sha256` to its input and check the cross-pins:
FERRY names Landing; LANDING names Ferry and Prefix route plus
the [Folio](folio-replay.md) repair and frontier inputs.
Require FERRY `variants` equal to LANDING `calendars`, and LANDING
`star_inputs` equal to those in [SLOT_PRICE](slot-replay.md).

The regression panel adds 52 checks and 16 pinned reports per profile.
Use the same test commands with these test targets:

* [Shoal](shoal-replay.md): `youngest`, `shoal_price`, `shoal`.
* [Slot](slot-replay.md): `slot`, `slot_price`, `spoke`.
* [Second growth](second-growth-replay.md): `keyspace_price`,
  `keyspace`, `path_lease`, `clock_page`.
* [Expansion](expansion-replay.md): `run_bounds`, `run_labels`, `rollover`.
* [Folio](folio-replay.md): `folio_price` (two reports), `folio_pilot`.

All inputs are generated. The test store uses temporary local files.
No timing, field qualification, release or deployment follows.
