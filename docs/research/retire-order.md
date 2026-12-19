# Can publication release the selector without losing retirement ownership?

[D058](pair-order.md) shared one selection for two ready repairs but settled
retirement before returning, keeping the selector occupied through cleanup.
D059 uses the same shared publication in both arms and compares inline cleanup
with handing off ownership of the displaced files to a bounded queue after
the new grant is served.

[Decision](../architecture.md#d059--retain-the-slot-claim-through-cleanup) · [Measurements](../verification.md#bounded-retirement--2026-12-19)

## Reproduce

Start with the [D058 pair trial](pair-order.md#reproduce), earlier reports,
pins and executables. The D058 pair input is complete and **not republished**:
`retire-order` reads its retained report, marker and slots, copies slots into a
fresh local XFS directory outside the input tree, and writes only fresh output.
It needs the Linux direct-read and block-accounting prerequisites and space for
copies and faults. Commands work in Nushell and Bash; replace placeholders with
retained paths and pins. `PAIR_SHA256` is the D058 pair report pin;
`RETIRE_SHA256` is printed by `retire-order`; `SCAN_SHA256` is the scan pin.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example retire-faults
target/release/qoredb-reference retire-order PAIR_DIR PAIR_SHA256 ./retire
target/release/qoredb-goals verify-retire --bin target/release/qoredb-reference --work ./retire --sha256 RETIRE_SHA256 --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence::overlap
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/retire-faults.rs),
prefix the complete `verify-retire` command above, including the checker path,
with `target/release/examples/retire-faults`. It clones the trial into a
disposable directory, checks **84 refusals** for altered evidence, immutable
files, orphan slots and pins, and requires the restored clean receipt byte for byte.

## Two matched schedules and observations

`retire-order` checks the retained D058 separate arm's marker, then copies slots into
fresh starting selections for sparse and scattered histories. Each history runs
both schedules on the same pair targets, three authenticated donors per target,
parallel preparation and D058 shared selection: `A+B`, `C+A`, `B+C` over
`A=[(0,0),(1,3)]`, `B=[(0,1),(1,2)]`, `C=[(0,4),(1,0)]`. Three windows of two
selections give **12 matched pair selections per schedule** and 24 total. The
control differs in where `reap` runs: before selector release in **inline**,
or on a scoped worker after release in **queued**. Both capture the same
two old roles, retain handles and observers, and issue a fresh grant before
cleanup. All 88 initial copies used XFS reflinks, not independent media.

After each window run Latest, Effective and Migration at 512 B over
12,289 cuts: 36 sweeps, **442,404 queries**. The checker rebuilds
both histories and inventories 92 read-only, single-link files
with empty inactive banks, requiring selector read/write bytes `[8192,4096]`,
zero logical payload reads/writes during cleanup, exact worker donors and
bytes, paired worker overlap and each retired count. Unlink, directory sync,
file close and metadata service are not free.

On scattered history, selector occupancy peaked at 17.832 ms inline
and 7.033 ms queued. The latter held its claim for up to 22.232 ms
from selector entry through settlement. No unforced window published
while cleanup held (`published_while_retiring` false in all 12). Queued overlap
was with next preparation only (11.3–14.75 ms); inline was zero.

## Trust, bounded queue and earned charge

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire.rs)
opens only the exact expected selection. It permits up to **two pair
entries**, including running jobs. `reserve` requires currently selected
roles on distinct volumes, no outstanding preparation or restart debt,
no failed or revoked job and no target overlap. `publish` pins the old
directories and files before the D058 cut and enqueues a ticket with
retained handles before releasing the pair reservation. A worker takes
the payload, not the credit. Failure blocks further reservations.

A [`Claim`](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire/claim.rs)
pins the directory inode, pack identity and every file's stamp (one pack, or
pack/keys/root). Each unlink rechecks epoch, binding, live selection and slot
inactivity, validates directory and stamp, then calls `unlinkat` on the held
directory descriptor by name. Filename, elapsed time or ticket alone is never
authority. An unrelated cut can leave a claim valid, but `revoke` rotates
the grant and the cleanup epoch. Reclaiming a currently selected bank is
forbidden. A ticket is neither a grant nor recovery authority.

Ticket pack identities, file count, bytes and depth are checked against actual
work: `Released` marks the drop of serving handles and observers before the
first unlink. The separate identity pins stay live through directory sync.
Check exact `Unlinked` counts and `retired == removed == charge.files`.
Old-ticket replay is `Stale` even after the slot name is reused.
After dropping the owner, the runner reopens from the trusted marker
and full acquisition: old grant `Stale`, fresh grant answers, `recover` returns
zero once drained. Fault recovery requires the exact selection pin (wrong pin
refused), refuses old tickets and blocks reservations while recovery debt
exists. It collects 0, 3, 4, 9 or 10 **files** across at most four inactive
slots. A second recovery returns zero.

## Faults separate from timing

After timing, twelve fault kinds run on each queued copy (**24
cases** total). The inline copies do not run these challenges:

- `Held`/`AfterOne` stall cleanup at `Claimed` or after first unlink, admit
  disjoint `B`, refuse conflicting reuse and third pair by capacity, and require
  out-of-order completion.
- `Replay` reuses a cleaned slot name twice requiring old-ticket refusal;
  `Revoke` rotates the grant and refuses further admission.
- `Swap`/`Alias` replace or hard-link a file requiring `Corrupt` refusal;
  `Partial`/`PartialAfter` interrupt cleanup before/after second publication.
- `Draining`, `Published`, `Serving`, `Marker` interrupt at each boundary or
  corrupt staged `NEXT`, requiring the exact marker, refused guessed selection
  and restored service.

Pins, identities, hooks, markers, timings and counters are consistency checks,
not attestations; this local XFS run is not a power-loss test or production
sustained-throughput claim. The [negative
controls](../../crates/goals/examples/retire-faults.rs) show 84 rejections.

## Conditional capacity and price bounds

The [price screen](../../crates/goals/src/order_check/mount/price/volume/retire.rs)
evaluates 40 D058 rows × 12 group sizes × two repair rates × two schedules:
**1,920 prices**, checked independently. Let `B = 800,000,000 ns/s`,
`q` useful repairs/s and `g` volumes per group. Each mode takes
independent worst observations of cut, selector,
cleanup, occupied, foreground and total, requiring `cut <= selector <=
foreground <= total`, `selector <= occupied <= total`, `cleanup <= occupied`.

* Keep D058 shared traffic and its selector saving. Add
  `q × 2 × 4160` B/s for two guarded metadata pages per repaired
  role. A conflict costs D058 `full_retry + 2×4160 + 3×4160` bytes.
  One conflict per two useful repairs adds `ceil(q × retry / 2)` B/s.
  Residual bandwidth permits `floor(free_after × 10^6 / (q × retry))`
  retries per million useful repairs.
* Require `q × cut <= B`, `q × selector <= 2B`, workers
  `ceil(q × cleanup / 2B) <= 2`, claims `ceil(q × occupied / 2B) <= 2`.
  One stalled credit requires claims `<= 1`; remaining stall is
  `floor((4B − q × occupied) / q)` ns when two fit. Prebooking requires
  `ceil(q × total / 2B) <= 2`; one preparer requires `q × foreground <= 2B`.
* Take the maximum of inherited lanes, `ceil(q × foreground / 2B)`
  and the lanes needed for whole groups in 900 s and 604,800 s as
  in D058. Each additional lane costs 32 watches, four instances,
  12 descriptors and 64 MiB per site. Add two claims at 32 watches,
  four instances, 16 descriptors and 256 KiB **each per site**.
  Charge memory across all sites. Keep the original limits and
  require `max(ceil(watches/instances),16)` queue entries. Reserve
  `2(lanes+2)g(pack+key+8192)` bytes of target scratch. Check the
  first useful group density meeting traffic and both deadlines
  against its failing neighbour.

Only 53 of 1,920 mode/rate cells pass `schedule_fit` (44 low, 9
high; all queued at 2 PB, none inline). This **assumes a credit is
booked at selection**, not before preparation as in the trial.
None passes the prebooked, single-preparer, one-stalled-credit,
dispersed-group or joint-device screens. At scattered 2 PB,
128 sites, `g=64`, 138/s, queued selector is 7.033 ms under 11.594 ms and
occupied 22.232 ms under 23.188 ms, with two workers and two credits (0.956 ms
of slack), but prebooking needs 12 credits. The implementation has
one pair preparer, not the 11 modeled lanes. The inline selector
also exceeds its limit at 17.832 ms.

SHA-256: runner `bd354c2f0e30454ace41b3140759aa131c39428e61c378b107a2ae8bba0ef637`,
report `46308f7d5805d373f021beb06f8aa24f49af1b442e34e60365c7a6ff4aa339bc`,
checker `f4398d5bad10a1b3c841fa4cfa309813106a4b152efb4552be3319c35515a167`, receipt `619988a67eaf97d8473162cd604e70377d28f38f7b4a48edc98702e5a98d9818`.
The `qoredb-reference/retire-order/v1` report is `generated-local`,
qualification `none`, and binds D058 report
`021824d7a6217d527e945a7717545cae54a28924e59aa84e824cff29e66135e9`.
`verify-retire` checks the D058 chain before replaying D059.

## Scope and related system evidence

This local XFS study uses two generated histories, one pair preparer, two
retirement claims and one exclusive local owner. It does not establish
distributed ownership, correlated loss, power-cut recovery or sustained rate.

* Linux [`unlink(2)`](https://github.com/mkerrisk/man-pages/blob/master/man2/unlink.2)
  removes by name with no expected inode generation. D059 pins directory
  descriptor, file stamps and live selection behind one local owner; these are
  user-space checks, not atomic unlink-by-handle.
* [LevelDB garbage collection](https://github.com/google/leveldb/blob/main/doc/impl.md#garbage-collection-of-files)
  and [`RemoveObsoleteFiles`](https://github.com/google/leveldb/blob/main/db/db_impl.cc)
  exclude live versions and pending outputs. D059 keeps a bounded queue of
  displaced claims and refuses reuse while debt exists, independent of time.
* [Apache Iceberg delete-orphan-files](https://github.com/apache/iceberg/blob/main/docs/docs/maintenance.md#delete-orphan-files)
  warns that age shorter than in-progress writes can delete live input. D059
  uses no age heuristic: permission comes only from active selection, exact
  captured identity and per-unlink authorization.
