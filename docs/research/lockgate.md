# Lockgate: interrupt selection between two complete packages

**The publisher's local pointer was ahead of the retained selection
in four of eleven exits.** After losing that pointer, all eleven
restores followed the retained selection and returned the right
retry outcomes and pending delivery. Picking by event head would
have accepted either package. [Quay](quay.md) found the same
ordering problem with individual records in a single generation.

Protocol: [lockgate-protocol.md](lockgate-protocol.md), SHA-256
`df1c8c633e03ba341bf0dc00c4facc35309bfbee30ca39dad0395c22683f6ce7`.
Single-owner synthetic fixtures under a private temporary directory.
The retained file is assumed to survive and stay current. This is
not a second device, a production format or qualification evidence.

Sources:
[lockgate.rs](../../crates/engine/tests/lockgate.rs),
[fixture.rs](../../crates/engine/tests/lockgate/fixture.rs),
[wire.rs](../../crates/engine/tests/lockgate/wire.rs),
[process.rs](../../crates/engine/tests/lockgate/process.rs),
[selection.rs](../../crates/engine/tests/lockgate/selection.rs),
[scenarios.rs](../../crates/engine/tests/lockgate/scenarios.rs).

## Actual packages and equal-head pair

One ordinary store generated three committed transactions (**head 3, 4
events**) and one shared read-only decision. After closing the store, package 0
was made with the real `backup` API and verified; it held a pending consumer
delivery through `2` with a real durable token and ACK `0` (`fixture.rs:100`).
The same generated store was reopened and **4 intervening decisions** (at most
**8**) changed retry and consumer state without changing the feed: one real
delivery ACK advanced acknowledged to `2`, the next poll offered a pending
delivery through `3` with a new token, and two read-only decisions added retry
outcomes. Closing and backing up/verifying again produced package 1. Both
packages are complete (`manifest.json` plus `store.qdb`, **581,632 physical
bytes each**) and verify against the same store identity, head `3`, events `4`
and feed digest. Their package digests differ. Package 0
had **2 absent** decisions and ACK `0`; package 1 had **3 present** decisions,
ACK `2` and pending-through `3` with a different token.

A rule that accepts equal head/events/store identity accepted **2** packages;
the exact binding selector accepted only the selected generation (**1**)
in `equal_head_control`. This is the equal-head ambiguity control, not a second
package-selection path. Local and retained state were published as separate
JSON files containing schema, store identity, generation, cut and package
SHA-256 (`wire.rs:105-137`). Local validation loads at most 64 KiB, checks
required schema/identity/digest fields, requires an existing local pointer to
match the selector generation/cut/digest when present, then verifies the
selected package and binds its verified store identity, head and digest to the
selector (`selection.rs:19-79`). Missing local selection state is accepted;
missing selector, missing package or mismatched local state is refused.

## Real child exits and durable publication

A child process is the same test executable with a private environment spec
in an ignored child entry. It obtains the publication lock, verifies
the prior and candidate packages and requires the same store, matching
cut and next generation. It writes and syncs the
local pointer, renames and syncs its parent directory, reads those bytes back,
then does the same for the separately stored selector before emitting a reply.
**11 explicit stop phases** were exited as real child processes, with no sleeps
or timing: before publication; pointer temp written/synced/renamed/dir-synced;
selector temp written/synced/renamed/dir-synced; after byte-check before reply;
and after reply. The reply was
emitted only after both durable synced files and selector readback matched the
bound bytes.

At the `pointer_dir` stop the local pointer was **dir-synced to the new
generation while selector was still old**, and the child had exited without a
reply. All **4** local-new/retained-old states were refused as
`unselected-local`; the **1** synced-selection-before-reply state had no reply
and recovered the new generation; the **1** after-reply state had the reply and
recovered the new generation. Old package selection was refused stale in all
**4** new-selector cases, and new package selection was refused future in all
**7** old-selector cases. **0** unselected replies were exposed.

## Local/primary loss, exact decisions, pin, retirement and exclusion

After deleting the generated primary, each exit test held a pin on
generation 0 across publication. We inspected the local pointer,
removed the entire local pointer directory and restored a fresh
private store using the surviving selector. All eleven cases matched
the exact expected registry, checkpoint, delivery and feed. Resubmitting
the original two-event write returned position 2 without adding events.

Two separate controls started with no local pointer at all.
Before retrying, we found all three expected decisions in package 1
and only the shared decision in package 0. Both had the same feed
digest but different consumer status and pending tokens, each
matching its original. Four read-only retries returned identical
outcomes. Acknowledging the restored token in package 1 advanced
the checkpoint from 2 to 3. Repeating the ACK returned the same
status without changing the feed. When we deleted the selected
package 1 but kept a valid package 0, recovery refused `missing`
and created no destination.

**15 refusal controls** passed: missing selector, damaged selector/pointer,
wrong schema, mixed identity, wrong digest, stale local, local ahead, mixed
local digest, missing package, wrong cut, damaged payload/manifest, swapped
package and swapped schema. The corresponding positive control
allowed a missing local pointer with the selector intact.

The reader holds a shared advisory lock and an open package
manifest. Before replacement, retirement refused `not-replaced`.
With generation 1 selected but generation 0 still pinned, retirement
refused `busy` and the old package remained verifiable. After
releasing the pin we retired package 0 and restored successfully
from generation 1 alone. A separate child holding the writer lock
blocked a second publisher without changing either pointer. After
release the publisher succeeded. A later attempt to republish
generation 0 was refused before writing either path.

## Marker, costs and commands

The structural line is byte-identical in debug and release; SHA-256 of compact
JSON after `QOREDB_LOCKGATE ` with no trailing newline is
`e7dc8b1439442888a6981e80fe96eae243edbfe291a24120602413bd34eb73aa`
(`lockgate.rs:19`). It contains the protocol hash and fixed flags
`synthetic:true`, `hardware_timing:false`, `promotion:false`,
`qualification_evidence:false`, `deployment_authorized:false` plus fixed
control counts. Variable store/package/feed/token digests and all costs are
only in `QOREDB_LOCKGATE_DETAIL`.

| Counted work per profile | Two loss controls and initial checks | Other controls including exits | Total |
|---|---:|---:|---:|
| Publication B (debug / release) | 903 / 915 | 23,137 / 23,445 | 24,040 / 24,360 |
| File / directory syncs | 3 / 3 | 75 / 72 | 78 / 75 |
| Package verification attempts | 4 | 67 | 71 |
| Bytes in successful checks | 2,326,528 | 37,806,080 | 40,132,608 |
| Restores | 2 | 12 | 14 |
| Restored B | 1,163,264 | 6,979,584 | 8,142,848 |

The shared normal counter also includes the missing-package refusal.
There were three retirement attempts, 27 successful lease acquisitions
and one busy writer. A complete pointer and selector change needs
two file syncs, two directory syncs and two byte checks. Counts include
control publications, not copying fixture files, store-internal work
or the backup API's own syncs. Encoded identity lengths vary by run.

Commands from Labs, the same for Nushell and Bash:

```sh
direnv exec . cargo test -j 1 --locked --offline -p qoredb --test lockgate -- --nocapture --test-threads=1
direnv exec . cargo test --release -j 1 --locked --offline -p qoredb --test lockgate -- --nocapture --test-threads=1
direnv exec . cargo clippy -j 1 --locked --offline -p qoredb --test lockgate -- -D warnings
direnv exec . rustfmt --check --edition 2024 crates/engine/tests/lockgate.rs crates/engine/tests/lockgate/*.rs
```

## Trust assumptions, limits and what is not tested

- **Trusted selector assumption.** The separately stored selector latest value
  is trusted for this loss model. It is a second directory under the same
  scratch account, not a second device, independent custody, authentication,
  provenance or fencing token. If selector, local pointer and old package are
  rolled back together to a coherent old generation, the exact selector accepts
  that old generation. [Watchpost](watchpost.md) demonstrates this limit.
  Detecting correlated rollback needs freshness held outside
  every rolled-back source. No device or host failure is simulated.
- **Power loss and crash durability.** Exits are explicit child `process::exit`
  stops, not abrupt kills or power loss; file and parent syncs plus byte checks
  are performed, but no claim is made about a filesystem that ignores sync or
  torn writes. The pre-parent-sync selector rename/dir phase is visible on the
  live filesystem under controlled reopen and carries no crash-durability
  claim. Backup/restore/retirement crash recovery and temporary-file cleanup
  after power loss are not tested.
- **Cooperative pin and single-writer lock.** Pins and writer exclusion use
  advisory `flock` leases among cooperating processes in one trusted Linux
  account. A reader pin blocks retirement only because retirement also takes the
  exclusive lease; a noncooperating process can unlink files despite an open
  descriptor. The one-step successor check rejects stale publication
  under that lock; it is not independent fencing or partition recovery.
- **Fixture scope.** Fixture preparation closes the ordinary store twice; this
  is not a live-backup test. Only one writable store is open per preparation.
  The fixture checks selected package bytes via `backup::verify` and binds
  verified identity/head/digest, assuming SHA-256 collision resistance. It does
  not decode every package payload into a second feed comparison at selection
  time (feed equality was established by the fixture and restore checks), does
  not test forged/authenticated packages, external-tier backups, large stores,
  concurrent multiple readers, production files, services, network or
  deployment.
- **No scale or timing conclusion.** Costs are synthetic operation counts from
  this small fixture; no throughput, latency, hardware timing, capacity or
  100 GB/2 PB conclusion is inferred.
