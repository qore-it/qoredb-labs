# Replay bounded carries and the joint routing test

[Shuttle](shuttle.md) · [Pitch](pitch.md) · [Cleft](cleft.md) ·
[Thimble](thimble.md) · [Clamp](clamp.md)

From Labs with the cached project toolchain. Same commands in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test shuttle --test pitch --test cleft --test thimble -- --nocapture --test-threads 1
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test shuttle --test pitch --test cleft --test thimble -- --nocapture --test-threads 1
cargo findings --check
```

Expect six passes per profile. The `thimble` target includes Clamp.
Require one line per marker, a single space and compact JSON. Hash
the bytes from `{` through `}` inclusive, without the newline. Check
equality before parsing. Require `synthetic:true` and `hardware_timing`,
`qualification_evidence`, `promotion` and `deployment_authorized` false.

| Marker and source | Compact JSON SHA-256 |
|---|---|
| [QOREDB_SHUTTLE](../../crates/reference/tests/shuttle.rs) | `a7285327ab242a5bd50b159f50d978a95198cd2d791718d564228b4e92691ab5` |
| [QOREDB_PITCH](../../crates/goals/tests/pitch.rs) | `eef02fa5ab944fcc83e6b0ff3faa53f0ab398aafbe5c481c86bcfa9485e290bb` |
| [QOREDB_CLEFT](../../crates/goals/tests/cleft.rs) | `c5f018bd984a8bbe7f41d57c9832fed4a6e3e1bc8691f51772340c19f9da7e95` |
| [QOREDB_THIMBLE](../../crates/goals/tests/thimble.rs) | `bb87144dc249332946b384ad973f3b728194c7bbdc5d1f63523bd6292779d29d` |
| [QOREDB_CLAMP](../../crates/goals/tests/clamp/joint.rs) | `32ac442f19c5e9766822c77d0d835450360e8d4310674ffe0e7ecd20e3d66a9c` |

| Input | Protocol SHA-256 |
|---|---|
| [Shuttle](shuttle-protocol.md) | `a1685ec64b7ac3ed651761685e7176261e85e254d64a2d29927fe46a4da14ff1` |
| [Pitch](pitch-protocol.md) | `37437b123efefa832d475dab3f52fc25ec5a8e771bcc19d0869eef974a10323d` |
| [Cleft](cleft-protocol.md) | `e43ab5ddd5c99ca786b793ed533f609f932eadf948ffa20bfe0f96b5f166f3e7` |
| [Thimble](thimble-protocol.md) | `f87c2c09ea7a34662c9a4a34c6d4388060749bf178391f7073ee92f6ee87a0a1` |
| [Clamp](clamp-protocol.md) | `9ad192c4280b8480d5c0ecdac342153e348cad5f2fc6fbdbddf84067349a48bd` |

Pitch and Cleft pin Shuttle. Thimble pins all three, [Ballast](rivet-replay.md)
and the [Folio inputs](folio-replay.md). Clamp pins Pitch, Cleft and
Thimble. Match both price panels' `control` rows to BALLAST and
THIMBLE `star_inputs` to [SLOT_PRICE](slot-replay.md). Check days,
weeks, old counts, file geometry, CLEFT `rows[].one_page` against
THIMBLE `panels[].prices.one_page`, and Pitch's `construction` against
Thimble. Both price panels must match Pitch's `rows[].grid_sha256`
(174 compact population objects per size, ascending capacity then
radius, each followed by a newline). The extended Clamp grid is separate.

The regression panel adds [Rivet, Vise, Ballast](rivet-replay.md)
and their 27 earlier targets: 94 additional checks and 31 earlier
pinned reports per profile. Generated files and conditional counts
only; no physical inventory, field qualification or authorization.
