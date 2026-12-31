# Replay Darn in the Keel engine

[Frozen comparison](darn-protocol.md) · [Mechanism](darn.md)
· [Cost](darn-cost.md) · [Public API](../keel-engine.md#bank-write-policy)

From Labs with its cached toolchain, in Nushell or Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --doc
cargo test --release --locked --offline -p qoredb-reference --doc
cargo test --locked --offline -p qoredb-reference --lib next:: -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --lib next:: -- --nocapture --test-threads 1
cargo test --locked --offline -p qoredb-reference --test darn --test darn_semantics --test keel_compare -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --test darn --test darn_semantics --test keel_compare -- --nocapture --test-threads 1
cargo findings --id darn
cargo findings --check
```

Use generated histories in disposable local directories. No cloud
account or production data is needed. Require the actual
[interrupted writers](../../crates/reference/src/next/banks/tests/stale.rs),
[small exhaustive oracle](../../crates/reference/src/next/banks/darn/tests/histories.rs),
[policy changes](../../crates/reference/tests/darn_semantics.rs)
and [ordinary-engine comparison](../../crates/reference/tests/keel_compare.rs)
in addition to the [workload](../../crates/reference/tests/darn.rs).

| Artifact | SHA-256 |
|---|---|
| [Darn protocol](darn-protocol.md) | `7cf206d4d5a5e94f998c1eed80dad3e235a475580edb2f89fcd9dfb8ff1c328e` |
| QOREDB_DARN | `867429ea3a075b7cbf05a89c2dd50a360634158095a81cf178ed960479a3d5a2` |

Hash the exact compact JSON after `QOREDB_DARN` and one space,
excluding the newline. Require a single occurrence per profile,
matching `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Compare bytes, not reparsed objects.
Require the five in-run comparisons to agree on logical outcomes,
page versions and sync counts. Random domain IDs and their intent
bindings are normalized only for comparison between different stores.
Each store still validates all original intents and changed retries.

The separate `Darn detail:` line contains the variable byte
counts, allocation and weighted sensitivities. Use
`comparison.growth_traffic` and `comparison.fixed_population_traffic`.
The two fixed-population series are deltas of the active handle
with a restart between them. A high-water mark is not additive.
To reproduce the [planning ceiling](darn-cost.md#why-not-tune-the-stripe-size-or-cache-the-input),
subtract `index_read_4096`, `index_probe_4096` and `index_write_4096`
from `sector_traffic.full_4096_bytes` and add `4096 × index_writes`
from that arm's growth work. Keep `index_readback_4096` in the total.

`Darn abandoned:` is a snapshot emitted by a test child before
exiting; `Darn recovery:` is the next handle, not a cumulative
total across processes. Do not discard the abandoned writes or
count a correction as a new decision.

The regression panel also replays the [previous 46 targets](weft-replay.md)
including the new Darn arm of `keel_compare`, and the 51 preceding
report pins. The ordinary comparisons cover `transactions`, `forks`,
`subscriptions`, `temporal_ranges` and `semantics`. None of these
tests establishes a production service rate or a device guarantee.
