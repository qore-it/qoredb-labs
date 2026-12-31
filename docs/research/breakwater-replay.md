# Reproducing Breakwater

[Frozen question](breakwater-protocol.md) · [Results](breakwater.md)
· [Data and independent comparison](../../crates/engine/tests/breakwater.rs)
· [Copier](../../crates/engine/src/backup/stillwater/breakwater.rs)

## Small correctness checks

From Labs in the cached environment, same commands in Nushell and Bash:

```sh
cargo test -j 1 --locked --offline -p qoredb --test breakwater
cargo test -j 1 --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater
cargo test -j 1 --release --locked --offline -p qoredb --lib backup:: -- --nocapture --test-threads=1
```

The library panel includes [Stillwater](stillwater.md) and
[Lifeline](lifeline.md). The `breakwater` integration target checks
the generator. Ordinary tests skip the expensive stages by design.
Only the explicit procedure below can count as a scale screen.

## Optional 100 GB generated screen

This creates **large files**. Use only authorized disposable local
storage, never an existing store or deployment. One owner, no other
access to scratch, no unrelated writers or cleanup. Use a canonical
parent outside the repositories. Allow at least 1 TB available
before starting. [Scratch checks](../../crates/engine/tests/breakwater/scratch.rs)
sum generated file lengths, not allocated blocks. They sample the
450 GB cap and require room for remaining growth plus 512 GB free;
they are not quotas. Monitor the volume separately. Stop on a
refusal, interruption or inconsistency and retain the evidence
privately. Do not present a partial or previously used directory
as a new trial.

Nushell, replacing `SCRATCH_PARENT` with the approved absolute path:

```nu
$env.QOREDB_BREAKWATER_DIR = (^mktemp -d SCRATCH_PARENT/qoredb-breakwater.XXXXXX | str trim)
$env.QOREDB_BREAKWATER_AFTER = "0"
```

Bash:

```bash
QOREDB_BREAKWATER_DIR=$(mktemp -d SCRATCH_PARENT/qoredb-breakwater.XXXXXX)
export QOREDB_BREAKWATER_DIR
export QOREDB_BREAKWATER_AFTER=0
```

Run the following load command (same in both shells). Require a
successful result and read `Breakwater load:`. The first durable
checkpoint stops at or before transaction 12,500. Each invocation
finishes its current transaction after 445 s of load work if it
has not yet reached its checkpoint. This is a clean stop, not a
benchmark interval. Keep **one** directory through the entire run.

```sh
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater load_history -- --exact --ignored --nocapture --test-threads=1
```

Only after a verified `complete=false` result, set the next starting
value to the exact reported `head`, not elapsed time, events or
bytes. Example for head 12,500:

Nushell:

```nu
$env.QOREDB_BREAKWATER_AFTER = "12500"
```

Bash:

```bash
export QOREDB_BREAKWATER_AFTER=12500
```

Run the load command again. Reopen checks the saved store identity,
counters and last generated transaction before appending. Require
`head=25000`, `events=100000`, `retained=100000000000` and
`complete=true`. Then run each stage **once** in order (Nushell
and Bash). Check that exactly one test ran and passed at each step.

```sh
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::breakwater::trial::copy_history --ignored --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater restore_image -- --exact --ignored --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --test breakwater reconcile_history -- --exact --ignored --nocapture --test-threads=1
cargo test -j 1 --release --locked --offline -p qoredb --lib -- --exact backup::stillwater::breakwater::trial::compare_images --ignored --nocapture --test-threads=1
```

Keep the structural lines and separate size observations. Do not
publish the raw directories, tokens or store-specific sidecars.
Only after confirming the result and ownership retire this trial's
scratch. The generated store is not an installation, and an older
restored identity must never be served alongside its original.

For each `QOREDB_` report, hash only the exact compact JSON following
the space, without the trailing newline. Require the frozen protocol
digest in the report. The small structural line must match across
both profiles; the scale line is release only.

| Artifact | SHA-256 |
|---|---|
| [Protocol](breakwater-protocol.md) | `3208369b639ed286cf138ceed794903510e06db87d389047e44e0c6396f5a00b` |
| QOREDB_BREAKWATER | `f020acd07ac4bd45f3492bedf247e5c98ca157729296707f2ac49ea363abd764` |
| QOREDB_BREAKWATER_SCALE | `876360e458093be35ddfb52e1bf3f65b3fbf1854f145868eb1863907ab55c0eb` |
