# Basin safety exits and loss controls

[Frozen plan](basin-protocol.md) · [Writer](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin.rs)
· [Selection window](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/window.rs)
· [Exit harness](../../crates/engine/src/backup/stillwater/mooring/capstan/fairway/basin/exits.rs)

This is the small synthetic safety branch only. It does not run the timed
panel, measure latency, use scale fixtures, or authorize production. Every
case starts from a fresh generated seed store and a private 0700 root with an
owned marker. The actual `Publisher` and ignored child process exercise real
process exits; generated primary stores are removed before recovery.

## Coverage

Ten child exits cover targets 17+18 (write and read-only pair), 19+20
(old-cut conflict and write), 22+23 (ACK and write depending on the poll at
21), and the terminal pending poll at 24. Boundaries are observed before
rename (`Synced`), after rename (`Renamed`), after sync/readback and before
reply (`Checked`), and after the reply prefix is emitted. Every exit uses the
same real publisher on a schedule spanning three blocks of eight,
with mixed folds, including
partial-pair folds. Each selection carries two earlier unapplied row images
forward; a ninth unresolved image is refused and cannot alter the prior
selection.

Four exits kept the old selection and six exposed the complete new
selection. None selected just one member of the interrupted pair.
We observed 196 replies over the pipe and replayed 30 outstanding
records in ten recoveries. Each recovered index was at most four
records behind. The reply
prefix is a separate observable pipe prefix (`BASIN_REPLY `) and never
contains a member before publication readback. Recovery removes the generated
primary, restores the protected package, validates and applies the whole
window chain to a durable overlay at its recorded fold, materializes into a
restored store, checks exact source outcomes before retry, and double-retries
guarded decisions, ACKs and pending polls. Existing outcomes and delivery
tokens are identical, including lost replies after readback. Checks compare
the feed, decisions, retries, consumer checkpoint, transfer/redelivery
contents and terminal pending state. The harness inspected the
generated source before deleting it to build the comparison oracle,
not to populate the restored index. Retry cuts came from the
original schedule. A poll lost before selection could issue a fresh
token; both selected pending polls preserved the original one.

Controls refuse damaged selection bytes and damaged rehashed image/header
bytes, a missing selection, a disconnected window relative to an earlier
index, a stale selection behind a later index, a concurrent publisher, a
foreign generation anchor, and a ninth unresolved position. A failed
publication preserves the previous selection bytes. No local slot files,
queues or witnesses are created.

## Checks and pins

Run the debug and release profiles with the same focused filter
in Nushell and Bash:

```sh
cargo test -j 1 --offline --locked -p qoredb --lib backup::stillwater::mooring::capstan::fairway::basin::exits -- --test-threads=1 --nocapture
cargo test --release -j 1 --offline --locked -p qoredb --lib backup::stillwater::mooring::capstan::fairway::basin::exits -- --test-threads=1 --nocapture
```

Both profiles emit the same deterministic compact `QOREDB_BASIN_EXIT` line
with `synthetic:true`, false timing/promotion/qualification/deployment flags,
and the frozen plan digest. Hash the compact JSON after the prefix and space,
with no trailing newline:

| Artifact | SHA-256 |
|---|---|
| Protocol file (`basin-protocol.md`) | `9df53fc6d0653ee49aa1f13d894602b1f7e93710e617893756a24ef478377651` |
| QOREDB_BASIN_EXIT, both profiles | `fa243be1de29905395eb23e133650bfb2c581b6d6abf4eb9fa55500e02fb9540` |

## Limits

A process exit is not a power-loss proof; visibility after rename is checked
for the actual namespace change, not claimed durable before directory sync.
The branch does not use the layered replacement split (`seal` is `None`), so
readiness ordering of a sealed layer is outside this exit branch. It checks
only row-image selection and recovery on tiny generated fixtures and does not
claim rollback detection of the trusted path together with all other state,
independent storage failure domains, or 1–10 TB extrapolation. Keep private
paths, store IDs and generated tokens out of shared reports.
