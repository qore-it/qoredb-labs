# Replay authoritative minima and online storage profiles

[Tenon](tenon.md) · [Lintel](lintel.md) · [Rake](rake.md) ·
[Apron](apron.md) · [Tier accounting](apron-tiers.md)

From Labs with the cached project toolchain. Identical commands for
Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test apron --test tenon -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test apron --test tenon -- --nocapture --test-threads 1
cargo findings --check
```

The two targets run four tests, including the shared fixture and
waiting-area checks. Require one complete line per marker, a space
and compact JSON. Compare raw bytes from `{` through `}`, without
the newline. Require `synthetic:true` and false `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized`.

| Marker and source | Compact JSON SHA-256 |
|---|---|
| [QOREDB_TENON](../../crates/reference/tests/tenon.rs) | `bef1af801ffb85d006bc4a5f829e96df81be082a6daff55cb3724d4b206e44d2` |
| [QOREDB_LINTEL](../../crates/goals/tests/apron/lintel.rs) | `3e6413e2ad80a4ee5ad55b2fb4711c1db916278271085ec270d1528df43edb9a` |
| [QOREDB_RAKE](../../crates/goals/tests/apron/rake.rs) | `81c2396fca201c0db40b9ae18310cb319a21b615e1dc2d60a2335135f20a5640` |
| [QOREDB_APRON](../../crates/goals/tests/apron.rs) | `98e49bc76e2e3fb0b189117fcd39c31d1fbc0a49f894873bb99feda0c23c603e` |

| Protocol | File SHA-256 |
|---|---|
| [Tenon](tenon-protocol.md) | `0e7f142b604150169ac6f0e374b2f2a94dcf12de27c61d83c25c108718d596e1` |
| [Lintel](lintel-protocol.md) | `953043aa4b07ab8d735e49c07e5c28ce533b8940f14afaa0d1c20730d409eef2` |
| [Rake](rake-protocol.md) | `04070dd08bbacc91d323d538d021793ff9683c76f5ef827f6210316d9ed7417b` |
| [Apron](apron-protocol.md) | `bd5596df7b8ceff66ce8e28f6a0e497155c561e85663e038eb8729a430ef38f4` |

All three model reports pin Tenon. Lintel and Apron share the
[Fret distributions](../../crates/goals/tests/fret/population.rs).
Compare their grid digests with FRET, the `advice_sha256` arrays
with one another, and the control prices, old counts, Pitch grid,
star inputs, Frontier and repair hashes with [Notch](spool-replay.md).
Check `rake_proof_sha256` against RAKE `proof_sha256`. The inner
digest covers only the compact `proof` object including the price
vectors. Recompute every shortest partition with the forward
recurrence in [Rake](rake.md); no optimizer trust is required.

The regression panel adds [Spool's three targets](spool-replay.md)
and its 34 earlier targets, another 104 checks and 41 pinned reports
per profile. The file comparison is local. Neither the test commands
nor the modeled AWS and local profiles access a provider, run a
fault campaign on hardware or authorize a deployment.
