# Can a verified standby leave the old view serving?

[D056](custody-order.md) kept the checked replacement and verified it
while readers were excluded. D057 compares that readback **inside
exclusion (Late)** with verification under separate observation
**before the drain (Early)**. Both rebuild one pack from three donors,
stage privately, drain readers, publish the same selection and retire
displaced files without renaming the verified payload.

[Decision](../architecture.md#d057--verify-before-draining-readers) ·
[Measurements](../verification.md#standby-repair-and-retirement--2026-12-18)

## Reproduce

Start with the [D056 custody trial](custody-order.md#reproduce) and earlier reports, pins and executables; reuse the files, do not rerun the workload or substitute a producer. This trial needs a fresh local XFS directory outside the input tree, the original Linux direct-read and block-accounting prerequisites, and space for copies and fault exercise. The runner reads the D056 trial and writes only the fresh output directory. Commands work in Nushell and Bash; replace placeholders with retained paths and pins. `CUSTODY_SHA256` is the D056 custody report pin; `OVERLAP_SHA256` is printed by the third command; `SCAN_SHA256` is the earlier scan pin.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example overlap-faults
target/release/qoredb-reference overlap-order CUSTODY_DIR CUSTODY_SHA256 ./overlap
target/release/qoredb-goals verify-overlap --bin target/release/qoredb-reference --work ./overlap --sha256 OVERLAP_SHA256 --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence::overlap
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/overlap-faults.rs),
prefix the complete `verify-overlap` command above, including the checker path,
with `target/release/examples/overlap-faults`. It copies the trial into a
disposable directory, checks refusals for altered evidence and files, and
requires the restored clean receipt byte for byte.

## Paired repairs and sampling

Use both D056 histories without new transactions. Run Late first on
sparse, Early first on scattered. From masks `[3,12]`, repair these
`(volume, role)` pairs: `(0,1) (1,2) (0,0) (1,3) (0,4) (1,0) (1,0)`.
The first four restore missing roles. The last two return to the
same filename with a different generation. Each turn runs Latest,
Effective and Migration at 512 B across all 12,289 cuts. The checker
rebuilds the histories and inventories 92 files, requiring single-link
read-only holders and empty inactive slots.

The first pilot left **524,288 B** unexplained beyond direct transfers.
The second distinguished logical reads from storage traffic, but
measured unlock before the caller received its grant. Neither pilot
counts as service evidence. The final trial includes a new reader's
completed queries. Median interruption fell **16.59 → 3.19 ms**;
median full repair rose **83.69 → 86.28 ms**.

## Standby invariant and protocol

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap.rs)
uses two fixed banks per role. A [selection page](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/selection.rs)
binds the ordered roots, domain, epoch, generation count, turn, masks
and bank bits. At most one inactive slot plus unpublished `NEXT` may
be outstanding. Any unpaid cleanup blocks another repair. Reopen needs
an exact external selection, matching `ACTIVE` and full acquisition.

1. [Reconstruct](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/stage.rs)
   from three other live donors and the checked root. Roles below
   three also need the authenticated key table and root replica.
   Write, close and sync the candidate and prepare `NEXT`.
2. Early arms a separate [observer](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/alarm.rs)
   and authenticates the candidate before draining. Late does so
   after the drain. In both cases another thread attempts a hit and
   a miss after the first readback block. Admission closes to new
   leases at `Draining`; an earlier reader must finish before `Locked`.
3. Recheck the grant, candidate, coverage and pending page. Rename
   `NEXT` to `ACTIVE`, sync the parent and check the installed page.
   Transfer the checked handles, changing the key copy when necessary.
   Dispatch the new grant and complete a reader's probes **before**
   releasing old holders and removing the retired files.

## Clock, storage and workload accounting

The [checker](../../crates/goals/src/order_check/sector/volume/overlap.rs)
requires every mark, total repair, restart and sweep time within
`1..=600,000,000,000 ns`, marks strictly increasing in schedule order (Reading
and Checked before Draining only in Early), and `drain < held_end_ns <= next
mark`. `Serving < resume_ns < Collected`. `cut_ns` is `Draining`
through `resume_ns`; `total_ns` includes collection. The [reconstruction](../../crates/goals/src/order_check/sector/volume/overlap/evidence.rs)
checks the witness before, held across withdrawal, refused new entry, stale old
grant, fresh answer, marker layout, both root halves and file inventory.

The verifier counts logical reads and writes independently on each side of the
drain using [per-thread `rchar`/`wchar`](https://man7.org/linux/man-pages/man5/proc_pid_io.5.html)
(excluding the sampler's own read) and
requires monotone task and every block-layer counter to meet requested bytes.
Rebuild charges three donor pack reads plus key/root where present; verification
charges target pack and key/root; staging charges written outputs; root and
selector pages are checked separately. Storage traffic above direct reads
must stay below `min(keys, pack)`; the peak was 20,480 B. Each 512 B sweep checks
answer digests, charges, earlier probes and winners, cross-links and its own
before/after counters.

The [price screen](../../crates/goals/src/order_check/mount/price/volume/overlap.rs)
is conditional, not a replay of timings. It uses maximum `cut_ns` and `total_ns`
per profile and mode against an 800,000,000 ns/s budget (20% reserve):
`max_permitted_cut = floor(budget/q)`, `cut_fit` compares `q * max_cut_ns`, and
`lanes = ceil(q * max_total_ns / budget)`. Headroom adds 16 watches, 2 instances
and 6 files per lane, queue capacity at least 16, 32 MiB per site per lane, and
private staging `lanes * size * (P + key + 8192)` bytes. Traffic keeps D056
Live charges. Add `ceil(9q(K+8320)/5)+8320q` B/s for three transfers
of guarded keys `K` and roots on three roles in five, plus two more
selector pages per repair. Given `m` useful members of `g`, an ideal
extra read costs `ceil(qG(g-m)/m)` B/s for guarded pack size `G`.
This tests traffic only. `schedule_fit` intersects resources, cut,
urgent (900 s) and weekly bounds for **all members due** at the
minimum rate-based lane count. `single_owner_fit` also requires one
lane; `joint_device` instead adds the durable decision clock.

For each deadline `T`, a lane completes at most
`floor(T × budget / (g × max_total_ns))` whole groups. The separate
[whole-group calculation](../../crates/goals/src/order_check/mount/price/volume/overlap/whole.rs)
prices enough lanes for `ceil(qT/g)` groups at **both** horizons.
It rechecks resource headroom without predicting independence or
contention. Fourteen lanes was the admission estimate from D056
medians, not a measurement of this trial.

## Failures, receipt chain and independent checks

The Early arm injects **12 faults on each history, 24 incidents total**; Late
injects none. Faults and expected phases/results: Revoked (Staged, Stale);
BadPack, BadKey, BadRoot (Staged, Corrupt); Swap, Alias (Checked, Stale);
Permission (Locked, Stale); Sibling (Reading, Stale); Selector (Locked,
Corrupt); Drain (Draining, Unavailable); Published and Serving (Unavailable).
Each incident checks marker hash, old witness, expired grant refusal, rejected
wrong pin, blocked second repair, cleanup count three, restored witness and
fresh grant. Published/Serving advance selection where the marker changed.
Candidate failure alone leaves the old grant usable; revocation,
sibling damage and completed publication do not. Unit tests cover a pinned reader finishing
while another writer is refused, failed standby leaving the old view valid
without accumulation, interrupted publication requiring the exact marker and
bounded garbage, and a returned filename not reviving a grant.

The runner binary SHA-256 is
`826027f36b8db4ea07042ef89c489154fe2293d8fa0dc70661db8637412a7087`; the archived
report SHA-256 is
`4fc017979a7a834bf5abfd2dd1d1a9cdf4c384b1ba1fe8d816df4a2c34fa65f8`; the checker
binary SHA-256 is
`b0b0440aff285dd72be431ffcd03a6ed5fa386016f4ae5683628a8c521493eae`; the receipt
SHA-256 is
`5b660f89f10b52e0775c5af69031b2c73463ab5760c7e6136249764d70ed777b`.
The report is `qoredb-reference/overlap-order/v1`, profile `generated-local`,
qualification `none`, binding D056 custody report pin
`689470db80a6a81fe20b6d04e39a0f62ce6f32b19f45b55bfd375c114a11c306`.
`verify-overlap` pins the supplied [runner](../../crates/reference/src/sector_order/volume/overlap.rs) and report, replays custody, fence,
columns, directory, routes, sector, value, scan, mount, file and wave, checks
92 arm files, reconstructs both histories and root halves, and verifies all 28
turns, 84 sweeps, 24 incidents, event order, witnesses, bytes, identities and
the conditional capacity screen. The
[negative controls](../../crates/goals/examples/overlap-faults.rs) use the
prefixed command to reject 63 alterations to reports, markers, holders, aliases and
orphans in a disposable copy, then require the restored clean receipt byte for
byte.

## Scope and related system evidence

This is one exclusive local XFS experiment with two generated histories, one held reader and one staging path at a time. Pins, inode IDs, clone counts, timings and counters are consistency checks, not attestations. Reopen needs a trusted current selection; no receipt revives a grant. Parallel lanes, grouped storage, balanced losses, absolute scratch and service deadlines are pricing assumptions; no distributed selection, power cut, growth, sustained rate or qualification was exercised.

* [RCU §2 grace periods](https://docs.kernel.org/RCU/whatisRCU.html) separates
  covering prior readers from the update backlog and callback throttling. D057
  likewise bounds one reader drain and one inactive slot, but charges remaining
  work and does not infer a sustained update rate or distributed grace period.
* [SQLite WAL §2.1, §6](https://www.sqlite.org/wal.html) distinguishes
  snapshot readers from checkpoint starvation by continuous readers. Refusing
  new entries during `Draining` protects one withdrawal; this trial does not
  establish progress under continuous readers or a checkpoint policy.
* [Ceph peering Concepts](https://docs.ceph.com/en/latest/dev/peering/)
  separates placement state (temp, stray, recovery) from recovery work. D057
  separates standby selection/publication from retiring displaced files; a
  verified standby is not placement correlation or recovery of every holder.
