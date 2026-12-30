# Replay local publication, refresh pressure and linked reads

[Bobbin](bobbin.md) · [Toll](toll.md) · [Recompose](recompose.md) ·
[Dogleg](dogleg.md)

From Labs with the project toolchain and cached inputs. The commands
are identical in Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test bobbin --test toll --test recompose --test dogleg --test dogleg_routes -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test bobbin --test toll --test recompose --test dogleg --test dogleg_routes -- --test-threads 1 --nocapture
cargo findings --check
```

Expect 18 tests per profile (9, 1, 1, 1, 6 respectively), including
fixture controls. Each marker occurs once, followed by a single space
and compact JSON. Hash from `{` through `}` inclusive without newline
or reserialization and compare bytes across profiles. Require
`synthetic:true` and `hardware_timing`, `qualification_evidence`,
`promotion`, `deployment_authorized` false.

| Marker and source | SHA-256 of compact JSON |
|---|---|
| [QOREDB_BOBBIN](../../crates/reference/tests/bobbin.rs) | `4e1903b17ad86addf2b03d25db0fc518f18347c7bd750ce6ce51ef01cc7cdf7a` |
| [QOREDB_TOLL](../../crates/goals/tests/toll.rs) | `2fc3feeb409c36f44c639c13a2299c3dd6868602e77dd544a5dda06f0cddb440` |
| [QOREDB_RECOMPOSE](../../crates/goals/tests/recompose.rs) | `e5aaef968c0afef998ed3351456ecb65056e247fd88cb1cf7f6a7fe03822282d` |
| [QOREDB_DOGLEG](../../crates/goals/tests/dogleg.rs) | `22a2f0d6603ac8b273541a53186f281ff8b200c63da142941794bf481e37df8f` |
| [QOREDB_DOGLEG_ROUTES](../../crates/reference/tests/dogleg_routes.rs) | `c37e89f5dc0aeb75244ffb935a283a2387c6babc94fed599fdffaa6ce7abbe1b` |

| Protocol | SHA-256 of file |
|---|---|
| [Bobbin](bobbin-protocol.md) | `e530c797af6cc723b0bb3c3f63a9cd0e6b314d4edf6409c6752caee50f205f87` |
| [Toll](toll-protocol.md) | `47afde897ec8cf9e78987a77a5fb89936e739a5e162ea9ebbad6f0b352f67eee` |
| [Recompose](recompose-protocol.md) | `029d4c602ba032db3f150dc06f58367ae483e0b9afb79c9204640dd2628865f2` |
| [Dogleg](dogleg-protocol.md) | `3be0794788570823b69c15859390d8ff9e62acbf89988768e0a9d87be9dc7663` |

Both DOGLEG markers bind the same protocol. DOGLEG also pins
Recompose, which pins Bobbin and Toll. Check the two price reports'
repair and frontier hashes against [Folio](folio-replay.md), their
`star_inputs` against [SLOT_PRICE](slot-replay.md), and their
`results[].control` against one another. Match TOLL `cases` to
RECOMPOSE `results[].pressure`. Match DOGLEG `class_bills` against
DOGLEG_ROUTES `pairs.class_bills` (31 masks × five loss classes ×
two placements). Match `fanout`, `parent_bytes` and `next_bytes`
to the last fitting and first overflowing encoded rows.

Regression panel: add the three [Ferry targets](ferry-replay.md) and
all 15 of its earlier targets in both profiles. These add 63 checks
and 19 pinned reports. The files are generated locally; no hardware
timing, field qualification or authorization follows.
