# Replay the Tuck comparison

[Result](tuck.md) · [Protocol](tuck-protocol.md) · [Layout](tuck-layout.md)
· [Meter](../../crates/reference/src/next/tree/tuck/screen.rs)

From Labs in its cached project environment, in Nushell or Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib next::tree::tuck:: -- --test-threads=1 --nocapture
cargo test --locked --offline --release -p qoredb-reference --lib next::tree::tuck:: -- --test-threads=1 --nocapture
cargo findings --id tuck
cargo findings --check
```

For the regression panel replace `--lib next::tree::tuck::` with
`--lib --test keel --test keel_compare --test weft --test weft_semantics --test darn --test darn_semantics`
in each profile. This also exercises the real earlier formats'
process exits. The new layout and its interruptions are modeled;
the real temporary stores have only Paired or Darn bytes in this
comparison. No account, storage fault privilege or field data is needed.

| Artifact | SHA-256 |
|---|---|
| [Protocol](tuck-protocol.md) | `c20cfb87166a7ca860256288cbb244cc3b78db6e23a265a49c770403e1aaae9b` |
| QOREDB_TUCK | `a10eee84223ea800b0db02e6ca923ce6386a644a8917fa7ca89a542dede5af28` |

Require one `QOREDB_TUCK` line per profile. Compare the original JSON
after the space, excluding the newline. Verify the protocol hash,
`synthetic:true` and false `hardware_timing`, `promotion`,
`qualification_evidence`, `deployment_authorized`. Check the
[Keel](keel-replay.md), [Weft](weft-replay.md) and [Darn](darn-replay.md)
reports against their own pins. The structural access digest includes
each observation's revision, position count, event count, pair count,
read and write counts, then each read ID and revision and each write
ID, in order, as little-endian 64-bit words. It is not a digest of
application data. Never substitute a matching marker for the tests.

In `Tuck detail:` each array has two **intervals**, not two whole
stores. `whole[i].control` and `sparse[i].control` use actual work
with a credit for repeated selected reads. `whole[i].packed` models
those same whole-page accesses with new locations. Control prices
and totals are bytes; `selected_blocks`, `written_blocks`,
`readback_blocks` and the stock block counts are in 4 KiB units.
Only the stock is cumulative. `max_changed_pages` is not a replay
length in transactions. The image counters exclude observation,
independent graph audits, post-run reopen challenges and test faults.

To reproduce the pooling relaxation, sum **control** frame bytes
within each publication and round up once there, not once at the
end. `packed.frame_bytes` includes the new links and is **not**
the numerator. The sum of ceilings must cover `control.frame_bytes`
with less than one extra block per switch. Charge `pooled_write_blocks`
twice. Add either `pooled_read_blocks` at 4 KiB plus actual non-index
work, or just twice `control.pack_write + control.control_write`
when granting all input free. Do not add both rows. Random domain
IDs affect JSON lengths, so byte totals and placements remain outside
the structural pin.
