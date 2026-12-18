# Who checks the live holder?

[D054](column-order.md) resolved both generated histories with a
supplied ordered volume history, checking every live holder before and
after every request. D055 keeps the same committed decisions, files,
exact directories and paid key-table control. It changes **who
excludes a writer**: one exclusive local custodian withdraws readers
before touching a managed file, and a local alarm watches for
unexpected changes. A grant is a process-local live view, not authority
over a record.

[Decision](../architecture.md#d055--fence-the-reader-before-changing-a-volume) ·
[Measurements](../verification.md#fenced-volume-reads--2026-12-18)

## Reproduce

Start with the [D054 trial](column-order.md#reproduce) and all earlier
reports, pins and executables. Reuse the files. Do not rerun the
workload or substitute a new producer. This generated trial needs a
fresh local XFS directory outside the input tree, the original Linux
direct-read and block-accounting prerequisites, and space for the
copies and fault exercise. The runner reads the original trial and
writes only in the fresh output directory.

The following commands work in Nushell and Bash. Replace placeholders
with retained paths and pins. `COLUMN_SHA256` is the printed pin from
`column-order`; `FENCE_SHA256` is printed by the third command.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example fence-faults
target/release/qoredb-reference fence-order COLUMN_DIR COLUMN_SHA256 ./fenced
target/release/qoredb-goals verify-fence --bin target/release/qoredb-reference --work ./fenced --sha256 FENCE_SHA256 --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/fence-faults.rs),
prefix the complete `verify-fence` command above, including the checker
path, with `target/release/examples/fence-faults`. It copies the trial
into a disposable directory, checks refusals for altered bytes and
files, and requires the restored clean receipt byte for byte.

## Paired trial and sampling

Two histories are reused without new transactions: **sparse** and
**scattered**. Each is opened four ways: adaptive off/on crossed with
missing-role masks `[0,0]` and `[3,12]` (16 or 12 watches). Each open
runs six sweeps: Latest, Effective and Migration at 512 B and 4 KiB.
That gives **48 pairs** of 12,289 cuts per arm. Alternate which arm
runs first, reversing the order on the second history. Both receive
the same files and requests. Answers and role charges must match.

Each arm therefore makes **589,872 selections** and requests
**1,903,352,832 bytes**. The walk performs **11,797,440 holder checks**
(twice per request for 12 healthy or eight surviving holders); the owner records
**1,179,744 bracket observations** (two per request, including misses).
Mean per-request time across the 48 pairs was **89.712 µs → 59.252 µs**,
with a mean pairwise difference of 30.460 µs. Other observed timings were
132/178 ms preparation, 374–444 ms opening checks, 10.8–11.6 ms renewal
and 364–440 ms fresh restart. These are single-host observations
on two generated histories, not attested service levels, a representative
production distribution or a throughput guarantee.

## Local owner, XFS and safety

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence.rs)
and [alarm](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/alarm.rs)
assume **exclusive management** of private immutable files. No
outstanding writable handles or mappings are allowed; read-only modes
alone do not establish this. The managed bind checks that the absolute
path is canonical and on XFS, that directories are not group- or
world-writable, and that selected files are regular, single-link and
have no write bits. The runner sets `0700` directories and `0400`
files. The
[copy step](../../crates/reference/src/sector_order/volume/fence.rs)
clones with `FICLONE` where possible, syncs packs and key tables before
roots, checks aliases and reads copies back; byte savings from clones
are not assumed. Both archived histories cloned all 22 files each (44
total). Separate files on one device are not independent failure
domains.

A **grant** is an `Arc` identity created at bind time; a receipt never
reloads one. A request takes the shared lock, checks the grant and
aggregate alarm before and after resolution (including misses), and
counts two observations. An alarm failure or a `Corrupt`/`Unavailable`
answer marks the view broken; paused, broken and mismatched grants are
refused. The alarm watches the volume directories and selected files
with inotify. It checks the root's device, inode, mode and ctime and
polls a single epoll descriptor without draining queues. Any readable event,
missing observation, lost watch, overflow or changed root invalidates
the view. An empty queue alone proves neither ownership nor permission.
Notifications cannot protect against unmediated writes.

Exclusive management is a precondition, not a result of binding. A managed
writer takes the write lock, drains readers, pauses service and rotates
the generation in `withdraw` **before** touching a volume. A switch is
bound to one owner generation. `renew` re-arms only the withdrawn volume
and revalidates its entire root digest, table, selected packs and
alignment before issuing a fresh grant; failure retires the owner.
`rotate` revokes without changing bytes; `retire` drops the binding.
Restart is full reacquisition; no receipt revives a grant. A stale
switch cannot re-enter a later owner, and a writable admission is
refused. The trial simulates signal loss and interruption by retiring
the owner; unit tests also remove a watch. Neither is a power-cut test.
The original D054 reader and its stronger
per-file checks remain in place as the control.

The runner exercises 12 faults on each history: Overwrite, Unlink,
Permission, Swap, Move and Alias are refused; WatchLoss becomes
Unavailable; Interrupted retires the paused owner and refuses renewal;
BadRenewal is Corrupt; Sibling change is Stale; Renew revalidates the
whole volume (18,354,340 / 18,419,876 B) before a fresh grant; Revoke
rotates. Every stale grant and failed renewal is refused, and a fresh
bind restores the witness answer. The
[independent checker](../../crates/goals/src/order_check/sector/volume/fence.rs)
also rejects **33** altered-evidence or file controls (including a
writable file, symlink alias and modified nonwinning pack) and accepts
the unchanged receipt again.

Observed host limits were 524,288 watches, instances and open files,
and a 16,384-event queue. They are observations, not attested capacity;
queue sizing assumes at most one coalesced pending event per watched
path per instance. No kernel memory limit or distributed invalidation
is proven.

## Receipt chain and independent checks

The runner binary SHA-256 is
`3e4e9fe17ea4c8ce1c20beafd00e1472d67a21fcec6e4d65a9b70a731c13bbc3`;
the archived report SHA-256 is
`69d343af9e695d51aef3db1cc18258e2dfe3ce44979e0296f124a596deae20d7`;
the checker binary SHA-256 is
`1b0aca17b8008ec41c176616e1d394ffc8a3864d266fd81a60fa898c5b9733e1`;
the receipt SHA-256 is
`517d21d394d6e2f5322ce5847aae320c7e35ad6c0c3ef5615a9e92aa41a64106`.
The report is `qoredb-reference/fence-order/v1`, profile
`generated-local`, qualification `none`, binding the D054 column report
pin `270f8b36e9d059c38ce0f0939a4ee6cadd4560fbb8cd7aa2002abb89766bd93a`.
`verify-fence` pins the supplied runner and column report, replays the
D054 chain, inventories all 44 volume files, requires read-only regular
single-link holders, reconstructs both irregular histories and their
canonical halves without invoking the producer, and checks all
48 sweeps, answers, route/role charges, counters, observation counts
and 24 incidents. It also recomputes the conditional price. A separate
local repricing record passes all 40 rows × 12 sizes with base and
boundary checks true and zero errors, with coverage totals matching the
counts above.

## Alternatives and distinctions

* [Gray and Cheriton, *Leases*, §§2,5](https://web.eecs.umich.edu/~mosharaf/Readings/Leases.pdf)
  bound a lease by clock-expiring rights and distributed invalidation.
  D055 has no timeout lease, clock assumption, replicated grant service
  or remote revocation protocol; its grant is a local process capability
  withdrawn synchronously by the one owner.
* [Burrows, *Chubby*, §§2.4,2.7–2.9](https://www.usenix.org/legacy/events/osdi06/tech/full_papers/burrows/burrows.pdf)
  uses session keepalives, master leases and sequencers in a replicated
  lock service. D055 has none of those: renewal is a full-volume
  revalidation, loss retires the owner, and no remote protection or
  independent failure domain is credited.
* [inotify(7)](https://man7.org/linux/man-pages/man7/inotify.7.html)
  documents coalesced, queue-based notifications and watch loss or
  overflow. D055 treats any readiness as invalidation rather than proof
  of quiet; notification alone cannot grant authority or an empty
  answer.

## Conditional charges, falsifier and decision

The [price screen](../../crates/goals/src/order_check/mount/price/volume/fence.rs)
uses the verified D054 receipt's adaptive Effective 512 B path, its six
traffic screens and joint clock, with the exact inherited allowance and
**no audit credit**. It reports the old pre/post walk for comparison and
reports alternative charges separately: an optimistic **64 B per site
per request** pull (6.647 GB/s at 128 sites, alone above the margin;
not credited into the fit), and **128 B per site per ownership change**
push. Sum three separately rounded rates: `ceil(100,000,000/(4×4608×472))`
new volumes/s, `ceil(volumes×11/(10000×86400))` changes/s for churn,
and `ceil(restore_bps/3,637,248)` pack-equivalents/s for restoration.
Keep seven-day replacement and the urgent 450 GB in 900 s minimum.
For 2 PB at 24–128 sites this gives 12 + 3 + 138 = 153 changes/s.
At smaller placements the weekly demand is higher.

Use the guarded reload cost `R` from D054: five packs, one rounded
root and one key file, at 4,160 B per 4,096 B page. This is
18,711,680 B scattered or 18,645,120 B sparse, not the raw file size.
Reserve `ceil(size × R/900)` B/s for one full group recheck on top
of push and urgent restoration. Test each alternative separately:

* A second scan of new bytes adds `growth × R`, or 224.54 MB/s
  scattered, already above the original 128-site margin of
  117,655,227 B/s (about 145 B/request).
* Rechecking a group on every change adds `changes/s × size × R`.
* Using the entire post-push margin instead to reacquire all volumes
  costs `volumes × R`. At 2 PB and 128 sites that takes at least
  430.5 days scattered or 379.8 days sparse.

Grouping is only a sensitivity over 12 sizes (1,
then 8–8192 by powers of two): `groups = ceil(volumes/size)`, with
5 pack roles on separate sites and 3 key/root roles co-located, so
`watches = ceil(16·groups/n)`, `instances = ceil(5·groups/n)` and
`files = ceil(13·groups/n)+1`; queue demand is `ceil(watches/instances)`.
Memory keeps D054's wide map unchanged and adds 32 B per
volume renewal identity plus 1 KiB per watch and 4 KiB per instance
across the fleet, with no shrink or allocator/kernel claim. The
traffic bound and restart time are alternative uses of the post-push
allowance; extra rechecks per million seconds reserve the first group check.

Of 480 conditional cases, **63 fit traffic, memory and observed
limits**, all at 2 PB (32 sparse, 31 scattered). None fit at 10 PB. No
case survived the second-growth check, the per-change whole-group
recheck, or the unchanged joint device clock. For scattered at 2 PB
and 128 sites, a 64-volume group fits the conditional limits (447,060
watches, 139,707 instances, 363,237 files per site; 1.434 TB across
the fleet against 2.048 TB). It still fails all three stronger tests.

**Decision:** retain the local fence and full-volume renewal as
controls. Stop if a nonwinning change can silently authorise absence
or any stale grant can answer. Reject a second acquisition pass on
new cold bytes: the writer cannot afford it even with ideal group
choice. Test whether the existing paid readback can establish and
maintain the binding. The trial establishes no remote protection,
independent placement, clock bound or power safety.
