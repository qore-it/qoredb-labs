# Can a returning reader use someone else's verified prefix?

**A live owner can provide the bytes. A root alone cannot.** This
offline experiment takes the exact [D048 indexed log](file-order.md)
and stores its pages on three to six holders. A returning reader loads
one authenticated root, not all embedded record directories. A
restarted holder has to verify its pack again. The experiment grants
no votes and changes no live database layout.

## Reproduce

Start from a checked [file trial](file-order.md#reproduce) and the
wave evidence it used. Preserve both original executables. The
following commands work in Nushell and Bash. Substitute the prior
paths and pins, and use a fresh destination on local storage.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example mount-faults
target/release/qoredb-reference mount-order FILE_DIR FILE_SHA256 WAVE_DIR ./mount-order
```

Keep the printed `MOUNT_SHA256` separately. `verify-mount` consumes
the evidence and checks the three binary identities. It neither runs
the binaries nor repeats the device benchmark. The fault example runs
the verifier on temporary copies of the mount evidence.

```sh
target/release/qoredb-goals verify-mount --bin target/release/qoredb-reference --work ./mount-order --sha256 MOUNT_SHA256 --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
target/release/examples/mount-faults target/release/qoredb-goals target/release/qoredb-reference ./mount-order MOUNT_SHA256 FILE_DIR FILE_REFERENCE WAVE_DIR WAVE_REFERENCE
cargo test --locked -p qoredb --features quorum,domain-trial --lib quorum::indexed::mount
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::mount
```

One engine test aborts a disposable child holding live verification
handles. The parent then damages an earlier page, checks refusal with
only one remaining usable holder and requires fresh verification after
restoration. This is a process crash, not a device power-loss test.

## What changed the comparison

* [Crosby and Wallach, §§2–3](https://www.usenix.org/event/sec09/tech/full_papers/crosby.pdf)
  distinguish verifiable history from replication. Give the local
  and shared logs the same external commitment. Check whether the
  backing data still exists separately.
* [CernVM-FS, §§6.1 and 6.5](https://cvmrepo.web.cern.ch/cvmrepo/extras/cvmfstech-2.0-7.pdf)
  motivates lazy resolution under a trusted catalog. A missing
  object is not a negative query result. Include catalog traffic
  and a separate loss of the fastest source.
* [Gan et al., MSST 2026, §§II–IV](https://www.msstconference.org/2026/papers/MSST26_paper_53.pdf)
  separate a verified read from authorization to install a repair.
  Test old epoch handles even when the encoded data bytes are
  identical. A valid decoded page does not publish a repaired pack.
* [Hall-Andersen, Simkin and Wagner, Definition 1](https://doi.org/10.62056/a09qudhdj)
  require a defined extraction condition for sampled availability.
  This trial makes **no** sampling inference. It pays for full
  verification by cooperating owners and checks the pages read.

## One selected archive

The input profile is deliberately narrow: at most three windows,
one branch and policy, no overwrites. Rebuild the D048 selection from
its source exchanges and verify the original donor. Make one archive
per shape and layout. `k=1` is three full copies; `k=2,3,4` use `k`
systematic data pages and two parity pages per stripe. Each role stores
its consecutive pages together. Zero-fill unused lanes in the last
stripe. Reuse the domain-trial codec; the checker regenerates parity
independently. The ordinary four-group store is unchanged.

The [4 KiB root](../../crates/engine/src/quorum/indexed/mount/root.rs)
binds the selected generation, logical tip, file length, complete file
digest, role digests, original page digests and interleaved stripe
digests. It also contains the exact transcript spans, request IDs,
hashes, verdicts and committed key/time routes in ordinal order. Write
and sync all roles, then publish three root copies on roles 0–2. A
trusted selection supplied separately binds that root. This is not a
method for finding the latest head by surveying a directory.

For every subset of holders, start anew. If a root survives, read
one copy and verify all supplied packs in full. Keep live file handles
bound to device, inode, length, link count, change time, modification
time, role and selection. The reader needs at least `k` distinct
current holders. Two separate reader bindings each reload one surviving
root. Check holder identity before use, even on an absence. A direct
hit checks the full original page; a degraded hit reads a complete
basis, verifies the decoded stripe and checks the selected page.
Verify the selected transcript before using it. Misses require no
body pages after mounting.

Compare the same prefix feeds, 98 keys at three selectors on every
cut, exact retries and altered-input refusals as D048. End with a
complete read and digest check. Count every page read per role,
including repeated accesses. No cache credit. The [independent
checker](../../crates/goals/src/order_check/mount.rs) rebuilds the
expected physical bytes from scalar history, not from the tested
root. It checks successful and refused masks, timing bounds and
the exact read charges.

The voter restart and the storage restart are different events.
At the latter, old file descriptors or serialized IDs cannot replace
the full check. The model trusts exclusive management of immutable
files, metadata and a pinned selection. It does not protect against
a hostile kernel, prove future availability or assert physical
independence on one filesystem. It is not permission to bypass
current policy, erasure or a read barrier.

## What has to stay live?

Carry two separate accounting boundaries into a scale calculation.

1. **Reader restart.** A holder has already paid to read and check
   its whole pack. Its live handle and the pinned selection still
   exist. A reader of this particular archive reads one 4 KiB root
   and checks the holder bindings. It need not read the D048
   directories to find the key or retry. A lookup of the archive
   itself in a larger history is extra.
2. **Owner restart.** No live holder evidence survives. Before using
   an archive a fresh basis needs one root and at least `k` complete
   packs, including stripe padding. The experiment bills every
   supplied holder even if a smaller subset would suffice. A full
   pass is not necessary before each point, but a system claiming
   availability of *all* such archives needs a reason to trust the
   holdings not checked on demand.

The [restart sensitivity](../../crates/goals/src/order_check/mount/restart.rs)
keeps D048 density throughout one 2 or 10 PB domain. Let `N` be
the ceiling of logical bytes divided by one archive's useful bytes
and `P` its D048 length in pages. Even if one full pass uses the
entire 4 GB/s per PB usable pool, checking a basis for every archive
costs `N × 4096 × (1 + k × ceil(P/k))` bytes. This is not a
requirement to do that at voter startup.

Alternatively keep a working set of checked handles. Optimistically
allow only 56 B for device, inode, length and four timestamp fields,
plus the 32 B root digest, per pack. Give these handles all 2.048 TB
of map memory. Ignore paths, kernel structures, outstanding readers,
additional copies, failover and churn. A uniform independent hit can
find at most `floor(2.048 TB / (88k))` warm archives. Charge one full
basis on each cold acquisition, plus the measured direct page count
on each hit. Even the root and outer route are free in this separate
sensitivity. This is a cost of **per-archive** custody. An owner
that verifies a larger immutable unit has a different failure and
renewal bill, not free verification.

## Failure map and route depth

Distribute complete role permutations uniformly over distinct sites.
Root copies occupy the first three roles. For a fixed archive, losing
any two roles still leaves at least one root and `k` roles. To avoid
enumerating an enormous address space at scale, count the supports
of size `k+2` in `n` slots. If `d` slots are down, the number that
lose data is

```
sum over j = 3..k+2 of choose(d, j) × choose(n-d, k+2-j)
```

The [grouping check](../../crates/goals/src/order_check/mount/topology.rs)
also maps slot `i` to site `i mod 4` and loses every pair of sites.
The same assignment can have many gaps under that map. These are
counts of supports for a given loss, not probabilities of failure.
No cold role is an additional voter. Withholding the second cold
source does not assume the loss of two hot voters.

The planning ledger prices a separate 64-way outer tree. For the
Open profile at 2 PB, 44,138,418,080 archive roots give successive
parent counts 689,662,783; 10,775,981; 168,375; 2,631; 42; 1.
With one 4 KiB page per node this is about 65.02 B per archive;
round up to 66. Keeping just the top three levels of this example
in memory consumes 10,952,704 B. The cold path still has three
ancestor reads and the archive root before fetching data. This
assumes an external key-to-archive coordinate, dense page packing
and an already checked upper tree. It does not establish an indexed
route from an arbitrary multi-PB key.

## Price a complete placement

The [price verifier](../../crates/goals/src/order_check/mount/price.rs)
pins the [Frontier inputs](frontier-plan.json) and keeps its
[resource accounting](frontier-ledger.md) unless changed below.
All figures are planning assumptions. Use 2 and 10 decimal PB,
100 MB/s of growing logical history and 20% reserve. The usable
pool is 4 GB/s per PB. Also enforce the busiest source, fast and
quarter-rate repair links, repair ingress and target limits. Report
the smallest common capacity multiplier for these fixed assignments;
do not silently reroute at a more favorable price.

The private control keeps a full local copy at each of three sites.
Lose one; split repair across the two surviving sources, one slow.
In the shared cases distribute `k+2` roles over distinct sites in
`n = 4, 6, 8, 12, 16, 24, 32, 48, 64, 96, 128`, where `n ≥ k+2`.
Lose a hot and cold site together, withhold another cold site and
throttle a surviving cold source. Assume balanced permutations
and two fast hot helpers. These are favorable fluid allocations,
not proof that all permutations or independent services exist.

For `U` logical B/s, `A` useful bytes per fixture and `F` D048
file bytes, charge these rates with whole-byte ceilings:

* `B = ceil(U × F/A)`. Add a 4 KiB root per archive and the
  Frontier Borrow index to get `D = ceil(U × (F+4096)/A) + I`.
  Keep four copies of one day of `D` hot. `I` costs 19,309,455 B/s;
  this prices a hypothetical index, not new search functionality.
* For each cold pack charge `4096 × ceil(F/(4096k))` per archive
  plus its `I/k` share at growth. Apply the Frontier locator and
  guard cost. Also store three copies of the 4,162 B route and
  root allocation per archive. Count cold writes and one full
  verification of new cold bytes, one conversion read of `D`,
  four hot writes and two hot verifications, `4B` for subscribers,
  both directions of abandoned work, relocation and erasure,
  and a distinct 30-day audit of hot and cold inventory.
* For every lost cold data byte read `k` helper bytes. Only use
  the slow helper when both it and the withheld site are among the
  `k+1` other holders: fraction `k(k+1)/((n−1)(n−2))` of the lost
  share. Use `k=1` for root recovery. Divide the residual sends
  equally among the `n−3` fast sources and round each load up.
  Add half the hot restoration to each of two fast hot helpers.
  Charge ingress, target writes and cold repair readback. Target
  also handles continuing hot and cold writes. The source screen
  includes the busiest link, local verification and audit and its
  share of common reads. Passing a link check does not pay the pool.
* First price one hot and one balanced cold site's data and roots
  over seven days. Keep `weekly_only` for comparison. Enforce
  [Topology's 450 GB in 900 seconds](topology-protocol.md): if the
  sum is below 500 MB/s, reserve the difference by raising the
  **cold** rates in proportion to data and root inventory. Round
  each up and reprice helpers, ingress, writes and readback. This
  is a peak reservation, not extra retained inventory.
* Charge 200 MB/s of point demand twice as **alternative** workloads:
  the old 4,096 B request denominator and individual 472 B hits.
  Each hit needs four route pages plus the observed mean transcript
  pages for its shape. The former is a rate sensitivity, not a
  claim of 4,096 B of returned text. Uniform distribution gives
  a data-page factor `1 + 2(k−1)/n` under the two cold omissions.
  Charge 4,160 B per guarded read. Add guarded 64 MB/s sequential
  work and 100 scoped Borrow rankings/s, each with 65,536 visibility
  entries at 16 B and 266 protected page reads. `zero_cost_map_root`
  removes only point routing; the ideal additionally charges just
  one data page per hit before the loss factor.

The [timing check](file-order.md#procedure) reuses the smallest
slower-member final step across the entire D048 trial, even when
that gives away earlier writes. Use the tightest applicable window
budget: 75,520 ns in Guarded, 120,832 ns elsewhere. Also intersect
with a hypothetical 32,000 ns decision. There is no transfer of a
timing win across workloads and no allowance to treat either clock
as an independently measured power-fail-safe service.
