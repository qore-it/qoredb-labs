# Replay unordered membership batching

[Service comparison](shoal.md) · [File model](shoal-files.md) ·
[Online game](thinnest.md) · [Age bound](youngest.md)

From the Labs root with the project toolchain and cached dependencies,
identical in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test shoal --test shoal_price --test youngest -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test shoal --test shoal_price --test youngest -- --test-threads 1 --nocapture
cargo findings --check
```

Expect twelve passing tests per profile, including reused map and
ordinary history controls. Require one line per marker, a single space
then compact JSON, byte-identical across profiles. Hash only the JSON,
without newline or reserialization. Check `synthetic:true` and
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` all false.

| Marker and source | SHA-256 of compact JSON |
|---|---|
| [QOREDB_SHOAL](../../crates/reference/tests/shoal.rs) | `c47401cfc6202f307b5b4e31f87110b076521c01d2542d3bad20c509b94f260e` |
| [QOREDB_SHOAL_PRICE](../../crates/goals/tests/shoal_price.rs) | `aedd81207dad5f6f545fb2d1ed49e73e7d027155ae19e0c6a8cbf08f16ef5fba` |
| [QOREDB_YOUNGEST](../../crates/goals/tests/youngest.rs) | `17ec1b037646ee9d79d641ed810150785282baa2a087703dc2a9fb2370fe7278` |

| Protocol | SHA-256 of file |
|---|---|
| [Shoal](shoal-protocol.md) | `bb4b21296f33f55ab01a69a40cd5bc6725294f7f8ffae83b722376fdc4a3ed36` |
| [Thinnest](thinnest-protocol.md) | `a2a580c4d3eda79860816b5e55782a9adcb08f8b4968803bd9f9a010d1e878b5` |
| [Youngest](youngest-protocol.md) | `768960f576b3f587de5b8ab58c38e41fce073fdbbeb031ef2d5cef90d09aae4b` |

Match `protocol_sha256` to Shoal for both SHOAL markers, Youngest
otherwise. In SHOAL_PRICE check `causal_protocol_sha256` against
Thinnest and `star_inputs` against [Slot](slot-replay.md). In
YOUNGEST check `shoal_protocol_sha256` against Shoal.

The separate regression panel replays Slot's three targets,
`folio_price` from [Folio](folio-replay.md), `run_labels` and
`run_bounds` from [expansion](expansion-replay.md), and `keyspace`,
`keyspace_price`, `path_lease` and `clock_page` from the
[second growth tests](second-growth-replay.md). These are generated
controls, not physical qualification.
