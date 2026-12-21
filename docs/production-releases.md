# Production releases for one Linux node

**Current decision: test candidate only. No production release approved.**
The first target is **3 decimal TB of retained main-history payload**.
This is a configurable starting point for a few terabytes, not demonstrated
capacity. It counts application payload once per committed main-history
version, not imports, replicas, backups, indexes or branch ancestry.

This track uses the ordinary `qoredb` binary, one trusted OS user, a local
store on sync-honoring storage and an offline backup window. It does not
promise HA, interactive quorum transactions, external tiers, multi-user
isolation, or multi-TB branch workloads. The [multi-PB programme](campaign.md)
keeps the original nine goals and 49 mandatory qualification checks.

## Every candidate follows the same process

| Decision | Required evidence | Stop condition |
|---|---|---|
| Freeze a target | Named revision, release number, scope, source, installation, service limits and test inventory | Unknown limits allow development staging only |
| Stage for testing | Locked ordinary build, test logs, store regression and paired performance against a trusted control | Wrong binary, missing coverage, failed checks or gated regression |
| Verify at scale | Authorized workload, complete source/backup/restore drill, at least 24 hours of mixed service, recovery, upgrade, rollback and security cases | Missing, mixed, synthetic-only or over-budget evidence |
| Owner review | Exact manifest and evidence pins, raw logs, provenance, failure assumptions, remaining risks and tested rollback | Anything short of explicit review and authorization |
| Release and monitor | Publish approved bytes only, record signed decision and rollout, monitor errors, latency, disk, audit and backup age | Fence writes and invoke the recovery plan on a breached guarantee |

The tools do **not** sign, publish, deploy or promote a build. Passing
verification means *eligible for owner review*. Keep the private reports
separate from the public distribution; they can contain local paths and
workload metadata. One release cannot qualify another installation.

## 1. Plan the capacity

The [starter plan](../examples/release-single-node.json) deliberately has
`limits: null`. To target another size, copy it, set `target_logical_bytes`
(1–10 decimal TB), and supply the copy to both `release-plan` and
`stage-release`. Freeze the [field plan](releases/evidence.md) **before**
collecting production evidence. Changing the plan requires a new packet
and review, never an override at verification.

Commands in `sh` blocks work in both Nushell and Bash from the repository
root. Use fresh output names throughout.

```sh
cargo build --locked --release -p qoredb-goals --bin qoredb-goals
./target/release/qoredb-goals release-plan
./target/release/qoredb-goals release-plan --plan examples/release-single-node.json --json
```

At 3 TB and an **assumed** physical-to-logical ratio of 1:1, three full
copies (live, backup, staged restore) require 9 TB total, or **11.25 TB**
with 20% free. At 2:1 the corresponding estimate is **22.5 TB**. Add
maintenance scratch, growth during the window and any additional backups.
This is aggregate provisioning, not permission to put the only backup on
the production disk. Check each destination independently. Measure actual
peak RSS and disk use: neither a cache setting nor a backup file cap proves
the store fits.

## 2. Build, compare and stage

Use a reviewed clean source revision and keep the full `jj` commit ID of
the exact tree built. Replace `COMMIT_ID` below. For an empty working
change directly above the reviewed change, use `@-` as shown. Retain the
compiler, build flags, dependency lock, test logs and binary digest. Run
the ordinary build **after** the all-feature tests, which can replace the
executable in `target/release`.

```sh
jj status
jj log -r '@-' --no-graph -T 'commit_id ++ "\n"'
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked --workspace --all-features --release
cargo build --locked --release -p qoredb-cli --bin qoredb
./target/release/qoredb-goals check-store --bin ./target/release/qoredb --work /tmp/opencode/p001-store
./target/release/qoredb-goals check-performance --control ./CONTROL/qoredb --bin ./target/release/qoredb --work /tmp/opencode/p001-perf --plan examples/release-performance.json
./target/release/qoredb-goals stage-release --bin ./target/release/qoredb --revision COMMIT_ID --store /tmp/opencode/p001-store/report.json --performance /tmp/opencode/p001-perf --out /tmp/opencode/p001-candidate --json
```

`CONTROL` is an independently preserved trusted prior build. For initial
calibration a byte-identical control is marked as such; that is a noise
test, **not** upgrade evidence. Use the built-in store plan and the exact
[nine-pair plan](../examples/release-performance.json). Its historical
name describes its original calibration. Two scenarios × nine pairs,
groups 8/8; concurrent metrics gate and serial diagnostics remain visible.
Keep both good and bad runs. Do not retry until a noisy regression goes away.

Staging executes `--version` on the explicitly trusted `--bin` only.
The private directory contains the executable, three plans, the two
regression reports, 36 individual benchmark reports, a [notice](releases/CANDIDATE.md)
and `manifest.json` written last. The RC label belongs to the packet;
the binary still reports its actual package version. Keep the returned
`manifest_sha256` separately. Copy the complete directory preserving
file modes and names. Do not use hard links or add files inside it.
The manifest covers exact bytes, not the authenticity of the producer.

## 3. Check the packet and rehearse recovery

`verify-release` **does not execute the bundled binary**. Use a trusted
matching verifier. Substitute `BUNDLE` and `PIN` below. Without a drill
and independent evidence, a valid packet returns **3** with blockers.

```sh
./target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --json
```

Only after independently trusting the candidate, rehearse on a disposable
copy of an authorized history. Replace `TRIAL`, `BACKUP`, `RESTORED` and
`BUNDLE`. Stop the writer. Keep all evidence outside the store and the
bundle. `BACKUP`, `RESTORED` and `DRILL` must not yet exist. Allow for
multiple complete reads. The [backup instructions](backup.md) cover
space, offline locks, protection of the package and the default 16 TiB cap.

Nushell:

```nu
^mkdir -m 700 DRILL
./BUNDLE/qoredb release-audit TRIAL o> DRILL/source-audit.json
./BUNDLE/qoredb backup TRIAL BACKUP o> DRILL/backup.json
./BUNDLE/qoredb verify BACKUP o> DRILL/verify.json
./BUNDLE/qoredb restore BACKUP RESTORED o> DRILL/restore.json
./BUNDLE/qoredb release-audit RESTORED o> DRILL/restored-audit.json
```

Bash:

```bash
mkdir -m 700 DRILL
./BUNDLE/qoredb release-audit TRIAL > DRILL/source-audit.json
./BUNDLE/qoredb backup TRIAL BACKUP > DRILL/backup.json
./BUNDLE/qoredb verify BACKUP > DRILL/verify.json
./BUNDLE/qoredb restore BACKUP RESTORED > DRILL/restore.json
./BUNDLE/qoredb release-audit RESTORED > DRILL/restored-audit.json
```

Stop on any error. Check the restored application views, transaction
identities, exact retry outcomes, feed positions, temporal ranges and
search results against an independent inventory. The tool can reconcile
the reports but cannot prove that a backup is on independent storage.

```sh
./target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --drill DRILL --json
./target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --drill DRILL --evidence FIELD --evidence-sha256 EVIDENCE_PIN --json
```

The first command supplies `drill_sha256` for the runner. The second
uses the [six field suites and run-bound evidence](releases/evidence.md).
Malformed or mixed evidence fails (exit 1). Incomplete or refuted review
returns 3. A successful review (0) still has `production_approved: false`
and `deployment_authorized: false`. No missing observation is a pass.

## 4. Release, rollback and learn

Record the candidate and previous version, source and binary pins,
approved environment, backup inventory, limits, operator, decision,
time and recovery procedure in the owner's change record. Retain the
original reports and independent pins outside temporary directories.
Start read-only or with a shadow workload. Compare the replayed history
and application outputs before switching one fenced writer.

Before a format change rehearse both directions on copies. Keep a
verified pre-upgrade package and the old executable. If rollback is
needed, stop new writes, preserve the new state and reconcile **every**
later acknowledged transaction before switching. Do not assume an
older reader can open a changed store or silently lose the new tail.
Declare the recovery point, recovery time and downtime budget; if
they cannot be met, block rollout. Feed incidents back into the frozen
case inventory for the next candidate.

See the [first local rehearsal](verification.md#single-node-release-rehearsal--2026-12-21)
and [master roadmap](roadmap.md).
