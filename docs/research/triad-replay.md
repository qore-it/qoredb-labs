# Independent custody replay

[Findings](triad.md) · [Service arithmetic](triad-service.md) ·
[Initial comparison](triad-protocol.md) · [Four-zone relaxation](triad-floor-protocol.md) ·
[Domain-count diagnostic](triad-horizon-protocol.md)

From Labs with the project toolchain and cached dependencies, the same
commands work in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --locked --offline -p qoredb-goals -p qoredb-reference --test triad_bounds --test triad_cost --test triad_cut --test triad_floor --test triad -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test triad_bounds --test triad_cost --test triad_cut --test triad_floor --test triad -- --test-threads 1 --nocapture
cargo test --locked --offline --release -p qoredb-goals -p qoredb-reference --test triad_bounds --test triad_cost --test triad_cut --test triad_floor --test triad -- --test-threads 1 --nocapture
```

Expect 14 passing tests in each profile. Each of the six markers
`QOREDB_TRIAD_` plus the suffix below occurs once per profile. Compare
the compact JSON **bytes** after the space through the closing brace,
without a newline or reserialization. Check SHA-256, then parse. Require
`synthetic: true` and `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized` all false. These are generated
files and finite models. Neither an old timing packet nor an external
device, service or credential is required.

| Suffix and source | Compact SHA-256 |
|---|---|
| [BOUNDS](../../crates/goals/tests/triad_bounds.rs) | `e5e7f6fed4748b6dca7181353647513def7d64a15f5d6471b12998a0cfb49911` |
| [CUTS](../../crates/goals/tests/triad_cut.rs) | `f24006a068474abe060d779f7e5821e00d66d27c495804a0606c924d0ee21edd` |
| [COST](../../crates/goals/tests/triad_cost.rs) | `6ce1950828f1e23d278ef4adf83cb54637afdb9e60c693a2389a6cd09e255e23` |
| [FLOOR](../../crates/goals/tests/triad_floor.rs) | `5cf8787b14ebc53f9a40568be2e563170a2702ed9e4e656cf17c01d97caec27e` |
| [HORIZON](../../crates/goals/tests/triad_cost/horizon.rs) | `210d8620f86416a78c5a87f301d494960c3dea8ec643e0aab88b84ae451b068a` |
| [FILES](../../crates/reference/tests/triad.rs) | `2198d2ea1729b885c92836511e4765b9d66715b5fca16717de34ede9f0f77c22` |

`protocol_sha256` binds the initial comparison except for FLOOR and
HORIZON, which bind their respective supplements. FILES additionally
binds the floor supplement. COST and HORIZON bind both input plans.

| Input | SHA-256 |
|---|---|
| Initial comparison | `5ee6effe529f2657b0a8b40d2b1c241fe63ded8eece8c136296f6970097d6a8a` |
| Four-zone relaxation | `b6673535f12930ea29a6bedf3327a4611abb6a45c37f6203b0e36550b230a393` |
| Domain-count diagnostic | `8c19b2f01a12ee145d2c2bcb1f66c66667639e0b9525686f4f900d331fda1f63` |
| [Mix](mix-plan.json) | `98108fc140bc14da772215d07669a54863e28346cf48efcae2480bd5ecad6f7a` |
| [Repair](repair-plan.json) | `f68c3b835a4b357169b250a3fd9cd6af98999ac55f0da46855b734bc406ff308` |

The file probe uses temporary directories, the ordinary branch fixture,
fixed-width encodings for randomly generated identifiers and local
Unix metadata checks. The reports contain counts and lengths, not the
random file or store identities. Do not expect the temporary files to
have identical content across runs.
