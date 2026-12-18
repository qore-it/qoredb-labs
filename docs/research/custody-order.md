# Can the verified replacement keep custody?

[D055](fence-order.md) paid to revalidate a changed volume from its immutable files.
D056 keeps the decisions, directories and paid key-table control. Both arms verify
three donors, rebuild one pack and stage it while the old grant still works. Drain
readers before replacing the file, then verify it through the descriptor that will
serve reads. **Full** also checks the key table and any surviving non-donor pack.
**Live** keeps their verified bindings under continuous observation. Neither a
grant nor a readback is authority over a record or a durable proof.

[Decision](../architecture.md#d056--transfer-the-verified-replacement) ·
[Measurements](../verification.md#live-repair-custody--2026-12-18)

## Reproduce

Start with the [D055 fence trial](fence-order.md#reproduce) and earlier reports, pins and
executables; reuse the files, do not rerun the workload or substitute a producer. This
trial needs a fresh local XFS directory outside the input tree, the original Linux
direct-read and block-accounting prerequisites, and space for copies and fault exercise.
The runner reads the D055 trial and writes only in the fresh output directory. The commands
below work in Nushell and Bash; replace placeholders with retained paths and pins.
`FENCE_SHA256` is the D055 fence report pin; `CUSTODY_SHA256` is printed by the third command.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example custody-faults
target/release/qoredb-reference custody-order FENCE_DIR FENCE_SHA256 ./custody
target/release/qoredb-goals verify-custody --bin target/release/qoredb-reference --work ./custody --sha256 CUSTODY_SHA256 --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/custody-faults.rs), prefix the
complete `verify-custody` command above, including the checker path, with
`target/release/examples/custody-faults`. It copies the trial into a disposable directory,
checks refusals for altered evidence and files, and requires the restored clean receipt byte
for byte.

## Paired repairs and sampling

Both D055 histories are reused without new transactions: **sparse** and **scattered**. Each
runs roles 0–4 once under each policy, alternating arm order (five Live, five Full per
history). Roles 0 and 4 replace an existing file without changing the mask; role 1 rejoins
the missing role from `[2,0]`; roles 2 and 3 rejoin from `[3,12]` to `[3,8]` or `[3,4]`,
leaving another role still missing. Rebuild selects **three real donor files** from that
volume, authenticates each against the ordered root layout, derives the target page-wise
with `repair_page`, and authenticates it. Odd roles use paid key lookups; even roles
use the adaptive directory. Staging is private outside the watched tree,
`0400`, synchronised; publication renames with directory syncs. The checker independently
reconstructs both retired and selected layouts from the source history and requires
`staged == verified == installed`, a distinct old identity or absence, and the exact rebuilt
digest, never trusting a staged digest.

Each of the 20 transfers runs three 512 B sweeps (Latest, Effective and Migration):
**737,340 post-repair selections**, **368,670 per arm**. Answers, route and role charges,
earlier probes, winners and links match the D054 reconstruction; both histories restart to
the same witness. Observed single-host ranges were 48.0–71.1 ms rebuild, 4.0–5.5 ms stage,
1.8–2.8 ms rename, 12.45–38.86 ms readback, 15–302 µs install, 15.18–41.49 ms pause and
372.5–430.8 ms restart: one local run, not attested service levels, a production
distribution or a throughput guarantee.

## Custody, observations and failure phases

The owner inherits D055's exclusive-management assumptions: private immutable XFS files,
canonical absolute path, non-group/world-writable directories, regular single-link files
without write bits, `0700` directories and `0400` files, and no outstanding writable handles
or mappings. Copies use `FICLONE` where possible, sync packs and key tables before roots,
check aliases and read back; 22 files per history (44 total). Separate files on one device
are not independent failure domains; clone savings are not assumed.

`rebuild` reads only live donors and the checked root, never the old target.
`isolate` adds a watch over the retained files, rotates the generation, pauses
service and only then allows publication. The retained watch and re-armed selected-mask
alarm overlap on unchanged holders and cover them on both sides of readback; every pack
surviving holder keeps its stamp. Both paths require the same selected root and
key copy throughout. A replacement that changes that copy needs a different
acquisition, and neither it nor a power cut, grouped file, growth or distributed handoff was
exercised.

**No grant is issued during the pause.** The old grant is dead after `isolate`, concurrent
readers are refused, and `install` issues the fresh grant only after alarm, replacement,
pack-list and alignment checks. A staged file alone is not a grant, no receipt revives one,
and restart needs full reacquisition. Transfers record observations before, paused, stale,
current, expired and restored; incidents record whether the fault was before or after
readback, the concurrent refusal, the later refusal and the restored witness. Each history
exercises 12 faults: revoked rotation, donor/spare/key/root mutation before readback
(Stale), bad staged pack (Corrupt), replacement, alias, overwrite, unlink and sibling
mutation after readback (Stale), and owner retirement (Unavailable). Concurrent readers are
refused throughout, old grants remain refused after restart, fresh binds restore the
witness, and the checker verifies counters, timing bounds and the reported identity
chain. From reconstruction through installation, a residual as large as a key table
or pack beyond the direct reads invalidates the no-repeat evidence.

## Receipt chain and independent checks

The runner binary SHA-256 is `6ed6c915b0e745ec94c3b71fd63ecb55cfcbb49cab0843636504349bf37616ec`;
the archived report SHA-256 is `689470db80a6a81fe20b6d04e39a0f62ce6f32b19f45b55bfd375c114a11c306`;
the checker binary SHA-256 is `84f181a208fbc1a67368f32efe3435ba0e73415968e4073019b9cd1543d27eed`;
the receipt SHA-256 is `248493d9fecd9c269fdbddfd64b5bbd643cbfeaf402c53a228396e11cbcc39dd`.
The report is `qoredb-reference/custody-order/v1`, profile `generated-local`, qualification
`none`, binding D055 fence report pin
`69d343af9e695d51aef3db1cc18258e2dfe3ce44979e0296f124a596deae20d7`, which binds D054
column report pin `270f8b36e9d059c38ce0f0939a4ee6cadd4560fbb8cd7aa2002abb89766bd93a`.

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/custody.rs),
[runner](../../crates/reference/src/sector_order/volume/custody.rs) and
[checker](../../crates/goals/src/order_check/sector/volume/custody.rs) implement the trial.
`verify-custody` pins the supplied runner and fence report, replays D055 through D054
and its predecessors,
inventories all 44 volume files, requires read-only regular single-link holders,
reconstructs both irregular histories and canonical halves without the producer, and checks
all 20 transfers, **24 incidents**, three sweeps per transfer, answers, charges, identities,
counters and timings.

The [negative controls](../../crates/goals/examples/custody-faults.rs) reject all **40**
controls for their expected reasons: 37 report/evidence alterations plus a writable fence
file, a symlinked root alias and a modified nonwinning pack. Restoring files reproduces the
clean receipt byte for byte. A separate local repricing record checks all 40 rows × 12 sizes
(480 cases) with base and boundary checks true and zero invalid entries.

## Conditional charges, result and limits

The [price screen](../../crates/goals/src/order_check/mount/price/volume/custody.rs) is
conditional, not a replay of measured timings. Both arms already pay the same three verified
donor reads and one target readback, so neither is credited twice and no audit credit is
granted. With `P = 3,637,248` pack bytes, Live adds `4*(P/4096)*64` B guard sensitivity,
`2*4160` B for the root and `2*4160` B for a hypothetical selection journal per event.
Full adds that Live charge plus guarded key
bytes and the aggregate ceiling of guarding surviving non-donor packs, `(n-5)/(n-1)` of pack
bytes per event under balanced support, with one spare except when the second withheld site
is among the other four roles. Both inherit D055 push, wide map, 900 s recovery and six
screens; the ledger adds 16 watches, 2 instances, 6 descriptors and 32 MiB per site and
requires `queue >= max(8, ceil(watches/instances))`.

Rates are conditional sensitivities, not an actual workload: low is
`floor((restore_io_bps - restore_bps) * 5 * ceil(100000000 * P / 8699904) /
(cold_archive_bps * P))`, a proportional cold-readback share; high is `ceil(restore_bps / P)`,
a conservative all-repair share. At 2 PB and 24–128 sites these are about 105–106 and 138
repairs/s. The ledger also prices a private copy (2 guarded packs), reopening and checking
(1 pack), a failed handoff (5 guarded packs, 4 guarded pages, `128*n` push bytes), and a
hypothetical Full switch only for role zero or role one with zero withheld. For `n` sites
and `r` repairs/s the latter adds `ceil(r*(n*K+(n-5)*G)/(5*(n-1)))` to Live, with
guarded key and pack sizes `K,G`. Rereading a group for one dispersed repair adds
`(size-1)*G` per event. Neither fallback is implemented. Missing or
overdrawn margins grant no credit, and no readback or grant credit survives owner loss.

Of 480 cases, **63** fit the inherited screens plus added headroom, all at 2 PB. **Live fits
60 at low rates and 56 at high; Full fits none** under either rate. The hypothetical switch
fits 19 at low and none at high; no case fits the joint device clock or grouped reread. At
128 sites the Live high charge is 33,667,584 B/s; Full adds guarded keys and the
surviving-pack ceiling and fails everywhere. This is conditional local evidence, not an
architecture qualification.

## Related system evidence

* [renameat2(2) DESCRIPTION](https://man7.org/linux/man-pages/man2/renameat2.2.html) defines
  atomic pathname replacement, not content synchronisation or durability. The runner syncs
  the staged file and directories before treating the installed path as a candidate.
* [open(2) DESCRIPTION](https://man7.org/linux/man-pages/man2/open.2.html) notes an open file
  description can outlive a pathname. D056 reads the installed replacement through its
  attached descriptor, but neither an open description nor an inode identity proves content
  or durability.
* [Ceph PG troubleshooting](https://docs.ceph.com/en/latest/rados/troubleshooting/troubleshooting-pg/)
  sections **PGs Inconsistent** and **How PG Repair Works** distinguish a cleared
  inconsistent flag from complete recovery: clearing the flag need not mean recovery is
  complete. D056 grants no audit credit and treats a passed readback as scoped local
  evidence, not repair of every unobserved holder.
