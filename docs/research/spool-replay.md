# Replay factored membership, vacancy and line prices

[Spool](spool.md) · [Heddle](heddle.md) · [Fret](fret.md) ·
[Notch](notch.md) · [Welt](welt.md)

From Labs with the cached project toolchain. Same commands in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test spool --test heddle --test notch -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test spool --test heddle --test notch -- --nocapture --test-threads 1
cargo findings --check
```

Expect four passes per profile. The `notch` target emits FRET, NOTCH
and WELT for the same population grid. Require one line per marker,
a space then compact JSON. Compare raw bytes from `{` through `}`
without the newline before parsing. Require `synthetic:true`,
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` false.

| Marker and source | Compact JSON SHA-256 |
|---|---|
| [QOREDB_SPOOL](../../crates/reference/tests/spool.rs) | `05f91d635880cf8fdb46571b8b544c155df7b823814b7d76e32827b1f1b716ba` |
| [QOREDB_HEDDLE](../../crates/goals/tests/heddle.rs) | `5414cb65a6c68a95eea276dc3399e0d706f690f883c487408e38277666ed3f5c` |
| [QOREDB_FRET](../../crates/goals/tests/fret/population.rs) | `90bc5a806e1029372f58d4553ae65b97c66fcaee0e08a1e6e58b62d64df2e55f` |
| [QOREDB_NOTCH](../../crates/goals/tests/notch.rs) | `bfaeada92c3b6f2af34c63180a9b15ccb93340638f2432f53cd00d41805a3aa4` |
| [QOREDB_WELT](../../crates/goals/tests/notch/welt.rs) | `fdd6c74eb8202416b9b212ced70999b636e21f68542cbbeecb082ddb5ca164be` |

| Protocol | File SHA-256 |
|---|---|
| [Spool](spool-protocol.md) | `7716ac3cca0d2a9acd21a3f9e2b817e653112a9c108f81acc103f2a578c37cb7` |
| [Heddle](heddle-protocol.md) | `b12b3045abdcba48cf8f45e6b922c0497356577a1676f8858c7cb650a59c9943` |
| [Fret](fret-protocol.md) | `f4a3d8341f1673f43803f19765d1ce10fd771dfe2dbab6698cb24b528d7c5602` |
| [Notch](notch-protocol.md) | `1d6f2fa6238bd34638ddb485fe5703f80aff22de19de40d8594f4fcc84872c32` |
| [Welt](welt-protocol.md) | `356aed9995fd2fff6c7f0cb74aae673dae96ff149942103e91db0a54c4add833` |

Spool pins Heddle; compare both tile widths and twice the short
tile scan to the populated name read. Fret pins Spool and Pitch.
Notch pins Spool, Heddle, Fret, Thimble, the repair and frontier
inputs. Welt pins Heddle, Fret and Notch. Match the two price panels'
`control` with THIMBLE, and compare Notch's `control_prices` and
`star_inputs` with the same earlier report. Check `pitch_grid_sha256`
against PITCH and `grid` across all three population reports. The
[grid encoder](../../crates/goals/tests/fret/population.rs) includes
both memory limits and the simultaneous stock witness, not just
geometry. Check old counts, day, week and the Pitch construction.

The regression panel adds [Shuttle's four targets](shuttle-replay.md)
and its 30 earlier targets: 100 more checks and 36 earlier pins per
profile. Local generated files and conditional rate models, not
hardware measurements, authorization or production qualification.
