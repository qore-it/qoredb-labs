# Reproducing Mooring

[Decision and measurements](mooring.md) · [Frozen plan](mooring-protocol.md)

Use the cached Labs toolchain. Small tests are correctness controls:
they cannot substitute for the 100 GB exercise. Same commands in
Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup::stillwater::mooring::tests -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --lib backup::stillwater::mooring::tests -- --test-threads=1 --nocapture
cargo findings --id mooring
cargo findings --check
```

## Opt-in generated run

**Destructive to its generated source.** Only use a new private
disposable trial root, never an existing installation or real data.
The release workload has a 1 TB initial free-space check and a
450 GB scratch budget. The checks are not a quota. No other user,
service, overlapping trial or cleanup may act on that directory.

1. Follow **only the scratch setup and `load_history` commands**
   in [Breakwater](breakwater-replay.md#optional-100-gb-generated-screen).
   Require a fresh 0700 directory, `complete=true`, 25,000 positions,
   100,000 events and 100,000,000,000 retained logical bytes. Do not
   run Breakwater's comparison or restore. Keep that same
   `QOREDB_BREAKWATER_DIR`. The observed load reopened once at 12,500.
2. Run each command below exactly once after the preceding stage
   succeeds. Require one executed test each. The first initializes
   a subscriber, makes the pre-service package, runs the schedule,
   **deletes the generated primary** and checks recovery. The second
   checks the recovered data against the independent generator.

```sh
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::trial::copy_under_load --ignored --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::audit_recovery -- --exact --ignored --test-threads=1 --nocapture
```

3. Keep `Mooring detail:` with the structural result. A passing
   recovery assertion is **not** a passing service window. Inspect
   `window_met`, late replies, issued and applied counts and both
   latency clocks. In this run `window_met:false` and 295 late
   replies refuted the service prediction. Do not replace the
   denominator with the number of issued calls. The timer starts
   at the first due slot, not at bootstrap or the transfer thread's
   launch. Overlap means inside the restore call, not proof of media
   traffic in every instant.
4. Check all consumer and retry assertions, stale and interrupted
   controls, and the full walk. Retire only the owned scratch after
   verification. On failure do not reuse a partial source or open
   the recovery copy as a service.

Hash the compact JSON following the marker and space, without the
newline. `hardware_timing:false` means no qualified hardware
measurement; the separate observations use local elapsed clocks.

| Artifact | SHA-256 |
|---|---|
| [Plan](mooring-protocol.md) | `f9126d1b9e40e5b0c7b7ef16fc3c17dbe8ec24e934aea80f9e0006c343f48b72` |
| QOREDB_MOORING, both profiles | `ac5f0096e0c18490a66d27e1bd1053dfd6972477b5e37c8b8777a6f1e36d2a58` |
| QOREDB_MOORING_SCALE, release recovery only | `2e8f6541958284fca647c4ca38cd9d6e94f9dd0980d219f0b7a7c9ca8c2b4f50` |
