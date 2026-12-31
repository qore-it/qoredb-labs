# Replay the shared-host backup comparison

[Standing requirement](../shared-host.md) ·
[Frozen protocol](crosswind-protocol.md) ·
[Panel](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind.rs) ·
[Independent checks](../../crates/engine/tests/breakwater/mooring/crosswind.rs)

Use Labs on Linux, one trusted owner, default system settings and
the cached toolchain. The host observer needs readable aggregate
CPU, memory and pressure counters, the current writer thread's
scheduler counters and the scratch filesystem's block statistics.
Do not change the machine to make a test pass. The workload uses
only private disposable files, not an installed store. Use both
profiles for the controls. The commands are identical in Nushell
and Bash:

```sh
cargo test --offline --locked -j 1 -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test --release --offline --locked -j 1 -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test --offline --locked -j 1 -p qoredb --test breakwater -- --test-threads=1
cargo test --release --offline --locked -j 1 -p qoredb --test breakwater -- --test-threads=1
```

The harness launches the private child; do not run `child_worker`
manually. The small tests check arithmetic, clock alignment,
delivery, process startup and recovery, not scale or machine speed.
Require identical `QOREDB_CROSSWIND` JSON in both profiles.

## Optional 100 GB panel

**The panel removes generated writers and verified working copies.**
Use only a fresh, private, authorized scratch directory. Require
1 TB free on entry, a 450 GB trial cap and 512 GB reserve. The
checks sample file lengths and free space; they do not impose a
quota. Follow [Breakwater's setup and load](breakwater-replay.md#optional-100-gb-generated-screen)
only. Stop unless `load_history` reports `complete=true`, head
25,000, 100,000 events and 100,000,000,000 retained logical bytes.
Keep `QOREDB_BREAKWATER_DIR` unchanged. No other test jobs, builds
or scratch cleanup while timing; leave normal applications alone.

Run indices **0 through 7** in order. Change only the index after
exactly one panel test succeeds and emits `Crosswind detail:`.
Off and on arms prepare the same 64 MiB file. On adds a separate
writer with up to 2 GiB of overwrites in the 65.536 s offer window.
Stop on error or interruption; retain the evidence privately.
Do not repeat a slow, noisy or under-delivered run.

Nushell:

```nu
$env.QOREDB_CROSSWIND_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::panel --ignored --test-threads=1 --nocapture
```

Bash:

```bash
export QOREDB_CROSSWIND_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::panel --ignored --test-threads=1 --nocapture
```

After all eight, run the same commands in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::crosswind_audit -- --ignored --exact --test-threads=1 --nocapture
cargo findings --id crosswind
cargo findings --check
```

The audit checks each private `timeline.json` against its digest
and rederives the pressure and timing summary, caller peaks and
credit from individual observations. It checks all eight ledgers
and selections and walks the preselected `crosswind-2/recovered`
store. `coverage` concerns host measurements and delivered work;
`low_entry` concerns the baseline interval; `combined_met` and
`headroom_met` concern service. None implies the others. The
structural pin is not a timing verdict. Retire only the verified
owned trial after checking all results and the scratch inventory.

SHA-256 of the protocol or compact JSON after the prefix and space,
without a trailing newline for JSON:

| Artifact | SHA-256 |
|---|---|
| Frozen protocol | `9796cdb043f3e2e736b01b1d2bb8d7a89588a8a98a63589d16ca8b57d5ada8c7` |
| QOREDB_CROSSWIND | `ef7618773dc2e627aa23490433c8ee9a54b21ff9e932c39a95fd3e23d656d185` |
| QOREDB_CROSSWIND_SCALE | `938c3f1b5fd0e2bbae92c74d9cfc566d5cdf1d4c753f93eb59466b6b5587f522` |
