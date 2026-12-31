# Replay Twill

[Evidence and stop decision](twill.md) · [Frozen protocol](twill-protocol.md)

From Labs in its cached environment, identical commands for Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib twill -- --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib twill -- --test-threads=1 --nocapture
cargo test --locked --offline -p qoredb-reference --lib -- --skip twill --skip eyelet --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib -- --skip twill --skip eyelet --test-threads=1 --nocapture
cargo test --locked --offline -p qoredb-reference --lib eyelet -- --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib eyelet -- --test-threads=1 --nocapture
cargo findings --id twill
cargo findings --check
```

Run one profile at a time. The `twill`, `eyelet` and remaining library filters are disjoint.
Use the [Pleat panel](pleat-replay.md) for the six integration targets (omit `--lib`) and
doctests, and the [Clasp panel](clasp-replay.md) for ordinary engine controls. Check
the earlier pins starting at [Eyelet](eyelet-replay.md) and [Skein](skein-replay.md). Twill is
a private pricing replay over disposable local Keel Paired stores only: one trusted exclusive owner, no
physical reader across calls, no hostile root replacement, no user store or production/format/service change,
and no reuse of experimental stores. Check failures, not only a healthy marker.

| Artifact | SHA-256 |
|---|---|
| [Frozen protocol](twill-protocol.md) | `8f3c0e8a87411bf0fd21297b188ecee245f792ffad356673a9f6917ce18e62d1` |
| QOREDB_TWILL | `ffcb5f8ac145818f3498eabb0a23cf811d832de89146cd4f7e90904bd51f02c4` |

Expect exactly one `QOREDB_TWILL` line per completed profile. Hash the compact JSON after the prefix through
the last brace, excluding the newline; it is byte-identical across debug/release. Check `schema` =
`qoredb-labs/twill/v1`, `protocol_sha256`, `synthetic:true`, false `hardware_timing`, `promotion`,
`qualification_evidence` and `deployment_authorized`, and `budget_bytes_per_771` = 34,247,640.
The test separately checks the normalized history
pin `5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371`, Tuck access digests
`f05b171fa566c31287637efec14aa36981298ad8fde56acc00518a29700da23c` and
`53973b2d286af9da1b17d2ec0b02a47018828362b2912964b2e0b9b578a46962`, changes `[3837,12591]`, fresh
`[336,614]`, eligible comparisons `[9578,34183]`, distinct reads `[3509,13235]`, prior-phase reads 916,
518 observations over 514 packs, publications 260/257, pack reads 3/4626 and distinct 3/1170. Flags:
`free_fits:true`, `literal_items_fit:false`, `wire_fits:false` and `independent_wire_minima_compatible:false`.

In `tree/pleat/price/twill.rs`, `capture` replays Eyelet Compact traffic with Clasp Original and
`Policy::Off`; `items.rs` compares each changed node with up to three recent bases: literal leaf rows
(4 B header plus key/value), literal child links (68 B plus bounds), changed 52 B child pins, and recipe
tags (16 B node header plus one tag per item); rows + links + tags equal the exact recipe length, checked
by round trip. `cost.rs` charges: `Free` (89 B envelope only), `Rows`, `Pins`, `RowsPins` (rows + pins),
`Literals` (rows + links), `Wire` (rows + links + tags). A differential costs the envelope plus the
chosen charge. At age 0 pay the full framed length plus one age byte. A full read fetches only
that record; a differential read fetches the differential and its full base.
`cost() = input + 2 × output`, unrounded, with at most three consecutive replacements from one full base.
`RowsPins` has no marker flag: this relaxed charge discards link information, is not a codec, and its fit
is domain-dependent, not a universal verdict; inspect it only in detail.

`Twill detail:` holds `control`, `prices` and `exact`; keep it outside the pin and do not combine runs,
because random domain IDs shift JSON lengths and values vary between profiles even when flags agree.
`control` per phase has raw/shared pack bytes, non-index actual/shared, old free recipe, greedy
unrounded/pooled and greedy ages/input/output. `prices` per charge has `first`/`last`/`joint` as
`[fill, dispersed]` unrounded totals including other work, `joint_total`, `incompatible_credit`
(`joint_total - first[0] - last[1]`), `dispersed_index`, `max_other` (budget minus that index) and
`dispersed_fits`. `exact` replays Wire schedules for `first`, `last` and `joint` per phase: unrounded and
without-credit totals, pooled reference, input/base input/output, ages (0 = full), full output, row/link
literal and in-link pin parts, headers/tags, replacements not smaller than full, renewals, live
records/bytes, peak with staging, max changed bytes and restart records/bytes. These are deterministic
byte-model checks, not timing measurements; do not infer runtime speed. No promotion, qualification
evidence or deployment.
