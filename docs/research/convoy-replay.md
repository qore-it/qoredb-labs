# Replay the range-resolved guarded comparison

[Results and pins](convoy.md) · [Frozen protocol](convoy-protocol.md)
· [Runner](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/convoy.rs)

Use the Labs root and cached toolchain. The [host requirements](../shared-host.md)
and [observer limits](crosswind-replay.md) apply. The panel launches its own
bounded competitor and observer. Do not stop or inspect other processes, make
system changes or invoke a private child test manually.

Run the controls in both profiles before the large panel. These commands are
the same in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib -- --nocapture --test-threads=1 backup:: commit::
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --nocapture --test-threads=1 backup:: commit::
cargo test -j 1 --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader -- --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader -- --test-threads=1
```

Require both profiles to report success and identical structural `QOREDB_CONVOY`
JSON. Child processes or threads deliberately exit or panic in the crash and
worker-loss controls. Short controls are not performance evidence. Stop on any
integrity or recovery failure.

## Optional 100 GB generated panel

**These tests delete generated writers and checked working copies.**
Never point them at an existing store, another study or a live installation.
Use one intentionally private 100 GB trial in an authorized disposable
directory with 1 TB initial free capacity, a 450 GB cap on sampled trial file
lengths and a 512 GB reserve. These checks are not filesystem quotas. Stop on
any space refusal. Follow only the private directory setup and `load_history` in
[Breakwater](breakwater-replay.md#optional-100-gb-generated-screen). Require a
complete 100,000,000,000 B history, head 25,000 and 100,000 events. Use the same
`QOREDB_BREAKWATER_DIR` throughout.

Run indices **0 through 7** exactly once in order, changing only the index after
one successful test and one line beginning `Convoy detail:`. The eight arms and
host order are fixed in the runner; arm 2 is kept for full regeneration. Keep
all timing, coverage, low-entry and under-delivery failures. If interrupted or
any structural check fails, stop and preserve the private trial; do not run a
second copy or reuse the started index.

Nushell:

```nu
$env.QOREDB_CONVOY_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::convoy::panel --ignored --nocapture --test-threads=1
```

Bash:

```bash
export QOREDB_CONVOY_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::convoy::panel --ignored --nocapture --test-threads=1
```

After all eight run the same commands in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::convoy_audit -- --exact --ignored --nocapture --test-threads=1
cargo findings --id convoy
cargo findings --check
```

The audit checks each arm's `timeline.json`, `walk.json`, `flow.json` and
`resolve.json` against the recorded digests and verifies the selections and
manifests. It regenerates the entire preselected arm 2 restore. The summary
keeps raw times separate from complete comparisons. A structural marker is not
a speed or service verdict.

Verify the trial's identity, all evidence digests, the audit and retained ledgers
before retiring the scratch. Do not publish private paths, receipt identities,
consumer tokens or stores. Hash only the exact compact JSON after the marker
and space, without a trailing newline: `QOREDB_CONVOY` in both profiles and
`QOREDB_CONVOY_SCALE` from the release audit. Record the pins in [Results](convoy.md).
