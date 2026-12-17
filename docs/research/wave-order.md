# Can serving catalogs run ahead of ordered decisions?

**Only when the inputs are already available.** On three open windows,
lookahead shortened the median time through drain from 154.52 to
124.68 ms compared with serial preinstallation. The stronger control,
[witnessed inline publication](cut-order.md), needed just 76.50 ms.
See [the measurements](../verification.md#preinstalled-waves--2026-12-17)
and [D047](../architecture.md#d047--preinstall-private-catalogs-and-release-one-window-at-a-time).

## Reproduce

Use a fresh directory on sync-honoring local storage. The recorded
generated trial occupied about 1.6 GiB on XFS. The commands below
are identical in Nushell and Bash. Do not use a live store.

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example wave-faults
target/release/qoredb-reference wave-order --generated ./wave-order
```

Keep the exact executable and printed `sha256` separately. Substitute
the digest for `REPORT_SHA256`. The checker reads the executable for
identity, not execution. It consumes `report.json` and `wave-NNN.json`,
not mutable stores. It does not repeat the timed experiment.

```sh
target/release/qoredb-goals verify-wave --bin target/release/qoredb-reference --work ./wave-order --sha256 REPORT_SHA256 --json
target/release/examples/wave-faults target/release/qoredb-goals target/release/qoredb-reference ./wave-order REPORT_SHA256
cargo test --locked -p qoredb --features quorum --lib -- quorum::tests::wave quorum::replica::wave
cargo test --locked -p qoredb-reference --test late_order vote_order::wave
```

The [fault checker](../../crates/goals/examples/wave-faults.rs)
copies only evidence into a temporary directory, changes one report
or peer field at a time, recomputes the affected digests and requires
the expected rejection. It restores the exact evidence and checks
the receipt again. The separate process test aborts children and
removes one voter directory per disposable history.

For a physical check on the original, closed trial, use the following
command in either shell with Nushell and `filefrag` installed:

```sh
nu tools/wave-blocks.nu ./wave-order REPORT_SHA256 ./wave-blocks
```

This [supplement](../../tools/wave-blocks.nu) needs readable physical
offsets on one device and dense, settled 4 KiB maps. It checks the
catalog inventory and records the raw maps and file hashes. Count
each physical block once across the two voters' catalog files **within
one sample**. `extra_bytes` counts blocks absent from both serving
files, not space guaranteed reclaimable. Exclude filesystem metadata,
owner files, ledgers and other histories. Do not infer distinct space
from a successful clone, file length or `st_blocks` alone.

## Fixed inputs and schedule

Restore a single sealed genesis per sample, with members 0 and 1
active in term 2 and member 2 unavailable. Each window has eight
transactions. Use four 472-byte values per successful write
transaction, two per lane. Count only committed application text.
All work is generated; actor and branch are zero. Execute ten
repetitions of five paths per shape, rotating and reversing halfway
so each pair runs five times in each order.

| Shape | What is available | What may be published |
|---|---|---|
| Open | Three independent windows completed at genesis | 24 updates, 45,312 B |
| Guarded | Same timing; later windows depend on keys in the first | 18 updates and six controls, 33,984 B |
| Reply | Only the first window. Begin the next eight at the newly acknowledged cut. Read and copy the predecessor's actual text into the first write. | 24 updates, 45,312 B |
| Abandon | Same as Open; stop releasing after one window | Eight updates, 15,104 B |

In Guarded each later window starts with an empty `[0,2)` range
that now conflicts, a unique insert of existing key 2, and a read
of key 0 effective at time 1 before the first write at time 10.
Expect `Conflict`, `Exists`, `ReadOnly`, then five commits. The
controls advance history and bind retries without delivering writes.

* **InlineSeal** prepares one offer, overlaps a private suffix with
  the vote and verifies the stored frame on activation. Follow the
  feed, then seal and install before the next window.
* **Single** privately installs one window before its vote. **Ahead**
  dispatches all three together where possible. Each voter has one
  worker; each release still needs its own majority vote and majority
  application. Both close the replaced handle during application.
* **SingleDrain** and **AheadDrain** change only retirement. Hold at
  most three old handles and close them by final flush. This is not
  file reclamation. For Reply both Ahead paths use single offers.
  For Abandon only the Ahead paths build the unused windows.

## What the checker establishes

The [scalar replay](../../crates/goals/src/order_check/history/waves.rs)
reconstructs the actual inputs, decisions, receipts, linked quorum
heads, application commitments and feed at every prefix. It checks
the digest of all returned views, including control positions.
Retry every request in groups of four before and after reopening
in term 3. The leader must stay at the same head. The [peer audit](../../crates/goals/src/order_check/wire/waves.rs)
checks all exchanges inside the timed interval, including unanswered
requests, current-term read barriers, actual late observations, one
selected root per voter and immediate follow pages. The first inputs,
clean reopen, exhaustive prefix reads and retries are outside the
through-drain timer. Reopen time includes election, not crash recovery.

The [storage check](../../crates/goals/src/order_check/waves/storage.rs)
reconstructs acceptance and proof request lengths, checks each
frontier and ties measured growth in vote frames to the bytes bound
and freshly rehashed. Logical request bytes, encoded frame growth
and filesystem allocation are distinct. `projection_growth` counts
the serving catalog and both owners, including unused owner fragments;
it does not include every retained private catalog. `catalog_files`
and `catalog_block_charge` cover all retained catalog files **before**
the final serving handle closes. Closing can change their size.
The report pins observations, not the truth of clocks or devices.

## Read the costs

* ACKs and drain start at the first dispatch. `release`, `vote`,
  `application`, `through_feed`, `caller` and `await_ready` sum the
  respective intervals over a history, not over parallel voters.
  `release` runs from dispatch of the final choice through ACK,
  including both rounds. `through_feed` starts at each ACK.
* `worker` takes the larger voter sum of forks, builds, installs
  and checks. `overlap` takes the larger voter sum of intersections
  of a released successor's build through verification with its
  predecessor's release through ACK. Unused work is billed but earns
  no useful overlap or payload. `finish_unused` is the final wait
  and discard, not all time already spent by the worker.
* `free_ledger` removes only the exclusive part of each voter's
  commit call and recomputes the round end. Keep concurrent draft
  time and all majority application. `ledger_only` sums the slower
  commit call at each release. These are separate sensitivities.
* `free_decisions` keeps only worker time. `install_only` keeps just
  the larger sum of private installation intervals. For inline, both
  use the timed post-read flush calls, including proof writes.
  `offer_floor` adds late caller work and, for single offers, waits
  for both installations **per window**. None of these changes what
  actually ran. At 100 MB/s with 20% reserve, allow 8 ns per useful
  byte. Stop if installation alone misses that limit.

This is a local schedule comparison. It does not measure sustained
independent-site bandwidth, durable power-loss latency, cold history,
indefinite reclamation or representative qualification.
