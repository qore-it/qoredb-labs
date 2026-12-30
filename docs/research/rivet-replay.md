# Replay causal hints and correction pressure

[Rivet](rivet.md) · [Vise](vise.md) · [Ballast](ballast.md)

From Labs with the cached project toolchain. Identical for Nushell
and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test rivet --test vise --test ballast -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test rivet --test vise --test ballast -- --nocapture --test-threads 1
cargo findings --check
```

Expect four passes per profile (2, 1, 1) and one line per marker.
Compare compact JSON byte-for-byte from `{` through `}`, excluding the
marker, space and newline. Require `synthetic:true` and all of
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false. No private history or field equipment.

| Marker and target | Compact JSON SHA-256 |
|---|---|
| [QOREDB_RIVET](../../crates/reference/tests/rivet.rs) | `22536d5eff9816083e963c755ec3202161200752097dd4e9a15785e1b8d92f74` |
| [QOREDB_VISE](../../crates/goals/tests/vise.rs) | `59b8e9de1d57972171e5b76564c606714ff08c52dd9365293c4200d45eed573b` |
| [QOREDB_BALLAST](../../crates/goals/tests/ballast.rs) | `5bb62d7de5fe33d52950737ca0ae32d03f6a7c2ee244a7a3d15045c7d8f76984` |

| Input | Protocol SHA-256 |
|---|---|
| [Rivet](rivet-protocol.md) | `8d76c26df52052ef7d32ba0c973ea9acef8baca2dafbbc14283d4be67ba77296` |
| [Vise](vise-protocol.md) | `9f37da994ac8d3e6deefc0242fd1dc22edb5913d089cfcd78d84b52bced62c50` |
| [Ballast](ballast-protocol.md) | `175910a8cff3574c3d582848a67230371ecac09a7233ef7c70a8445d667bc6cc` |

Both models pin Rivet. BALLAST pins Vise, [Crowding](inlay-replay.md)
and the [Folio](folio-replay.md) repair and frontier inputs. Compare
`star_inputs`, day, week and `panels[].control` with CROWDING. Check
VISE `rows[].old_names` against those control rows and `rows[].cases`
against the full `panels[].cases[].vise.pressure` objects in BALLAST.
The file arm supplies 36 slots and 88 B tape records. The 28-slot
screen is a control. The small file continuations are not two PB tests.

For the regression panel add [Inlay's three targets](inlay-replay.md)
and its 24 earlier targets. They add 90 passes and 28 pinned reports
per profile. Tests use local generated files; no ordinary format,
candidate, qualification or operating limit is changed.
