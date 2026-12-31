# Replay shared membership publication and renewal

[Needle](needle.md) · [Twine](twine.md) · [Loom](loom.md) ·
[Selvedge](selvedge.md) · [Online tiers](selvedge-tiers.md)

The following commands run from Labs with its cached toolchain
in Nushell or Bash. No provider or peer execution is required.

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test needle --test twine --test selvedge -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test needle --test twine --test selvedge -- --nocapture --test-threads 1
cargo findings --check
```

The three targets run four tests, including the fixture check.
Require one complete line per marker followed by one space and
compact JSON. Hash the bytes from `{` through `}`, excluding the
newline, with no parsing or re-encoding. Check both profiles have
identical bytes. Require `synthetic:true`, and false `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`.

| Marker and source | Compact JSON SHA-256 |
|---|---|
| [QOREDB_NEEDLE](../../crates/reference/tests/needle.rs) | `520eaeaa04955e550a2742dd7f6269f6dcf66c92aaa9b1f2b8c98068e1bca3fb` |
| [QOREDB_TWINE](../../crates/goals/tests/twine.rs) | `498bfb86e0791461d7c6b4f965f5d4e3973bea0b90d733f1b28e509ff2e8828c` |
| [QOREDB_LOOM](../../crates/goals/tests/selvedge/loom.rs) | `060f41a0813ade64fbe43f5869644150d36b5cf0a803a2a879402a44b2cae59e` |
| [QOREDB_SELVEDGE](../../crates/goals/tests/selvedge.rs) | `315f44fde80bbcd8f13e60e582c70bfdf48364d29c814064c6bef577f825d7a6` |

| Frozen plan | File SHA-256 |
|---|---|
| [Needle](needle-protocol.md) | `36961c0e1e153ab8164a9530361e4a5729b7612c98543f19044219979f7baf26` |
| [Twine](twine-protocol.md) | `34b05c67152d4135ca72df208636c924e6c4c8607aadde0166ab5c468305e2fe` |
| [Loom](loom-protocol.md) | `dd2c6aa412491b56da134b057a0b409ee1d899766a4a5c73af28d13c37f3e22e` |
| [Selvedge](selvedge-protocol.md) | `105e07a10e258a3b122f8c6774d919a6c011c1562bdbde905cdf7afbb3a665ca` |

Compare each marker's `protocol_sha256` to the corresponding file.
All three model reports reference Needle. Loom and Selvedge agree
on Twine, the day and week, and the compact `rows` digest for each
history. Selvedge identifies the Loom and Apron plans; compare the
two sizes' control prices, clock, star inputs and repair and frontier
plans to [Apron](tenon-replay.md). Check the 7- and 21-visit reset
bounds against Rake on the same balanced names. Do not interpret
the real 12 B file rule as the modeled eight-byte stream, let alone
the 17-bit predicate-only relaxation.

For regression, include [the preceding 39 targets](tenon-replay.md)
in each profile: 108 more checks and 45 pinned reports. In particular
Tenon shares the [ordered answer codec](../../crates/reference/tests/tenon/answer.rs)
and Apron shares the [tier meter](../../crates/goals/tests/apron/traffic.rs).
Neither prior report should change. The tests do not qualify a
deployment, promise physical throughput or approve a production revision.
