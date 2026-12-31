# Replay the transfer-pressure comparison

[Frozen comparison](sluice-protocol.md) · [Results](sluice.md)
· [Pacing and observation](../../crates/engine/src/backup/io/progress.rs)
· [Run each mode](../../crates/engine/src/backup/stillwater/mooring/capstan/sluice.rs)

Start in Labs with the cached toolchain. Run both small profiles
first, including the timing arithmetic and [Quay](quay.md) controls.
The following commands work in both Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
```

## Optional 100 GB generated panel

**This deletes generated source directories.** Use only a fresh
disposable trial root outside the repositories, with one trusted
owner and no other users, writers, builds, load tests or cleanup.
Never point these tests at an installation. Require at least 1 TB
free on entry, 512 GB reserve and a 450 GB scratch limit. The checks
sample file lengths; monitor available space separately.

Use [Breakwater's setup and load only](breakwater-replay.md#optional-100-gb-generated-screen).
Stop after `load_history` reports `complete=true`, head 25,000,
100,000 events and 100,000,000,000 B retained. Preserve the same
`QOREDB_BREAKWATER_DIR`. Do not run the other studies on it.

Run arms **0, 1, 2, 3, 4, 5** in order. Replace the number only
after the preceding test passes. Each must execute exactly one test
and return `Sluice detail:`. Do not retry a partially completed arm.
A missed service window is a result, not a reason to rerun it.

Nushell:

```nu
$env.QOREDB_SLUICE_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::sluice::panel --ignored --test-threads=1 --nocapture
```

Bash:

```bash
export QOREDB_SLUICE_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::sluice::panel --ignored --test-threads=1 --nocapture
```

Each arm restores a new source from the same verified pre-service
package. The two `Alone` controls perform recovery only after the
foreground finishes. They cannot qualify as concurrent copies.
`Full` starts the transfer immediately; `Paced` spaces the reads.
Neither changes the issuing or durability rule. After all six arms,
audit arm 2, chosen before measurement. Same commands in both shells:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::sluice_audit -- --exact --ignored --test-threads=1 --nocapture
cargo findings --id sluice
cargo findings --check
```

Use `foreground_met` for 512 issues and replies and 510 archive
applications by 8.192 s. `combined_met` also requires a concurrent
restore, at least 3 GiB of writes completed by that deadline and
full recovery transfer by 60 s from the first offer. The older
`clock.window_met` checks call overlap, **not** the combined gate.
Each `checkpoints` entry gives cumulative scheduled offers, unissued,
unanswered (including unissued), and submitted copy bytes. Keep
late work separate. No bytes become independently durable by
passing a progress callback.

Hash the compact JSON after each prefix and space, excluding the
newline. The recovery marker is **not** a service verdict. Keep
the six result rows with the marker. Never publish raw stores,
local paths, receipt identities or consumer tokens. Only retire the
owned trial after verifying all results and scratch identity.

| Artifact | SHA-256 |
|---|---|
| [Protocol](sluice-protocol.md) | `1e477f52fc1dff0a1b827b30262bf3d6229c4f17eecdb7a2645990285786b6f9` |
| QOREDB_SLUICE, both profiles | `5a08972e7d7259abe506ad853108abfec63fd23415490e2907aa5493aedda9d7` |
| QOREDB_SLUICE_SCALE, release audit | `04021d71468dc3e2011490da71856ef7aaeb29e35f09ef4243ab4558e1804310` |
