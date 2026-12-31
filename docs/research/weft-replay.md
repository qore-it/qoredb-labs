# Replay Keel's paired index comparison

[Plan](weft-protocol.md) · [Engine API](../keel-engine.md#index-storage) ·
[Trial](../../crates/reference/tests/weft.rs) · [Results](weft.md)

From Labs with the cached project toolchain. Same commands for
Nushell and Bash, using generated data in temporary directories:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-features --all-targets --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib next:: -- --test-threads 1
cargo test --locked --offline -p qoredb-reference --test weft --test weft_semantics --test keel --test keel_compare -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --lib next:: -- --test-threads 1
cargo test --release --locked --offline -p qoredb-reference --test weft --test weft_semantics --test keel --test keel_compare -- --nocapture --test-threads 1
cargo findings --id weft
cargo findings --check
```

Require the [real child exits](../../crates/reference/src/next/crash.rs),
[bank-specific recovery cases](../../crates/reference/src/next/banks/tests/recovery.rs),
[semantic controls](../../crates/reference/tests/weft_semantics.rs) and
the ordinary-engine comparison in all three modes. The marker
comes from a separate end-to-end test; it alone cannot verify the
process exits. The [original 44 targets](keel-replay.md) include
`keel` and `keel_compare`, not `weft` and `weft_semantics`.
The allocation check uses the same fanout as the three layouts;
keep the first excluded 32-bit count and verify the two high
addresses with the [bank tests](../../crates/reference/src/next/banks/tests.rs).

| Artifact | SHA-256 |
|---|---|
| [Weft protocol](weft-protocol.md) | `8ff48cc483728049837cb6490910d4ebbbdff6e78f53251128da3a0e401df8c8` |
| QOREDB_WEFT | `3622711348466e16d98bff9fd9e8853976ec143ca2352eb7bc21305c409e9cfd` |

Compare exactly one `QOREDB_WEFT` line in each profile. Hash
the unmodified JSON after the marker and space, excluding the
newline. Require identical bytes, the matching protocol digest,
`synthetic:true` and false `hardware_timing`, `qualification_evidence`,
`promotion` and `deployment_authorized`. The three normalized logical
histories must be identical. Do not normalize away a changed intent
in a retry check: each store checks all original requests and all
changed requests against its own identity.

`Weft detail:` contains the separate measured byte counts, move
deltas and allocation snapshots. JSON-encoded random store IDs
affect lengths, and filesystem allocation is host-specific. Keep
these outside the structural digest. Reconcile each growth row's
`readback_bytes` to `index_write_bytes + control_write_bytes +
pack_write_bytes`. Add `index_syncs`, `control_syncs`, `pack_syncs`
and `directory_syncs` for counted syncs. Do not add `index_dir_syncs`
again. The measured files do not authorize provider or production work.
