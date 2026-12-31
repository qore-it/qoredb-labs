# Reproduce the protected-reply comparison

[Protocol](capstan-protocol.md) · [Results](capstan.md) ·
[Workload and selection](../../crates/engine/src/backup/stillwater/mooring/capstan/study.rs)
· [Full walk](../../crates/engine/tests/breakwater/mooring.rs)

Run from Labs in the cached environment. First run the small
controls, including [Jetty](jetty.md). Commands are identical in
Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --test-threads=1 --nocapture
```

## Optional, destructive generated panel

Use **only a fresh disposable fixture**, one owner, no real data.
The panel deletes the generated seed after provisioning, then
deletes each protected arm's generated source before recovery.
Do not run independent arms on the same directory in parallel.
Require at least 1 TB free before starting, a 450 GB generated
scratch limit, 512 GB reserve and independent free-space monitoring.
The sampled checks are not quotas. Do not use this at a live site.

Follow **only the scratch setup and load** in
[Breakwater](breakwater-replay.md#optional-100-gb-generated-screen)
through `complete=true` on a **new** history. Keep the same private
`QOREDB_BREAKWATER_DIR`. Do not run that study's later stages.
Require exactly 25,000 positions, 100,000 events and 100,000,000,000 B.
Do not substitute another package or a partial load.

Run the five arms in order **0, 1, 2, 3, 4**. Each number selects
one separate trial. Start with 0 and replace only the number after
each completed arm. Check that exactly one test ran successfully
and emitted `Capstan detail:`. Keep the whole detail for every
arm including a missed window. Stop on an error. Do not retry a
partially completed arm or change the schedule.

Nushell:

```nu
$env.QOREDB_CAPSTAN_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::study::panel --ignored --nocapture --test-threads=1
```

Bash:

```bash
export QOREDB_CAPSTAN_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::study::panel --ignored --nocapture --test-threads=1
```

Arm 0 runs ordinary operations, 1 and 4 use separate published
files, 2 and 3 use slots. All use the same verified initial package
and a new source restore. The extra restore is setup, not throughput.
Each successor checks the previous arm's index, protocol and base
pin. This is not authentication or protection against a malicious
owner. Keep the raw scratch and store identities private.

After all five runs, audit arm 3, selected by index, not by time.
Same commands in both shells:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::capstan_audit -- --exact --ignored --nocapture --test-threads=1
cargo findings --id capstan
cargo findings --check
```

Check `Capstan windows:` **as well as** the full-walk assertion.
A structural pin checks recovery, not service. A successful window
requires 512 issued and replied, the 510 scheduled folds applied
by the deadline on each protected arm, and more than eight replies
during transfer. The two slots runs must both meet it. Keep
`loss_mid_copy` and partial bytes distinct from transfer-call
overlap. Retire only the controlled scratch after checking results.

Hash each marker's compact JSON after the space without a newline.
Keep local times, variable verdicts and domain-specific byte counts
out of structural pins.

| Artifact | SHA-256 |
|---|---|
| [Protocol](capstan-protocol.md) | `4879ea2419c87a00ce272c59d65c8f79386faf0e1766fb132dfc7643f07dffc1` |
| QOREDB_CAPSTAN | `14e6bd55bdc51ccb8600b566b8b1222f33b735cfd24a8d5e996b2ebee288b64a` |
| QOREDB_CAPSTAN_SCALE | `34a38f540867cd037fe86c60f101b428b930d636a62d0bb0e3f1652654313e02` |
