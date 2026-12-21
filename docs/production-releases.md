# QoreDB production review for one Linux node

**Current decision: test candidate only. No production release approved.**
The first target is **3 decimal TB of retained main-history payload**.
This is a configurable starting point for a few terabytes, not demonstrated
capacity. It counts application payload once per committed main-history
version, not imports, replicas, backups, indexes or branch ancestry.

**QoreDB Labs does not deliver releases.** Labs publishes no executable
or source archive. The [source registry](source-registry.md) points to
commits already held in version control. The separate `qoredb` project
chooses a commit, builds it, sets its own requirements and controls its
own distribution. The procedure below is a reference workflow for that
project. It can use its own qualification system instead.

This track uses the ordinary `qoredb` binary, one trusted OS user, a local
store on sync-honoring storage and an offline backup window. It does not
promise HA, interactive quorum transactions, external tiers, multi-user
isolation, or multi-TB branch workloads. The [multi-PB programme](campaign.md)
keeps the original nine goals and 49 mandatory qualification checks.

## Every candidate follows the same process

| Decision | Required evidence | Stop condition |
|---|---|---|
| Select a source | Independently trusted Labs entry pin, resolved revision and inventory, clean build inputs and production build recipe | Missing commit, conflicting or altered source |
| Freeze a target | Release number, scope, source, installation, service limits and test inventory | Unknown limits allow development staging only |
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

Commands in `sh` blocks work in both Nushell and Bash. Start in the
production project's trusted copy of the current Labs tools and registry.
Use fresh output names throughout. Keep this tool separate from any
older source tree built below.

```sh
cargo build --locked --release -p qoredb-goals --bin qoredb-goals
./target/release/qoredb-goals release-registry --registry registry --json
./target/release/qoredb-goals verify-source --repo . --registry registry --sha256 SOURCE_PIN --json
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

Use the full `COMMIT_ID` from the verified `SOURCE_PIN`, **not** the
revision containing the registry entry. Materialize it in isolation in
the owner's local copy of the source repository. For example:

```sh
jj workspace add --revision COMMIT_ID FRESH_SOURCE
```

In `FRESH_SOURCE` require a clean working change, exactly one parent
equal to `COMMIT_ID`, no extra build inputs and an isolated target
directory. Record the production project revision, compiler, build flags,
dependency lock, test logs and binary digest. Run the ordinary build
**after** all-feature tests, which can replace `target/release/qoredb`.
Replace `LABS` with the absolute path of the tools checkout above and
`CONTROL` with a trusted control directory.

```sh
jj status
jj log -r '@-' --no-graph -T 'commit_id ++ "\n"'
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets --all-features -- -D warnings
cargo test --locked --workspace --all-features
cargo test --locked --workspace --all-features --release
cargo build --locked --release -p qoredb-cli --bin qoredb
LABS/target/release/qoredb-goals check-store --bin ./target/release/qoredb --work /tmp/opencode/p001-store
LABS/target/release/qoredb-goals check-performance --control CONTROL/qoredb --bin ./target/release/qoredb --work /tmp/opencode/p001-perf --plan LABS/examples/release-performance.json
LABS/target/release/qoredb-goals stage-release --registry LABS/registry --source-sha256 SOURCE_PIN --bin ./target/release/qoredb --revision COMMIT_ID --store /tmp/opencode/p001-store/report.json --performance /tmp/opencode/p001-perf --out /tmp/opencode/p001-review --json
```

`CONTROL` is an independently preserved trusted prior build. For initial
calibration a byte-identical control is marked as such; that is a noise
test, **not** upgrade evidence. Use the built-in store plan and the exact
[nine-pair plan](../examples/release-performance.json). Its historical
name describes its original calibration. Two scenarios × nine pairs,
groups 8/8; concurrent metrics gate and serial diagnostics remain visible.
Keep both good and bad runs. Do not retry until a noisy regression goes away.

Staging checks the registered revision and version, and executes
`--version` on the explicitly trusted `--bin` only. It does **not**
attest that the binary was built from this source. The v2 review
directory contains **no executable**: three plans, the two regression
reports, 36 individual benchmark reports, a [notice](releases/REVIEW.md)
and `manifest.json` written last. The RC label belongs to the packet;
the binary still reports its actual package version. Keep the returned
`manifest_sha256` separately. Copy the complete directory preserving
file modes and names. Do not use hard links or add files inside it.
The manifest covers exact bytes, not the authenticity of the producer.

## 3. Check the packet and rehearse recovery

`verify-release` hashes the external executable without running it.
Use the same trusted verifier. Substitute `BUNDLE` (review directory),
`PIN` (manifest hash) and `BUILD` (production executable directory).
Without a drill and independent evidence, a valid packet returns **3**
with blockers. To replay an old v1 packet **only**, omit `--bin` and
`--registry`; the old embedded executable and [notice](releases/CANDIDATE.md)
are verified read-only. There is no new v1 staging path.

```sh
LABS/target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --registry LABS/registry --bin BUILD/qoredb --json
```

Only after independently trusting the candidate, rehearse on a disposable
copy of an authorized history. Replace `TRIAL`, `BACKUP`, `RESTORED` and
`DRILL`. Stop the writer. Keep all evidence outside the store and the
bundle. `BACKUP`, `RESTORED` and `DRILL` must not yet exist. Allow for
multiple complete reads. The [backup instructions](backup.md) cover
space, offline locks, protection of the package and the default 16 TiB cap.

Nushell:

```nu
^mkdir -m 700 DRILL
BUILD/qoredb release-audit TRIAL o> DRILL/source-audit.json
BUILD/qoredb backup TRIAL BACKUP o> DRILL/backup.json
BUILD/qoredb verify BACKUP o> DRILL/verify.json
BUILD/qoredb restore BACKUP RESTORED o> DRILL/restore.json
BUILD/qoredb release-audit RESTORED o> DRILL/restored-audit.json
```

Bash:

```bash
mkdir -m 700 DRILL
BUILD/qoredb release-audit TRIAL > DRILL/source-audit.json
BUILD/qoredb backup TRIAL BACKUP > DRILL/backup.json
BUILD/qoredb verify BACKUP > DRILL/verify.json
BUILD/qoredb restore BACKUP RESTORED > DRILL/restore.json
BUILD/qoredb release-audit RESTORED > DRILL/restored-audit.json
```

Stop on any error. Check the restored application views, transaction
identities, exact retry outcomes, feed positions, temporal ranges and
search results against an independent inventory. The tool can reconcile
the reports but cannot prove that a backup is on independent storage.

```sh
LABS/target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --registry LABS/registry --bin BUILD/qoredb --drill DRILL --json
LABS/target/release/qoredb-goals verify-release --bundle BUNDLE --sha256 PIN --registry LABS/registry --bin BUILD/qoredb --drill DRILL --evidence FIELD --evidence-sha256 EVIDENCE_PIN --json
```

The first command supplies `drill_sha256` for the runner. The second
uses the [six field suites and run-bound evidence](releases/evidence.md).
Malformed or mixed evidence fails (exit 1). Incomplete or refuted review
returns 3. A successful review (0) still has `production_approved: false`
and `deployment_authorized: false`. No missing observation is a pass.

## 4. Release, rollback and learn

Keep the [production history](source-registry.md#exact-production-transitions)
in `qoredb`. For the reference workflow, use the v2 manifest as `built`
evidence and the exact `verify-release --json` output as `reviewed`
evidence, even if incomplete or refuted. An approval or deployment
needs its **own** independent owner record. Record only real actions;
none of the registry commands performs them.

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
they cannot be met, block rollout. Give Labs read-only access to approved
metadata, not raw production data. Turn reported regression IDs into
reproducible tests for the next candidate.

See the [first local rehearsal](verification.md#single-node-release-rehearsal--2026-12-21)
and [master roadmap](roadmap.md).
