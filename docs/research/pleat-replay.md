# Replay Pleat on Keel's two growth intervals

[Question](pleat-protocol.md) · [Representation](pleat-layout.md)
· [Results](pleat.md) · [Earlier controls](tuck-replay.md)

From Labs with the cached toolchain, commands for Nushell and Bash:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features --locked --offline -- -D warnings
cargo test --locked --offline -p qoredb-reference --lib --test keel --test keel_compare --test weft --test weft_semantics --test darn --test darn_semantics -- --test-threads=1 --nocapture
cargo test --release --locked --offline -p qoredb-reference --lib --test keel --test keel_compare --test weft --test weft_semantics --test darn --test darn_semantics -- --test-threads=1 --nocapture
cargo test --locked --offline -p qoredb-reference --doc
cargo test --release --locked --offline -p qoredb-reference --doc
cargo findings --id pleat
cargo findings --check
```

For only the new tests, replace `--lib` through the last test name
with `--lib next::tree::pleat::`. The full panel exercises the
actual prior layouts and their interrupted writers. The new layout
is a byte model with simulated faults, never a format selected by
the application. Use disposable local inputs only.

| Artifact | SHA-256 |
|---|---|
| [Frozen protocol](pleat-protocol.md) | `ed96f11538f9b390e4ea30ccd6447c1fe1e00123c56007d70b3ab69c6e9101c8` |
| QOREDB_PLEAT | `5df10d853fbb1cb3bc59956394ec61598b8b04500d1751ffc7b408a9399e8b6d` |

Expect exactly one `QOREDB_PLEAT` line per profile. Hash the exact
compact JSON following the space without the newline. Compare the
bytes across profiles, `protocol_sha256`, `synthetic:true` and false
`hardware_timing`, `promotion`, `qualification_evidence` and
`deployment_authorized`. Require both access digests from Tuck and
the unchanged [Tuck](tuck-replay.md), [Keel](keel-replay.md),
[Weft](weft-replay.md) and [Darn](darn-replay.md) report pins. The
structural report is not a substitute for the counterexamples.

`Pleat detail:` holds two successive intervals. `stock` contains
end and peak observations, not incremental traffic. Record the
domain-dependent details separately from the pin. For each interval:

* `non_index.total` is pack and control input plus twice the pack
  and control writes. `physical.direct` adds the control allowance,
  direct selected reads and twice direct output. The allowance is
  only for the modeled direct representation. The two optimistic
  models grant extra addressing, control growth and reclamation free.
* `pooled.cold` keeps all non-index work. `free_index_input` removes
  selected index reads, not readback. `free_all_input` keeps writes
  **and their checks**. The ideal `oracle` results are unrounded
  byte minima for independently chosen schedules; its free recipe
  still needs the 89 B frame, age and earlier pin.
* `checkpoint.drained` and `checkpoint.open` grant **all** inputs
  free. Add `non_index.input` to keep the observed pack and control
  reads. Only the second interval of triples is compared. The
  unrotated suffix is not a saving that may recur without a drain.
* Cold changed-set verification, real control reopens, negative
  tests and the offline oracle walks are separate from successful
  foreground traffic. Never add recovery maxima once per switch.
