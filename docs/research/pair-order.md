# Can already-due repairs share one durable selection?

[D057](overlap-order.md) measured one retained repair lane and a new grant after every publication. D058 compares two schedules for the same two already-due, disjoint repairs: one **shared** selection and marker write for both ready repairs, or **separate** selections after the same parallel private preparation. Both use Early verification, three authenticated donors per target and bounded staged copies.

[Decision](../architecture.md#d058--share-one-selection-for-ready-disjoint-repairs) · [Measurements](../verification.md#paired-repair-selection--2026-12-18)

## Reproduce

Start with the [D057 overlap trial](overlap-order.md#reproduce) and earlier reports, pins and executables. The D057 Late input is complete from both histories and is **not republished**: `pair-order` reads the retained Late marker, slot files and report, copies slots into a fresh local XFS directory outside the input tree, and writes only the fresh output directory. The trial also needs the original Linux direct-read and block-accounting prerequisites and space for copies and fault exercise. Commands work in Nushell and Bash; replace placeholders with retained paths and pins. `OVERLAP_SHA256` is the D057 overlap report pin; `PAIR_SHA256` is printed by `pair-order`; `SCAN_SHA256` is the earlier scan pin.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example pair-faults
target/release/qoredb-reference pair-order OVERLAP_DIR OVERLAP_SHA256 ./pair
target/release/qoredb-goals verify-pair --bin target/release/qoredb-reference --work ./pair --sha256 PAIR_SHA256 --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence::overlap
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/pair-faults.rs), prefix the complete `verify-pair` command above, including the checker path, with `target/release/examples/pair-faults`. It clones the trial into a disposable directory, checks refusals for altered evidence and files, and requires the restored clean receipt byte for byte.

## Paired repairs, schedules and observations

Reconstruct D057's seven Late advances and verify its final marker. Copy
the holders needed for a **new physical starting selection** with masks
`[3,12]`. No new transaction is decided. Each arm runs these pairs of
`(volume, role)` repairs:

1. `(0,1)+(1,2)` restores one missing role in each volume.
2. `(0,0)+(1,3)` restores both volumes to full coverage.
3. `(0,4)+(1,0)` replaces live parity and data.
4. `(0,2)+(1,0)` replaces two live roles and returns the second
   target to its original bank.

Sparse runs shared then separate; scattered reverses the order.
The [runner](../../crates/reference/src/sector_order/volume/pair.rs)
starts two workers together and compares publication **once both are
ready**. It records the gap between their completion times. Shared
publishes mask `3` once. Separate publishes `1` then `2` or the
reverse, alternating the order. In total: 16 rounds, 32 preparations,
24 selections. The unready case below is separate from this timing.

Every round exercises Latest, Effective and Migration at 512 B over all 12,289 cuts; 48 sweeps give **589,872 post-repair queries**. Shared arms add **26 incidents** (13 faults on each history); separate arms have none. The checker rebuilds both histories and inventories **92 files** with single-link read-only holders and empty inactive banks. The [extra evidence](../../crates/goals/src/order_check/sector/volume/pair.rs) requires every worker's marks and counters, paired sector intervals, exact selector I/O `[8192,4096]` and each cut's retired count.

Median cumulative interruption per pair was 3.05 ms shared versus
6.04 ms separate. The largest single interruption was 3.49 versus
3.79 ms. Neither establishes sustained throughput.

## Two preparations and one shared marker

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/pair.rs)
opens with the exact expected selection and a two-slot debt bound.
`reserve` requires distinct targets, empty debt and the current grant.
It retains the identity of each target volume's active observer.
`prepare` rebuilds from donors, writes and syncs an inactive slot,
checks continuity and arms a separate observer before readback.
Roles below three include a key table and root. Preparation writes
no `NEXT` page. Damage to a standby alone does not revoke the
serving view. A changed serving file does.

`select(mask)` takes only the requested ready subset and never waits for an unprepared lane. It validates the live marker/grant, each selected lane's observer and held proof, advances `Selection` once for the masked roles, writes and syncs `NEXT`, closes admission at `Draining`, locks and revalidates, checks `NEXT` byte for byte, then renames it over `ACTIVE` with a parent sync. One `install` replaces each prepared role; one fresh grant is issued and served before old holders and retired files are released. Shared mask `3` performs one selector write, marker rename, drain and grant for both repairs; separate masks perform two.

Only a selection made through this reservation advances its grant.
Distinct volumes can carry proofs across that cut, conditional on
the same active observer, current grant and unchanged candidate.
Even a non-donor replacement on the same volume invalidates the
proof. Explicit rotation invalidates the entire reservation.
A unit test holds one preparation at `Staged` and publishes its
peer without waiting for the held worker.

## Faults, rejection markers and clock accounting

The shared arm's **13 fault kinds** inject failures at dependency, readback, drain and publication boundaries; each incident checks marker hash, old/latest witnesses, expired-grant refusal, a rejected wrong selection pin, blocked second reservation while cleanup debt exists, cleanup count and fresh restore:

- Donor/Key/Spare use dependent same-volume targets: mask `3` is `Invalid`, mask `1` selects, mask `2` is `Stale`; unused preparation leaves 1 or 3 files.
- Unready leaves the peer unprepared: `3` is `Unavailable`, `1` selects alone, preparing the peer then `2` selects it.
- Damage/LateDamage/Active change a staged pack or active keys around the cuts: `Stale` where proof or volume binding is invalid; Key/Spare/Damage-type paths clean 3 files.
- Drain interrupts at `Draining`; Selector flips byte 104 of `NEXT` after staging, so `check_pending` rejects the marker `Corrupt` before rename; Revoked rotates the grant before `select`. Cleanup is 6 files and the old marker remains.
- Published interrupts after rename but before installation; Serving after installation/grant issuance. Both leave the new marker, make old and partial grants `Unavailable`/`Stale`, reject the wrong selection, clean 6 files. Partial publishes one of two roles then interrupts, requiring that exact cut, never the old one.

Both builds must overlap: the later start precedes the first `Built`.
Each worker reports `Built < Staged < Reading < Checked`. Verify
three donor reads, target readback, selected root and any key/root
copy. Require exact per-thread logical bytes, storage residual below
`min(keys,pack)` and one combined block span covering both workers.
Do not sum overlapping block observations.

Readback finishes **before** the selector is staged. Check
`Staged < Draining < Locked < Published < Serving < Collected`,
`Draining < held_end <= Locked` and `Serving < resume < Collected`.
The old reader finishes, new entrants are refused during the drain,
and another thread completes a hit and miss under the fresh grant.
Sum `Draining` to `resume` for reader interruption. Sum start to
`resume` for delivery and start to return for **selector occupancy**.
The difference is the post-delivery interval, including retirement.
Round time also includes preparation, queueing and instrumentation.

## Conditional capacity and receipts

The [price screen](../../crates/goals/src/order_check/mount/price/volume/pair.rs)
evaluates 40 D057 rows × 12 group sizes × two inherited repair rates
× two schedules. Let `B = 800,000,000 ns/s`, `q` be useful repairs/s
and `g` the number of volumes per group. Use the worst observation
of each metric per history and schedule.

* Require `ceil(q × max_total/(2B))` paired lanes and enough whole
  pairs of groups at both 900 s and seven days. Each lane completes
  `floor(seconds × B/(g × max_total))` such pairs. Add 32 watches,
  four instances, 12 descriptors and 64 MiB per site per lane, plus
  32 B per volume for continuity. Private staging costs
  `2 × lanes × g × (pack + key + 8192)` bytes.
* Shared earns `floor(q × 3 × 4160 / 2)` B/s for a selector write
  and two reads avoided per ready pair. A full retry charges five
  guarded packs, three guarded key/root transfers, four guarded pages
  and `128 × n` push bytes. A failed member also forfeits its pair's
  saving. Group usefulness has to satisfy both deadlines and traffic.
* Check cumulative interruption against `2B/q`, the largest single
  interruption against `B/q`, then the entire selector against `2B/q`.
  `detached_fit` is a counterfactual ending serialization at delivery;
  it leaves full work and scratch on the lanes. The implemented selector
  fails every case. Neither price proves independent lane progress.

At scattered 2 PB, 128 sites and `g=64`, the 138/s rate implies 11
paired lanes and 5,455,740,928 B private staging for either schedule.
Before the selector constraint, shared needs at least 63 useful members
and separate 64. An extra attempt per two useful repairs adds
1,326,681,216 B/s and fails even without the timing constraint.

SHA-256: runner `a7dcf11ed8112f1c25f4e7e3b7bddfc6a2eb2de4b187055e076530108a836b1b`,
report `021824d7a6217d527e945a7717545cae54a28924e59aa84e824cff29e66135e9`,
checker `63f85501f629b07870e31cf4e932d6d2f4bffdd8ef4a74bf666d6fc1e22f4b97`,
receipt `a22d34583a252ed5d43166c321e0315b9f8b36a269044a261a50c88254481973`.
The `qoredb-reference/pair-order/v1` report is `generated-local`,
qualification `none`, and binds D057 report
`4fc017979a7a834bf5abfd2dd1d1a9cdf4c384b1ba1fe8d816df4a2c34fa65f8`.

`verify-pair` checks the entire D057 chain before replaying D058.
The [negative controls](../../crates/goals/examples/pair-faults.rs)
reject **68 alterations** to evidence, pins, immutable files, aliases
and orphan slots, then require the restored receipt byte for byte.

## Scope and related system evidence

This local XFS study uses two generated histories on one private
device. It does not establish distributed selection, correlated
loss, power-cut recovery or sustained rate. File identities,
timings and counters are consistency checks, not attestations.

* [Apache Iceberg format spec](https://github.com/apache/iceberg/blob/ce49f98410bb7d39ea7462c041a5a57b4f55cca7/format/spec.md) sections Optimistic Concurrency and Commit Conflict Resolution and Retry distinguish metadata pointer replacement, live file validation and conditionally reusable prepared manifests. D058 shares the durable marker rename and validates prepared roles against live observers, but tests only its physical proof boundary.
* [Delta concurrency control](https://github.com/delta-io/delta/blob/26603ff3725eb2b948487ba5ce5f8668e8fa8a51/docs/src/content/docs/concurrency-control.mdx) Optimistic concurrency control and Write conflicts validate after staging and use intersecting file sets. D058 likewise does not infer independence from distinct filenames; same-volume roles and revocation invalidate the other prepared role.
* [RocksDB atomic update batch](https://github.com/meta/rocksdb/blob/c2439b69ec3446b6f052bc72ffc0c002c1ed7949/include/rocksdb/write_batch.h#L10-L18) describes one atomic batch update. D058's shared selection is one local marker page and one grant, not an atomic cross-volume write batch or a power-cut guarantee; separate selections remain two ordered cuts.
