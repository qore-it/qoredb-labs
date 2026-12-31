# Replay Skein

[Evidence and stop decision](skein.md) · [Frozen protocol](skein-protocol.md)

From Labs in its cached environment, identical commands for Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib next::skein:: -- --test-threads=1 --nocapture
cargo test --locked --offline -p qoredb-reference --lib next::tree::pleat::price::skein::physical_parts_and_verified_reuse -- --exact --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib next::skein:: -- --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib next::tree::pleat::price::skein::physical_parts_and_verified_reuse -- --exact --test-threads=1 --nocapture
cargo findings --id skein
cargo findings --check
```

For a long panel, run the library and integration targets separately.
Use the [Pleat panel](pleat-replay.md)
for the full reference library, integration controls and doctests, and the
[Tuck](tuck-replay.md), [Clasp](clasp-replay.md), [Keel](keel-replay.md),
[Weft](weft-replay.md) and [Darn](darn-replay.md) guides for their pins.
The first test filter covers the faults and the two finite models.
The exact price test emits the marker. Check that the negative cases
passed as expected, not just that the marker appeared. The cache and
split policies are test-only. Use generated disposable stores.

| Artifact | SHA-256 |
|---|---|
| [Frozen protocol](skein-protocol.md) | `905bd2973128a8eb6efa11a52f83f5def8e864641afabff25a638875ab02f7ff` |
| QOREDB_SKEIN | `f605764fd89e39575acf9dd3009411de19630a2f53eedf7c27a77bf65efe6ed6` |

Expect one `QOREDB_SKEIN` line per profile. Hash the original compact JSON
after `QOREDB_SKEIN `, excluding the newline. Verify schema, `protocol_sha256`,
`synthetic:true`, false `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized`, and `budget_bytes_per_771` = 34,247,640. Keep the
Clasp normalized history pin `5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371`
(`arms.*.history`), Tuck access traces `f05b171fa566c31287637efec14aa36981298ad8fde56acc00518a29700da23c`
and `53973b2d286af9da1b17d2ec0b02a47018828362b2912964b2e0b9b578a46962`
(`off` and `triple` phases), and the earlier report pins. `Skein detail:`
byte totals vary between profiles because random domain IDs change JSON
lengths; keep them outside the pin and do not combine prices from runs.

`off` and `triple` both use complete triples. `one_two`, `two_one`
and `singles` use `1+2`, `2+1`, `1+1+1`. `packs` is 514 times the
number of parts. The phases are fill then dispersed. `trace` is the
SHA-256 of the concatenation of each observation's revision,
position/event/pair counts, read and write counts, then read ID/revision and
write ID, all little-endian 64-bit words; it is not application data. Other
counters: `index_calls` reads, `index_frames` writes, `new_pairs` fresh homes,
`publications` nonempty write observations, `pack_reads` actual calls,
`distinct_reads` sums distinct pack identities per observation, `hits`
counts verified cache reuse, `guard_index_calls` counts all index calls
on predecessor paths, and `extra_leaves` sums distinct terminal
predecessor leaves not otherwise read within each publication.

`Skein detail:` prices `fill` and `dispersed`, in bytes except sync and record
counters. `pack_read`/`shared_read`/`pack_write`/`control_read`/`control_write`
are pack and control traffic; `index_write` is encoded index bytes,
`index_selected` and `index_output_4k` are byte charges after 4 KiB rounding.
`peak_encoded` is maximum cached verified pack bytes (64 KiB cap, zero bypass
here). `shared_other` is non-index work less the duplicate-pack credit; `raw`
is selected index reads plus twice `index_write` plus non-index work.
`paired_shared`, `pleat_shared` and `pleat_pooled` are the Clasp/Pleat prices
after subtracting that credit. `ideal_full`, `ideal_leaf` and `ideal_no_guard_order`
are Pleat's unrounded cold estimates with full navigation, only the last
order leaf, or no guard order path, plus `shared_other`. Remaining fields are
renewals, restart records/bytes, live bytes and sync counts.

`hindsight` reports cuts `3`, `1+2`, `2+1`, `1+1+1` in order: `read_bytes`
and `read_calls` charge each demanded unit once per publication; `writes_checked`
pays copies and checks for new packs. `relaxed` chooses a cut per triple and
reads only demanded units; `relaxed_parts` counts that choice (74,183,0,257);
`strict` charges all parts once per demanded source triple per publication.
`legal` groups reads of original triple packs within eight decisions
without crossing ACK bases; `illegal` may pool across them, and
`joins` counts its joins. `faults` enumerates 64 masks x 7 demands x 4 cuts:
`whole_accepts` 420, `extra`/`mixed`/`skipping` per cut, 15 whole-lane
certificates and minimum 3 observed cells. These are counts, not bytes.
