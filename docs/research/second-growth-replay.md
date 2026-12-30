# Replay the second growth comparison

[Common assumptions](second-growth-protocol.md) ·
[Transaction fragments](stripes.md) · [Receipt partitions](keyspace.md) ·
[Adaptive time lookup](clock-page.md) · [Grouped ranking](score-bands.md) ·
[Stalled readers](path-lease.md)

The fixtures are independent and generated. Recombine only costs with
matching units and workload, as in [the single service test](keyspace.md#one-service-test-not-separate-budgets).
Do not treat these as simultaneous performance measurements. They do
not qualify a store, storage technology, installation or deployment.

From the Labs root in the project environment with cached dependencies,
the same commands work in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test keyspace_price --test keyspace --test stripes --test clock_page --test score_bands --test path_lease -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test keyspace_price --test keyspace --test stripes --test clock_page --test score_bands --test path_lease -- --test-threads 1 --nocapture
cargo findings --check
```

Expect 18 passing tests per profile across the six targets, including
reused fixture checks. Each emits a single `QOREDB_` marker followed
by its suffix below, a space and compact JSON. Compare the raw JSON
bytes between profiles without parsing and reserializing. Hash from
`{` through `}` inclusive without the prefix or newline. Separately
parse the marker, require `synthetic:true` and `hardware_timing`,
`qualification_evidence`, `promotion` and `deployment_authorized`
all false.

| Marker suffix and source | SHA-256 of compact JSON |
|---|---|
| [STRIPES](../../crates/goals/tests/stripes.rs) | `c4c152ef80f24b34717d617051747f2b3e1e118b8a6fec0b90d4083354667d9b` |
| [KEYSPACE](../../crates/reference/tests/keyspace.rs) | `d63beab4a693d7373880c7dce9caed50d130bf5b25fdddcb95e282657b8a00eb` |
| [KEYSPACE_PRICE](../../crates/goals/tests/keyspace_price.rs) | `d8c25506066c96cbc2b9f01a292e9a9f55efcd906ec6260904bfb6b5fcbb9fd4` |
| [CLOCK_PAGE](../../crates/goals/tests/clock_page.rs) | `4527fc49c074dda68162b6b0dc166170be6118339c2ea00136dae43cacff2fc0` |
| [SCORE_BANDS](../../crates/reference/tests/score_bands.rs) | `118b45a90d029c97041a6b6235a4092f9bc38a66cd385e1d21d4524dc782a782` |
| [PATH_LEASE](../../crates/reference/tests/path_lease.rs) | `cf9664c1a1e5735fceb432c3f1aea0ecaa244bf58dbf69afb0638e90c9699206` |

Match each `protocol_sha256` to the corresponding plan. Both
KEYSPACE targets use one plan. The extra protocol fields on STRIPES,
KEYSPACE, KEYSPACE_PRICE and CLOCK_PAGE refer to the shared plan,
clock plan or the earlier controls below.

| Protocol | SHA-256 of source bytes |
|---|---|
| [Common](second-growth-protocol.md) | `fa6a4e85561c25368f373f6b85acf607e7584d69619fe5c727bc6965b6e802d1` |
| [Stripes](stripes-protocol.md) | `6a38e2f3aaf64e6aaf79fb47df63eb83d9bf7023e5560e6294bf4884c2ef78fa` |
| [Keyspace](keyspace-protocol.md) | `e9d4a0b1621c6605413fa0829625121b200558fb511bc250f65c07cc32e47cf1` |
| [Clock page](clock-page-protocol.md) | `4bb06fc7fd67050f5b44a6e84927a2387fdb6214ae4d69aec970fb2e54a5fee4` |
| [Score bands](score-bands-protocol.md) | `13e217f263b9da66715a866ad2d4720a03a7d23394c35812d2b92570d5dac0a3` |
| [Path lease](path-lease-protocol.md) | `131dbf017d5e287704dbec1d3a8e5cf9f94c9ab5e2c9a088bd9a88207142cb08` |
| [Page colours](page-colours-protocol.md) | `273e2396d50f0290cb943720dd5771383898acd646492c9bc818217842ede9f5` |
| [Folio](folio-protocol.md) | `2f93645f30d630e6bf4f052950fbe408a2a201fa8ceecf9f97627329ee447f32` |

The earlier [expansion](expansion-replay.md) and [Folio](folio-replay.md)
controls retain their existing commands and nine marker pins.
