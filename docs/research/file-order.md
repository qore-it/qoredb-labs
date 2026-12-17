# Can an indexed outcome log serve directly?

**Yes for the bounded history. No speedup follows from renaming the
same log a fused serving run.** Both can place one small directory
before complete request transcripts and use their original bytes for
reads, retries and delivery. The [device test](../verification.md#indexed-outcome-files--2026-12-17)
then asks whether even the storage dependency fits. It does not on
this host. See [D048](../architecture.md#d048--read-an-indexed-outcome-log-without-reinstalling-it).

## Reproduce

Use the [previously verified wave experiment](wave-order.md#reproduce).
Keep the exact wave runner, `report.json`, `wave-NNN.json` and its
separately recorded `WAVE_SHA256`. Do not regenerate the histories
to repeat an audit. The trial below used a new directory on XFS and
occupied about 57 MiB. It requires aligned direct synchronized writes
to regular files, not privileges or raw block devices.

Commands are identical in Nushell and Bash. Replace `WAVE_DIR`,
`WAVE_SHA256` and `WAVE_REFERENCE` with the existing evidence path,
pin and original executable. If generating both studies with the same
build, use that executable for both roles.

```sh
cargo build --locked --release -p qoredb-reference --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example file-faults
target/release/qoredb-goals verify-wave --bin WAVE_REFERENCE --work WAVE_DIR --sha256 WAVE_SHA256 --json
target/release/qoredb-reference file-order WAVE_DIR WAVE_SHA256 ./file-order
```

Preserve the new runner, directory and printed `FILE_SHA256`
separately. The verifier does not run either executable. The fault
example invokes the verifier on temporary copies, never edits the
original trial and checks the restored receipt.

```sh
target/release/qoredb-goals verify-file --bin target/release/qoredb-reference --work ./file-order --sha256 FILE_SHA256 --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
target/release/examples/file-faults target/release/qoredb-goals target/release/qoredb-reference ./file-order FILE_SHA256 WAVE_DIR WAVE_REFERENCE
cargo test --locked -p qoredb --features quorum --lib quorum::indexed
cargo test --locked -p qoredb-reference --bin qoredb-reference file_order::
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::file
```

## Alternatives and the actual dependency

The primary-source review changed the controls, not the durability
contract:

* [LogBase §§3.4–3.8](https://arxiv.org/pdf/1207.0140) uses log
  storage with a multiversion index, checkpoint reload and tail redo.
  [Tango §3.1](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/Tango.pdf)
  reconstructs views from the log. Give our outcome log a **persistent**
  covering directory rather than assuming a full replay or a second
  payload. Include startup and audit reads.
* [vCorfu §§3.2–3.4](https://www.usenix.org/system/files/conference/nsdi17/nsdi17-wei-michael.pdf)
  separates global and stream addressability with different replicas.
  [Aurora §§3.2, 4.3](https://media.amazonwebservices.com/blog/2017/aurora-design-considerations-paper.pdf)
  moves page construction and part of recovery to storage. A derived
  tier can buy a cheaper read. It still has to keep up, fence stale
  pages and survive the stated losses. D047 supplies the separate
  serving-state control. This trial does not benchmark either paper.
* [Autonomous Commit §2.2](https://www.cs.cit.tum.de/fileadmin/w00cfj/dis/papers/latency.pdf)
  distinguishes enterprise SSDs with protected power and a block
  device path from filesystem writeback. Test synchronized direct I/O
  rather than projecting [Frontier's buffered marker](frontier-029.md#what-would-the-device-have-to-do)
  to every medium. Do not assume this machine has those power or
  latency properties. A local completion is not a durable majority.

## Procedure

Select repeat zero of `InlineSeal` for Open, Guarded, Reply and
Abandon. Preserve all actual caller choices, including the guarded
point observation after the preceding ACK in Reply. Only one group
was released in Abandon. Use the same term, domain, generation,
placement, individual verdicts and linked history. The device trial
replays **already known bytes**. It does not let a real proposer
know the future or give unused work an ACK.

Build the two responders' records separately and require identical
bytes. Persist two copies of the same logical records per case.
On the same filesystem, prewrite nonzero data to the entire length
and sync files and directories. Start two persistent workers before
the first measured dispatch. Rotate four arms for 16 repetitions,
reversing halfway. Each pair has eight trials in each order.

| Layout | First barrier | Second barrier |
|---|---|---|
| Joint | Both whole records | None |
| Split | Both padded bodies | Both 4 KiB directories |

The [device probe](../../crates/reference/src/file_order/device.rs)
crosses each layout with a buffered positioned write then `sync_data`
or a single `O_DIRECT | O_DSYNC` positioned write. Requests are
4 KiB aligned. No short-write credit or silent fallback. Wait for
both completions before each dependent step. Setup, post-close
readback, archive open, full verification and query diagnostics
are separate. No reader treats a partial write as a complete vote.

The [pricing check](../../crates/goals/src/order_check/file/prices.rs)
validates the phase ordering on one monotonic clock. `elapsed_ns`
spans first dispatch through final replies. `service_ns` sums the
slower member call per barrier; `cut_only_ns` drops the first
barrier for Split. `busy_ns` takes the busier member's cumulative
time; `voter_service_ns` sums both. Window budgets are 120,832 ns
for 15,104 useful B and 75,520 ns for each later Guarded window
with 9,440 B. Price complete histories as well as individual windows.
Charge 8 ns per useful byte, corresponding to 100 MB/s with 20%
reserve. A timing fit would only justify testing the rest of the path.

## Check the file, not just its name

The [independent oracle](../../crates/goals/src/order_check/file/oracle.rs)
starts from the scalar D047 replay. Reconstruct every padded record
and require exact equality with both files. Do not trust the engine's
directory to tell the checker which keys exist. At each prefix
including genesis, compare full feed hashes and query 98 keys with
Latest and effective times 1 and 10. Confirm the result digest and
the exact transcript byte charges. Retry all requests and reject
changed bindings. Query timings cover the generated sweep, not cold
random reads. There is no index for arbitrary overwrites or ranking.

On disposable copies erase the directory, body or both for every
nonempty subset of windows. Cross with zero, one and eight newest
positions needing adoption. One is a boundary sensitivity, not a
claim that part of the actual eight-position vote was chosen.
An unavailable record costs its eight positions even if only a
directory was lost. Count overlapping obligations once:

```
required = |positions in damaged records ∪ unresolved suffix|
```

The [checker](../../crates/goals/src/order_check/file.rs) enumerates
individual positions independently of the engine's interval formula,
rebuilds exact before/after bytes and checks the transfer bill. A
refusal must leave the target unchanged. A successful repair requires
a verified donor, synchronized replacement of the affected regions
and complete verification. These are offline storage incidents, not
new elections. No third voter, current-read lease, recovered term,
power-loss guarantee or enduring failure-domain independence is
inferred from the files.
