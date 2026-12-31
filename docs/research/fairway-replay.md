# Replay Fairway

[Frozen plan](fairway-protocol.md) · [Writer and transfer](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway.rs)
· [Independent audit](../../crates/engine/tests/breakwater/mooring/fairway.rs)

Use the Labs root and cached build environment. Check the generator,
small recovery cases, clock arithmetic and [Lockgate](lockgate.md)
in both profiles first. Same commands in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo test -j 1 --locked --offline -p qoredb --test breakwater --test lockgate -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater --test lockgate -- --test-threads=1 --nocapture
```

## Optional generated 100 GB panel

**The panel deletes generated sources and first archives.** Never
use an installation or an existing store. Follow only the fresh
private directory and `load_history` instructions in
[Breakwater](breakwater-replay.md#optional-100-gb-generated-screen).
One trusted owner, at least 1 TB available initially, 450 GB trial
cap and 512 GB reserve. No other trials, builds or cleanup during
timing. Stop unless the generated checkpoint has `complete=true`,
head 25,000, 100,000 events and exactly 100,000,000,000 retained
application bytes. Keep `QOREDB_BREAKWATER_DIR` unchanged.

Use arms **0 through 5** in order. Start with the command below,
changing only the index after a successful arm. Require one test
and one `Fairway detail:` row each time. A timing miss is evidence,
not an error or a reason to repeat an arm. A failure or interruption
stops the panel; keep the started marker, any failure record and
the trial private for diagnosis.

Nushell:

```nu
$env.QOREDB_FAIRWAY_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::panel --ignored --test-threads=1 --nocapture
```

Bash:

```bash
export QOREDB_FAIRWAY_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::panel --ignored --test-threads=1 --nocapture
```

After all six, use the same commands in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::fairway_audit -- --ignored --exact --test-threads=1 --nocapture
cargo findings --id fairway
cargo findings --check
```

The audit checks all six ledgers and walks **arm 2** regardless of
its timing. Read `combined_met` and `headroom_met` separately.
`clock.window_met` counts foreground completion and overlap only.
Each of the eight `checkpoints` contains offers due, unissued,
unanswered (including unissued), and copy bytes submitted. The
`selection_us` are within `clock.publish_us`, not additional.
`extra_switch` marks publication *after* foreground work, outside
those counts. The structural pins never certify elapsed time.
Remove only the verified owned scratch after reconciling all rows
and the audit; never publish private paths, store IDs or tokens.

SHA-256 of each compact JSON after the prefix and space, no newline:

| Artifact | SHA-256 |
|---|---|
| Protocol file | `51407071538730cf3df39b048cab830af58efcff49dedec07430766288e905cb` |
| QOREDB_FAIRWAY, both profiles | `7eac3a365dfa59f429a487960d1c2ab549fd95378f35e552c5ba16b91cf84e0a` |
| QOREDB_FAIRWAY_SCALE, release | `20c305021bdeff3962f00c8f12aa2b60a63ed009bb110db37f7981206f836640` |
