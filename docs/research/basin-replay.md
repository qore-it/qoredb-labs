# Replay the selected-window comparison

[Admission and deadlines](basin-protocol.md) ·
[Writer](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin.rs)
· [Selection](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/window.rs)
· [Audit](../../crates/engine/tests/breakwater/mooring/basin.rs)

From Labs with its cached toolchain, run the small safety and
arithmetic checks in both profiles. Same commands in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test -j 1 --locked --offline -p qoredb --test breakwater --test lockgate -- --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater --test lockgate -- --test-threads=1
```

The interruption harness starts the ignored child itself. Do not
invoke a child directly. Require the two structural reports in both
profiles; compare exact compact JSON after the marker and space,
without a newline. Do not proceed on a mismatch.

## Optional 100 GB comparison

**This deletes generated writers and first indexes.** Never use an
installation or an existing trial. Use the private directory and
`load_history` stages only from [Breakwater](breakwater-replay.md#optional-100-gb-generated-screen).
One trusted owner, at least 1 TB free, 512 GB reserved, 450 GB
scratch limit. Space checks sample file lengths, not peak block
allocation. No competing work or cleanup while timing.

Require `complete=true`, head 25,000, 100,000 events and exactly
100,000,000,000 logical bytes. Keep `QOREDB_BREAKWATER_DIR`. Use
the commands below for **0, 1, 2, 3, 4, 5**, changing only the
arm index after a successful test with a `Basin detail:` row.
Do not repeat a slow or interrupted arm. A timing miss is a
result. An interrupted test or integrity failure stops the panel:
retain its scratch and evidence privately.

Nushell:

```nu
$env.QOREDB_BASIN_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::basin::panel --ignored --test-threads=1 --nocapture
```

Bash:

```bash
export QOREDB_BASIN_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::basin::panel --ignored --test-threads=1 --nocapture
```

After all six, run the following in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::basin_audit -- --ignored --exact --test-threads=1 --nocapture
cargo findings --id basin
cargo findings --check
```

The audit checks each ledger, including the exact final binary
selections for Single and Pair. It walks all of arm 2, not the
fastest arm. Examine `combined_met` and `headroom_met` separately
and compare `service_ns` in both orders. The scale marker binds
the structural result only. No elapsed time qualifies a deployment.
After reconciling the six rows, checksums, audit and trial identity,
retire only the owned generated files. Do not publish store-specific
IDs, delivery tokens, private paths or raw stores.

| Artifact | SHA-256 |
|---|---|
| Frozen protocol | `9df53fc6d0653ee49aa1f13d894602b1f7e93710e617893756a24ef478377651` |
| QOREDB_BASIN | `6d1374ed10189aaff889767e44d67d00a16bd2d7d33c69c13cb4d9c157cf4b03` |
| [QOREDB_BASIN_EXIT](basin-exits.md) | `fa243be1de29905395eb23e133650bfb2c581b6d6abf4eb9fa55500e02fb9540` |
| QOREDB_BASIN_SCALE | `7c567f834322ac888adb16e474645c11b5f732aaf2cfc03d9826e6454da91f67` |
