# Replay the bounded receiver comparison

[Results](outrigger.md) · [Frozen protocol](outrigger-protocol.md)
· [Worker](../../crates/engine/src/backup/io/progress/worker.rs)
· [Runner](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/crosswind/outrigger.rs)
· [Panel audit](../../crates/engine/tests/breakwater/mooring/outrigger.rs)

Use the Labs root and cached toolchain. The [host requirements](../shared-host.md)
and [observer limits](crosswind-replay.md) apply. The test launches
its own bounded competitor. Do not stop or inspect other processes,
make system changes or invoke a private child test manually.

Run the safety checks in both profiles before the large panel.
These commands are the same in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test -j 1 --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader -- --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader -- --test-threads=1
```

The worker-loss control deliberately panics in a child thread.
Require the test to report success and identical structural JSON
in the two builds. Short controls are not performance evidence.

## Optional generated panel

**These tests delete generated writers and checked working copies.**
Never point them at an existing store, another study or a live
installation. Use one authorized private directory with 1 TB
initial free capacity, a 450 GB cap on sampled trial file lengths
and a 512 GB reserve. These checks are not filesystem quotas.
Stop on any space refusal. Follow only the private directory setup
and `load_history` in [Breakwater](breakwater-replay.md#optional-100-gb-generated-screen).
Require a complete 100,000,000,000 B history, head 25,000 and
100,000 events. Use the same `QOREDB_BREAKWATER_DIR` throughout.

Run indices **0 through 15** exactly once in order, changing only
the index after one successful test and one `Outrigger detail:`
row. The four host blocks and receiver policies are fixed in the
runner. Keep all timing and coverage failures. If interrupted or
a structural check fails, stop and preserve the private trial;
do not run a second copy or reuse the started index.

Nushell:

```nu
$env.QOREDB_OUTRIGGER_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::outrigger::panel --ignored --nocapture --test-threads=1
```

Bash:

```bash
export QOREDB_OUTRIGGER_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::crosswind::outrigger::panel --ignored --nocapture --test-threads=1
```

After all sixteen run the same commands in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::outrigger_audit -- --exact --ignored --nocapture --test-threads=1
cargo findings --id outrigger
cargo findings --check
```

The audit verifies the per-arm `timeline.json`, `walk.json` and
`flow.json` against the recorded digests and recomputes the host,
audit and receiver results. It checks every selected suffix and
manifest and regenerates the entire preselected arm 5 restore.
The summary reports raw timing order separately from complete
comparisons. A structural marker is not a speed or service verdict.

For the post-run queue diagnostic, `timeline.groups` gives first
offer (one-based), issue and reply ns. The last member of a group
is the offer immediately before the next group's first, or 4,096.
Use the original due time of each member, not actual issuance.
At `peak_at_offer`, count groups replied by that due time and
choose the next group. Apply the [interval calculation](outrigger.md#why-the-caller-limit-still-failed)
to this group's busy period. Confirm that peak offer minus oldest
unanswered position plus one equals `max_callers`.

Verify the trial's identity, all 48 evidence digests, the audit
and retained ledgers before retiring the scratch. Do not publish
private paths, receipt identities, consumer tokens or stores.

| Artifact | SHA-256 (compact JSON after marker and space, no newline for JSON) |
|---|---|
| Frozen protocol | `628f8939ab5b1f2f5f39e26365dcdee8a3d8be5b1629496d25c8901994111209` |
| QOREDB_OUTRIGGER | `9e4715e149300563d239b6e3dfb3d05a65a2070ed60c28e8a3e50624d3f99258` |
| QOREDB_OUTRIGGER_SCALE | `36d5cb2fa0c11d2ee9944c0eba78a134b3b50d727a0ec05a4d2593b89af40259` |
