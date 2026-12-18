# What does a 512-byte read buy?

The [D051 reader](../architecture.md#d051--measure-the-read-boundary-and-the-lifetime-of-verification)
can read one exact version, or find one by key and cut using a
second read. This is a claim about one already selected history.
The [measurements](../verification.md#sector-reads-and-audit-lifetime--2026-12-18)
do not establish flash traffic, a global temporal index or adequate
service under independent arrivals.

## Reproduce

Start with the exact [D050 trial and scan](value-order.md#reproduce)
and their predecessor directories, pins and binaries. Keep the
original producers. Use a **fresh**, disposable directory on a
Linux block filesystem with 512 B direct reads, readable `statx`
alignment, task I/O accounting and a single discoverable block
chain. The recorded run used about 37 MiB on XFS. No raw devices,
cache drops or changes to the original evidence are needed.

Commands work in Nushell and Bash. Replace `VALUE_SHA256` with the
original producer's pin and `SECTOR_SHA256` with the printed result
of `sector-order`. Keep the new executable before rebuilding.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example sector-faults
target/release/qoredb-reference sector-order VALUE_DIR VALUE_SHA256 ./sectors
target/release/qoredb-goals verify-sector --bin target/release/qoredb-reference --work ./sectors --sha256 SECTOR_SHA256 --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
```

Prefix the last command, including the checker path, with
`target/release/examples/sector-faults` to run the [negative
controls](../../crates/goals/examples/sector-faults.rs) on a
temporary copy. They recompute report pins and require the right
refusal, not a panic or an argument error. Focused tests:

```sh
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference sector_order
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

## The boundary to measure

* [Linux `open(2)`, O_DIRECT](https://man7.org/linux/man-pages/man2/open.2.html)
  and [`statx(2)`](https://man7.org/linux/man-pages/man2/statx.2.html)
  distinguish buffer and offset alignment. Misalignment can fail or
  fall back to buffered I/O. Check the actual descriptor, use the
  read-specific alignment when reported, and refuse incompatible
  files. A successful open alone is not a measurement.
* [Kernel proc documentation, §3.3](https://www.kernel.org/doc/html/latest/filesystems/proc.html)
  describes `read_bytes` at block submission. [I/O statistics,
  fields 1–3](https://www.kernel.org/doc/html/latest/admin-guide/iostats.html)
  distinguish requests, merges and sectors. The [block queue ABI](https://www.kernel.org/doc/Documentation/ABI/testing/sysfs-block)
  reports logical, physical and minimum I/O sizes, not NAND sensing
  or controller caching. Counters at successive layers describe the
  same path. **Do not add them.**
* Yadgar et al., [SSD-based Workload Characteristics and Their
  Performance Implications, §§2.1, 4.3–4.4](https://doi.org/10.1145/3423137)
  separate sensing a page from transferring part of it. Lee and
  Leis, [How to Write to SSDs, §3.2](https://arxiv.org/html/2603.09927v3),
  found aligned 4 KiB requests fastest in their four-device study.
  Neither study measures this host. Keep a 4 KiB control even when
  the host transfers fewer bytes.
* [fs-verity, verifying data](https://www.kernel.org/doc/html/latest/filesystems/fsverity.html)
  explains the verification path to a trusted digest and the
  effect of cached intermediate hashes. The root alone does not
  make a cold proof free. Here we trade that path for a tag inside
  each slot, an externally chosen root and a full check on open.

The [meter](../../crates/reference/src/sector_order/meter.rs) resolves
the directory device number through sysfs and follows one backing
device at a time. A partition uses its parent queue and its own
statistics. Recheck the identity, geometry and linkage on each
snapshot. Reject ambiguous topology, aliases, missing observations,
counter reversals or insufficient counts. The thread's `syscr`
also includes instrumentation. System-wide volume and partition
counters can include unrelated I/O. Record excess; do not subtract
an assumed background rate. Coverage of these observations is
not attestation of their origin.

## One indexed history, two transfer sizes

Reuse all four D050 `source.json` histories, each from genesis
through 64 cohorts. The [producer](../../crates/reference/src/sector_order.rs)
builds one generation per shape and code (`2+2` or `3+2`). The
indexed outcome log is the control **and** the directly readable
representation. Compare 512 and 4,096 B `read_at` calls on the
same packs and routes, not distinct histories or storage tiers.
Alternate which size goes first by code, mode and omission mask.

All integers are little-endian. The 73 B header covers `QDBSEC01`,
epoch 9, domain, code width, position and write counts, metadata
length and the canonical row SHA-256. A slot contains:

| Bytes | Content |
|---:|---|
| 472 | Exact application text |
| 1 + 4 | Key and signed effective time |
| 2 + 1 | Prior committed slot and ordinal, zero slot for none |
| 32 | HMAC-SHA256 of header, type, position, ordinal and first 480 B |

The test key is the SHA-256 of `qoredb/sector-test/v1` followed
by the raw domain ID. It is **public**. This exercises binding,
computation and size, not secret management or hostile forgery
resistance. Only the supplied selection and verified immutable files
are trusted. Reject unsupported widths, times or histories.

Store all writes in decision order, including conflicts and failed
inserts. Append one shared base per eight identical cuts and each
request's ID, verdict, observations, ranges, uniqueness conditions
and counts. Zero-pad to a whole stripe. Each systematic role gets
one page in turn; use XOR and weighted parity as in D050.

For each committed key in ascending order, encode a count and up
to 64 `(slot, ordinal, time)` entries in one sector. Pad to 480 B
and tag with the same header, distinct route type and key. Pad
the route file to full pages. The root contains the header, a
256-bit membership map, one nibble per decision (width and commit
bit, earlier nibble low), and digests of each pack and the padded
route file. Sync packs and route copies before the three roots.
On open, verify all available packs and the chosen route copy,
restore the rows, re-encode them and check the entire root.

## Read and check

Run once with all roles and once omitting roles 0 and 1, including
those route and root copies. The [independent verifier](../../crates/goals/src/order_check/sector.rs)
replays the scalar history, reconstructs the exact files and
selects answers without using the subject's index. For `H` committed
versions visit index `(17 + 997i) mod H` in commit order numbering.
This is a permutation for all four shapes. Each request is separate.

* **Exact** supplies the version ID.
* **Latest** supplies its key and slot as the cut, not the ordinal or
  physical coordinate. Resolve the last eligible committed version.
* **Effective** uses the same key and cut with times 9, 10, 14,
  19 and 20 in rotation. Substitute absent key 255 every 31st
  request starting at zero. Include null answers in the digest.
* **Repeat** always asks for the first committed version.

Read a key route for a temporal query if its bit is set, even if
no version is eligible. Pay for `k` slices on a missing lane.
Only an authenticated directly read slot can contribute to its
own live pack's audit. Retain those actual bytes in a pass-local
map. To finish each surviving digest, read maximal contiguous
holes within each page. In the 4 KiB control reread the page
unless **all eight** slots are present. No route, donor, absent
holder or later restart receives credit. These are physical pack
checks, not logical audit, authorization or publication.

## Peak price

The [price calculator](../../crates/goals/src/order_check/mount/price/sector.rs)
keeps [D049's six screens](mount-order.md#price-a-complete-placement),
the hot log, index, search, subscriptions, rewrite, 30-day audit,
seven-day repair, urgent 450 GB in 900 seconds and 20% reserve.
Replace only the cold representation, counting three copies of the
rounded root, route file and outer address. Never credit reduced
pool traffic against the busiest source reservation.

Use `q = 423729` successful 472 B hits/s. For `h` hits among `a`
requests with `r` route reads, charge `ceil(qa/h)` requests/s,
`ceil(qr(w+64)/h)` route B/s and `ceil(q(w+64)(n+2k−2)/n)` data
B/s, for width `w`, `n` sites and code `k+2`. This keeps the
useful rate fixed even with misses. The balanced loss model is
not the local fixed-mask schedule. Width 512 is a **conditional
service price**, not an observed media property.

Compare a separate audit with complete sweeps of disjoint old
generations. In `T` seconds count at most `floor(qT/h)` complete
sweeps, capped at complete inventory, or just one for Repeat.
Discount eligible bytes by `(n−2)/n` and round credit down. Add
64 B for every remaining scrub request in each such healthy sweep.
Never grant more credit by repeating a hot lookup.

The resident screen prices one actual root and 66 B of selection
plus 88 B per pack and route-copy stamp per generation, rounding
inventory up. This is an optimistic lower-cost layout, not a
measurement of kernel file state, paths, allocator overhead or a
multi-PB index. Report active payload buffers separately. Also
price fetching a root page per request and fully reacquiring the
reader per request with no past credit. Charge one whole generation
read, replacement and recheck for an isolated renewal. This does
not prove erasure. The measured D048 decision and a hypothetical
32 µs service remain separate.

## Dispersed arrivals

How much could **this** reader share if successful hits independently
choose a uniform generation? Assume an empty start, `G` generations,
`H = qT` hits in 30 days, and at most one credited close per
generation in the interval. Grant an oracle knowledge of all arrivals
and free scrub requests. The reader must retain each contributing
512 B until its pass starts closing. Let `M` be the remaining byte
budget after roots, addresses and stamps, ignoring map overhead.

1. Each contribution held at least a day costs at least 86,400
   byte-seconds per byte. Total available byte-time is at most
   `MT`. Older contributions save at most `M/86400` B/s on average.
2. A younger hit falls in the closure day or the preceding day.
   For one generation each two-day bin has mean `μ = H/(15G)`
   and variance at most `μ`. Use all 30 adjacent pairs, wrapping
   the first day conservatively. Even an adaptive close gets at
   most their maximum. That maximum is bounded by `μ` plus the
   square root of the sum of squared deviations. Taking expectation
   gives at most `μ + sqrt(30μ)`; the bins need not be independent.
3. Summing over generations, younger contributions save at most
   `512(H/15 + sqrt(2HG))/T` B/s in expectation. Round up, add the
   older bound, and cap at all hit bytes. Keep the full original
   source reservation. This is a lower bound on **expected demand**,
   not a prediction for a particular realized month or a service
   guarantee. For a trace like Repeat this alternative changes the
   generation assignment, not its within-generation coordinate.

This grants every hit a distinct slot and ignores loss of credit
from failures, duplicate hits, unused space and incomplete passes.
It does not bind a design that can close smaller independently
authenticated units or safely forget bytes earlier. A row that
already exceeds the resident allowance cannot pass on this bound.
