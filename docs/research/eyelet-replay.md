# Replay Eyelet

[Evidence and stop decision](eyelet.md) · [Frozen protocol](eyelet-protocol.md)

From Labs in its cached environment, identical commands for Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib eyelet -- --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib eyelet -- --test-threads=1 --nocapture
cargo test --locked --offline -p qoredb-reference --lib -- --skip eyelet --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib -- --skip eyelet --test-threads=1 --nocapture
cargo findings --id eyelet
cargo findings --check
```

The `eyelet` filter covers layout and price tests and emits the marker; run the
remaining reference library separately per profile. Use the [Pleat panel](pleat-replay.md)
for integration controls (omit `--lib` for those) and doctests, and
the [Clasp panel](clasp-replay.md) for ordinary controls. Eyelet is a private test layout for
disposable local Keel Paired stores only: one trusted exclusive owner, no
physical reader across calls, no hostile root replacement, no user store or
production/format/service change, no reuse of experimental stores. Check
failures, not only a healthy marker.

| Artifact | SHA-256 |
|---|---|
| [Frozen protocol](eyelet-protocol.md) | `4585d89e9b3b56366d57ddfd993cda3e604d8c06f458287a4b38a9d2b20d4660` |
| QOREDB_EYELET | `30043c552eb2a437c79724b3782b76bd9bdb54f26d43140a11de3417775028ef` |

Expect one `QOREDB_EYELET` line per profile. Hash the compact JSON after the
prefix through the last brace, excluding the newline; it must be byte-identical
across debug/release. Check `schema` = `qoredb-labs/eyelet/v1`, `protocol_sha256`,
`synthetic:true`, false `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized`, and `budget_bytes_per_771` = 34,247,640. The marker
holds structural facts and fixed checks only, with no byte prices: phases
`fill` then `dispersed` for arms `original`,
`compact`, `wide` and `direct` (original JSON; compact 10 B event refs; extended
refs with forced order reads; extended layout with direct reads). Arm fields are
access trace, index calls/frames/new pairs/switches, order calls/frames/lookups,
direct/diverted reads and pack reads/distinct packs, plus `dispersed` checks and
`order_calls_avoided` (13,878). The test separately verifies normalized history pin
`5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371`, Tuck access
digests `f05b171fa566c31287637efec14aa36981298ad8fde56acc00518a29700da23c` and
`53973b2d286af9da1b17d2ec0b02a47018828362b2912964b2e0b9b578a46962` where asserted,
and earlier report pins.

`Eyelet detail:` holds byte rows per arm and phase and is not pinned; keep
domain-dependent JSON lengths outside the pin and do not combine prices from
runs. `file_total` is raw uncredited `selected + 2 × index_write + non_index`
(selected index reads, whole index bytes, and non-index work including pack and
control input plus twice pack and control writes). `order_input`/`order_write`
are actual order traffic inside it. The hypothetical
one-read-per-publication duplicate-pack credit (`pack_bytes - pack_shared_bytes`)
is applied to each arm: `other_shared`, `paired_shared`, `whole_pool_cold`,
`pleat_direct`, `pleat_pool_cold` and `ideal_cold` subtract it;
`ideal_free` keeps verified writes and drops all input. `paid_order_4k`
includes shared order reads and twice the output at 4 KiB. These
are conditional prices, not observed savings. `renewals`, `live_bytes`,
`cold_restart_max`, `cold_restart_bytes` and sync counts stay separate.

The `radix` object is a separate deterministic std-only pricing control for a
persistent radix-4 selector over actual fixed triples (updates, cold selection,
height growth): 38 B header, up to four 45 B leaf entries (position implicit) or
four 52 B child links, dense variable nodes shaped only by pack count and
height, no retained locator directory. Lookup/append reads, unique shared nodes,
emitted and height-growth nodes (no old node reads on growth) are literal node
bytes and 4 KiB per shared-read or twice per written node. `projected_file`
substitutes only the old order path in `file_total`:
`file_total - order_input - 2 × order_write + radix.read + 2 × radix.bytes_out`;
`projected_4k` only in `paired_shared`:
`paired_shared - paid_order_4k + 4096 × (radix.shared_nodes + 2 × radix.nodes_out)`.
All non-order costs are unchanged. The Direct projection replaces
only order work it actually performed; direct hits are not counted
as radix lookups. Do not replace variable-width addressing by division
outside that control. No promotion, qualification evidence or deployment.
