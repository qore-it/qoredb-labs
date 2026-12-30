# Replay detached membership, outcome custody and aligned updates

[File boundary](slot-files.md) · [Repair](spoke.md) ·
[Price](slot.md) · [Line packing](line-share.md)

From Labs with the project toolchain and cached inputs, identical in
Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-goals -p qoredb-reference --test slot_price --test spoke --test slot -- --test-threads 1 --nocapture
cargo test --release --locked --offline -p qoredb-goals -p qoredb-reference --test slot_price --test spoke --test slot -- --test-threads 1 --nocapture
cargo findings --check
```

Expect six passing tests per profile, including the reused history
fixture. Require one compact JSON line for each marker. Hash only the
bytes after the marker and its single space, excluding the newline.
Require byte equality across profiles, `synthetic:true`, and
`hardware_timing`, `qualification_evidence`, `promotion` and
`deployment_authorized` all false.

| Source and marker | Compact SHA-256 |
|---|---|
| [QOREDB_SLOT](../../crates/reference/tests/slot.rs) | `a69854418921c80902ea84d2856b53091fb479a63296f3ea08b9bb357837f04e` |
| [QOREDB_SLOT_PRICE](../../crates/goals/tests/slot_price.rs) | `471a985001c74fd0a85851aff0c785b2806179cdae5de655b68b35e33f8c7314` |
| [QOREDB_SPOKE](../../crates/goals/tests/spoke.rs) | `367d2a0984440eadb6122cbb8f158fec9ef3f6b075a129c8970e5424c390242a` |

| Plan | File SHA-256 |
|---|---|
| [Slot](slot-protocol.md) | `b1403bbadd8bdc017e3c91960344a5ddff2fe1a3fe32afe8f73e896a91d3b636` |
| [Spoke](spoke-protocol.md) | `837e50b4211c15a7a54e8231e4e24bf3bfb23c0ab19baebed8079ff6c4969f00` |
| [Line sharing](line-share-protocol.md) | `526f2b41fd2cf991812cdc048a08ac9ce51abf8b8a63d468b1ec062d75a4e39c` |

Match `protocol_sha256` to Slot for the two SLOT markers, Spoke
otherwise. SLOT_PRICE additionally binds `spoke_protocol_sha256`
and `line_protocol_sha256`. Compare its `star_inputs` to SPOKE's
`star_series_k2_to_14` by `k`. The price's `input`, `source`,
`target` and `probe` must equal `k × rotations`, `base_total_reads`,
`base_total_writes` and `worst_single_symbol_degraded_reads`,
respectively. These count a whole balanced rotation under one
loss pair, except `probe`, which is the worst single request.

The arithmetic reuses the [Folio ledger](folio-service.md).
It does not send the file trial through a storage cluster or
establish hardware amplification. For prior controls see the
[second growth replay](second-growth-replay.md), `folio_price` in
[Folio](folio-replay.md), and `run_labels` and `run_bounds` in
[expansion](expansion-replay.md).
