# Replay Clasp

[Frozen plan](clasp-protocol.md) · [Evidence and stop decision](clasp.md)

From Labs in its cached environment (Nushell and Bash):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib next::clasp:: -- --test-threads=1
cargo test --locked --offline -p qoredb-reference --lib next::tree::pleat::price::clasp::matched_coverage -- --exact --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib next::clasp:: -- --test-threads=1
cargo test --release --locked --offline -p qoredb-reference --lib next::tree::pleat::price::clasp::matched_coverage -- --exact --nocapture
cargo test --locked --offline -p qoredb --test transactions --test forks --test subscriptions --test temporal_ranges --test semantics -- --test-threads=1
cargo test --release --locked --offline -p qoredb --test transactions --test forks --test subscriptions --test temporal_ranges --test semantics -- --test-threads=1
cargo findings --id clasp
cargo findings --check
```

Use the [Pleat panel](pleat-replay.md) for the full reference
library, integration controls and doctest in each profile. The
private stamp, choice of arm and preview are unit-test only.
Do not reuse the test stores. Corruption and removal target only
files generated in the test directories.

| Artifact | SHA-256 |
|---|---|
| [Protocol](clasp-protocol.md) | `ceb0b7ef2947b6a02589798845ef1dc3d9b2d14f2308402cc51a7300d1b7c969` |
| QOREDB_CLASP | `b5bbd1bc30629c9cea5c040f73fdbeaedb2fd9cf96815aa85a550cf1b41fe78b` |
| Normalized 1,542 decisions | `5bfb3af8ba5bbc148870fb34314e2134ac3d78a10f2d5b0aa145871e5e84e371` |

Require one `QOREDB_CLASP` line per profile, identical original
JSON bytes after the separating space through the last brace,
excluding the newline. Verify `protocol_sha256`, `synthetic:true`
and false `hardware_timing`, `promotion`, `qualification_evidence`
and `deployment_authorized`. Keep the earlier five report pins.
Check the separate failure tests; a matching healthy marker does
not show equivalence under loss.

`Clasp detail:` holds successive intervals in `original`, `wide`
and `covered`. Random IDs affect byte totals. `raw_file` has no
read-sharing credit. Reconcile the 4 KiB sensitivity as follows:

* `whole_direct = selected_shared + 2 × index_write_4k +
  non_index_shared`. The term for pack input in `non_index_shared`
  is `pack_shared_bytes`, not `pack_bytes`. It also includes control
  input and `other_writes_checked`. Never subtract the credit again.
* `pleat_pooled = pleat_pooled_read + 2 × pleat_pooled_write +
  non_index_shared`. Its read term includes older bases. This is an
  [optimistic packing](pleat.md) price, not the three-slot layout.
* `renewal_cold` uses Pleat's separate hindsight minimum, with
  unrounded transfers and free recipes, plus `non_index_shared`.
  For `renewal_plus_bodies`, group the covered **logical positions**
  by pack within each publication. This fixture has only fixed
  triples. Check first positions, counts and encoded lengths from
  `verify_pack` after reopen. Charge one `bytes_per_copy` per
  omitted group and no position-tree reads. Do not assume a
  position identifies a physical pack in any other workload.
