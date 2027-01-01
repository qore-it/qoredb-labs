# Replaying the live audit comparison

[Protocol](lookout-protocol.md) ·
[Trial](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/lookout.rs)
· [Full audit](../../crates/engine/tests/breakwater/mooring/lookout.rs)

Use Labs with the cached toolchain on Linux. Follow the
[shared-host rule](../shared-host.md), including permission and
resource checks. The host observer needs aggregate CPU, pressure,
memory, foreground scheduler and scratch device counters. Never
stop the owner's applications or change settings to pass a gate.

Run the small controls first. The following commands work in
Nushell and Bash:

```sh
cargo test --offline --locked -j 1 -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test --release --offline --locked -j 1 -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test --offline --locked -j 1 -p qoredb --test breakwater --test audit_lane --test audit_reader -- --test-threads=1
cargo test --release --offline --locked -j 1 -p qoredb --test breakwater --test audit_lane --test audit_reader -- --test-threads=1
```

Compare `QOREDB_LOOKOUT` exactly across the two builds. Do not
start an ignored child test yourself. Small cases check behavior,
not timing. Leave all other trials and builds out of the panel.

## Optional 100 GB generated trial

**Each arm deletes generated sources and retires checked copies.**
Require an authorized, new, single-owner private scratch root,
1 TB free on entry, 450 GB trial cap and 512 GB reserve. Use
[Breakwater's setup and load](breakwater-replay.md#optional-100-gb-generated-screen)
only. Keep the resulting `QOREDB_BREAKWATER_DIR`. Require
`complete=true`, 25,000 transactions, 100,000 events and exactly
100,000,000,000 logical bytes. Never point this at an installation.

Run 0 through 7 serially, changing only the index after each
successful arm. Verify exactly one test and one `Lookout detail:`
row. The prefix audit, pressure observation and optional competing
process start automatically. Do not repeat a noisy, incomplete
or slow cell. Keep misses. Stop and preserve the private evidence
on interruption, a safety failure or malformed data.

Nushell:

```nu
$env.QOREDB_LOOKOUT_ARM = "0"
cargo test --offline --locked --release -j 1 -p qoredb --lib -- --ignored --exact backup::stillwater::mooring::capstan::fairway::crosswind::lookout::panel --nocapture --test-threads=1
```

Bash:

```bash
export QOREDB_LOOKOUT_ARM=0
cargo test --offline --locked --release -j 1 -p qoredb --lib -- --ignored --exact backup::stillwater::mooring::capstan::fairway::crosswind::lookout::panel --nocapture --test-threads=1
```

After all eight use the following in either shell:

```sh
cargo test --offline --locked --release -j 1 -p qoredb --test breakwater mooring::lookout_audit -- --ignored --exact --nocapture --test-threads=1
cargo findings --id lookout
cargo findings --check
```

Keep the structural report separate from the timing comparisons.
The audit reads the private timelines and page histories, validates
each selected suffix and regenerates the complete first Separate/on
restore (arm 2). Compare only within the same background condition
and order. Check `reserve_with_audit`, not just the original writer
fields. Retire only the verified owned trial once all ledgers, pins,
coverage and recovered content have been checked.

SHA-256 of the protocol file, or of the compact JSON after the
marker and space, excluding the trailing newline:

| Artifact | SHA-256 |
|---|---|
| Protocol | `891b8833b9b97616bc17bf256622006f11f98d3eab0ff8faee9a313b53c35c74` |
| QOREDB_LOOKOUT | `81ad46be82dc7393c58a7684596eb96ca962c8a0b9786de04dfca89a06b08f50` |
| QOREDB_LOOKOUT_SCALE | `894cb59f48b5cfcf1c1516275cc5eb76f52b6c520adf15887672fe0f563be527` |
