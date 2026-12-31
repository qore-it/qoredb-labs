# Replay the first Keel integration

From Labs with the cached project environment. These commands are
the same in Nushell and Bash; tests create disposable local stores.
No old database directory, cloud identity or production checkout
is needed to exercise the [engine](../keel-engine.md).

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-features --all-targets --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --doc
cargo test --locked --offline -p qoredb-reference --lib next:: -- --test-threads 1
cargo test --locked --offline -p qoredb-reference --test keel --test keel_compare -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --lib next:: -- --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --test keel --test keel_compare -- --nocapture --test-threads 1
cargo findings --id keel
cargo findings --check
```

The unit checks include the [process-exit cases](../../crates/reference/src/next/crash.rs).
They relaunch the test executable and exit without unwinding at
named boundaries. These hooks are compiled only for unit tests.
Require all cases to pass, not just successful output of the
[growth marker](../../crates/reference/tests/keel.rs). The independent
[ordinary-engine comparison](../../crates/reference/tests/keel_compare.rs)
compares actual decisions, not precomputed outcomes.

| Artifact | SHA-256 |
|---|---|
| [Keel protocol](keel-protocol.md) | `4d76e46871e57cbd61711dbad03476cf0d0511a7bb145a22c7c7109b17f8c20d` |
| QOREDB_KEEL | `311d4f970bc224b6af9bf1359525a082588a49182a332c6697bfd0fdf54ac5dd` |

Compare exactly one line beginning with `QOREDB_KEEL` and a
space per profile. Hash its original JSON from `{` through `}`,
excluding the newline. Match `protocol_sha256` to the plan,
`synthetic:true` and false `hardware_timing`, `qualification_evidence`,
`promotion` and `deployment_authorized`. Keep raw `Keel growth`,
`Keel serial` and `Keel packed` byte meters separate: the ID bytes
in JSON vary by store. Compare logical work at the same readback
and durability rules, not as device timing.

Regression adds the [previous 42 integration targets](needle-replay.md)
with 112 checks and 49 pinned reports. Include ordinary `transactions`,
`forks`, `subscriptions`, `temporal_ranges` and `semantics` controls
and the reference library tests. See [results and limits](keel.md).
