# Replay Catamaran's paired publication panel

[Results and pins](catamaran.md) · [Frozen protocol](catamaran-protocol.md)
· [Runner](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/catamaran.rs)
· [Independent checks](../../crates/engine/tests/breakwater/mooring/catamaran.rs)

Use Labs on Linux, one trusted owner and the cached toolchain. These
tests write, restore and delete generated stores in private disposable
scratch only. Never point them at an existing store, another study or a
live installation. No service, real data, independent device,
power-loss or production claim. Follow the [shared-host](../shared-host.md)
and [observer limits](crosswind-replay.md) rules. Leave normal
applications alone; do not stop or inspect other processes, change
machine settings or perform unrelated builds, test jobs or cleanup
while timing. Stop on an incorrect selection, incomplete recovery,
uncharged work, lost evidence or space refusal. Do not retune after a
miss.

## Small controls

Run both profiles before scale. These commands are identical in Nushell
and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --lib -- --nocapture --test-threads=1 backup:: commit::
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --nocapture --test-threads=1 backup:: commit::
cargo test -j 1 --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader --test grouped_service --test subscriptions --test transactions --test semantics --test request_shape -- --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater --test backup --test audit_lane --test audit_reader --test grouped_service --test subscriptions --test transactions --test semantics --test request_shape -- --test-threads=1
```

Require success in both profiles and identical structural
`QOREDB_CATAMARAN` JSON before scale. Short controls are not performance evidence.

## Optional 100 GB generated panel

**The panel deletes generated writers and checked working copies.**
Use only the private directory setup and `load_history` commands in
[Breakwater](breakwater-replay.md#optional-100-gb-generated-screen);
do not run its comparison or restore. Require a fresh, canonical 0700
directory, at least 1 TB free on entry, a 450 GB sampled cap and 512 GB
reserve. Stop on any refusal or interruption. Keep one
`QOREDB_BREAKWATER_DIR` through setup, load, all eight arms and the
audit. Require `complete=true`, head 25,000, 100,000 events and
100,000,000,000 retained logical bytes.

Index 0 generates a fresh base from that completed load (`study::base`)
and removes its source. Do not reuse a base, protected store or partial
trial; never resume a started index or run a second copy. Run indices
**0 through 7** in order, changing only the index after one test
succeeds and prints `Catamaran detail:`. The fixed order is Serial/Twin
by busy condition: 0 Serial off, 1 Twin off, 2 Twin on, 3 Serial on,
4 Serial on, 5 Twin on, 6 Twin off, 7 Serial off. Arm 2 is retained for
the full regeneration.

Nushell:

```nu
$env.QOREDB_CATAMARAN_ARM = "0"
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::catamaran::panel --ignored --nocapture --test-threads=1
```

Bash:

```bash
export QOREDB_CATAMARAN_ARM=0
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::mooring::capstan::fairway::catamaran::panel --ignored --nocapture --test-threads=1
```

If interrupted or any structural check fails, stop and preserve the
private trial. Keep all timing, coverage, under-delivery and failed
rows; do not repeat a slow or noisy arm.

After all eight arms, run the same audit in either shell:

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater mooring::catamaran_audit -- --exact --ignored --nocapture --test-threads=1
```

## Evidence, recovery and assessment

Each arm keeps five private trace files under `catamaran-N`:
`timeline.json`, `walk.json`, `flow.json`, `resolve.json` and
`publication.json`. The audit checks each against its recorded digest,
verifies the retained Basin window in every arm and the two linked banks
in each Twin arm, and checks application credits and paired sync rounds.
Each Twin round is `[source, retained]`, with `[write start, sync start,
sync end, checked]` in ns from the first offer. `folds` gives the
credit time for each position. Keep these traces, paths,
tokens, identities and stores private.

Only arm 2 keeps `catamaran-2/recovered`. The audit walks that full
restore through the feed and audit pages and requires head 27,112,
104,224 events and retained logical bytes equal to the base plus
expected changed bytes. Other arms verify and remove their recovery
copy after checking it.

For Twin arms, local recovery runs before source deletion from the
immutable source, local applied index and local window, fenced by the
expected selection, without using the retained body. Check exact
bytes, rows, replies and status. The audit requires positive
`dirty_peak` (at most 256 MiB) and `local_recovery_us` only for Twin,
and reports `local_recovery_us` separately from retained-selection
`recovery_us`. A local-only advance does not select the new prefix.
Twin has two files, each with two banks, on one filesystem under one
trusted owner: this is not an independent device, power loss, separate
failure domain, consensus or defence against coherent rollback. Do not
claim availability or approval for public deployment.

The audit writes paired assessment JSON and prints `Catamaran pairs:`;
this is separate from the structural `QOREDB_CATAMARAN_SCALE` marker.
The assessment checks the fixed pairs `(0,1), (3,2), (4,5), (7,6)` for
admission, less active service, no worse scheduled p99, timely useful
work, actual write and sync overlap, and each Twin operating gate; all
pairs must pass before claiming a win. The structural marker has
`hardware_timing:false`, `promotion:false`, `qualification_evidence:false`
and `deployment_authorized:false`; a passing structural audit is not a
speed or service verdict. Hash only the exact compact JSON after the
marker and space, without a trailing newline. Record actual pins in
the linked results page. Verify identity, all evidence digests, the
audit and retained ledgers before retiring only the owned scratch.
