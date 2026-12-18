# Which generation holds the answer?

The [D053 experiment](../architecture.md#d053--select-across-eight-generations-in-one-verified-volume)
asks this question within one externally selected volume. A key
may move, disappear for a generation and return. A more recent
transaction may describe an older event. A client supplies a cut
and optionally an effective time, **not** the winning generation.
See the [observations](../verification.md#cross-generation-directories--2026-12-18).

## Reproduce

Keep the original [D052 report, scan chain and binaries](route-order.md#reproduce).
Use a fresh directory with the [direct read prerequisites](sector-order.md#reproduce).
The original run used about 1.1 GiB on XFS, including disposable
quorum directories. Use generated data only. Substitute actual paths
and the `DIRECTORY_SHA256` printed by the third command. The commands
work in Nushell and Bash.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example directory-faults
target/release/qoredb-reference directory-order ROUTE_DIR ROUTE_SHA256 ./directories
target/release/qoredb-goals verify-directory --bin target/release/qoredb-reference --work ./directories --sha256 DIRECTORY_SHA256 --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference value_order::source
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

To run [fault controls](../../crates/goals/examples/directory-faults.rs)
prefix the full verification command, including the checker path,
with `target/release/examples/directory-faults`. It copies just the
canonical transcripts and cold files, changes the local report and
files, checks refusals, and compares the restored receipt byte for
byte. The scalar checker does not attest to the contents of live
voters' directories or independently establish power-loss safety.

## Alternatives

* [Bi-temporal Timeline Index, §§III–IV](https://doi.org/10.1109/ICDE.2015.7113307)
  distinguishes append-only system time from retroactive event
  updates. Its checkpoints trade space for replay. Here, check
  membership at the system cut before choosing an effective-time
  maximum. A key bitmap alone cannot answer the second question.
* [Bourbon, §§4.1–4.5](https://www.usenix.org/system/files/osdi20-dai.pdf)
  uses bounded predictions and exact local search on immutable
  files. Charge fallback and rebuilding. No prediction or file
  sample certifies a negative answer. Our exception list is a
  lossless description checked against the complete input.
* [D052](route-order.md) stores a recurring pattern only when
  every occurrence agrees. Compare a paid per-segment key-sector
  path with the same indexed files and exact exceptions. Give both
  the same checked membership filters and compact width sequence.
  If a segment does not fit, use the paid path there, not a second
  unpriced table. Neither path changes transaction authority.

## Generated histories

The [producer](../../crates/reference/src/value_order/source.rs)
creates two distinct domains, each with 512 consecutive Guarded
cohorts, three eight-position windows per cohort. Each has real
ordered publication, observed conflicts, uniqueness refusals,
read-only decisions and exact retries after reopening. Check feeds
per window and temporal observations per cohort. Retain all original
inputs, including rejected writes.

Use zero-based cohort `c`, position within cohort `i` and write
ordinal `j`. Start with [D050 Guarded](value-order.md#one-continuing-history-per-shape).
Keep guard reads, insert-only controls and read-only checks unchanged.
Apply these variations only to normal writes, including conflicts:

* Both profiles move key 175 to `175 + (floor(c/64) + [c mod 16 = 7]) mod 4`.
  Keys therefore disappear from some generations and reappear later.
* **Sparse:** retain the original `10 + 7c mod 11` time except
  at `i=6, j=3, c mod 16=11`. These writes use
  `8 + floor(c/16) mod 2`, earlier than the ordinary times.
* **Scattered:** for original keys 128 through 173 add 52 when
  `(13c + 11i + floor(c/9)) mod 7 < 3`. Use event time
  `10 + (7c + 17i + (3 + floor(c/3))j + floor(c/17)) mod 19`.
  This is high variation relative to the tested template, not an
  entropy claim or a representative production distribution.

Neither the time formula nor the key mapping is an input to the
reader. The checker [replays the history](../../crates/goals/src/order_check/history/waves/series.rs)
separately and compares canonical bytes, linked head, feeds,
retried decisions and observations.

## One owner, eight protected segments

After publication, pack consecutive 1,536-position segments with
the [sector representation](sector-order.md#one-indexed-history-two-transfer-sizes).
Use `QDBSEQ01`, epoch 10, a segment-specific transcript hash,
absolute version positions, and the preceding committed version
even when it lies outside the current segment. A physical address
includes the generation's base offset. Systematic page lanes start
again at each boundary; parity is independent per segment.

Concatenate the five same-role packs separately, then the padded
key files and ordered root entries. Keep three key and three root
copies. Sync packs and routes before the roots. An external
selection binds the entire ordered root sequence, generation count,
epoch and domain. Rebuild each segment in order and compare its
root after decoding. A later verified header is not proof of an
earlier position. Open with no omissions and with roles 0 and 1
missing, including their key and root copies.

Each resident entry contains a 12 B length/offset/flag prefix,
73 B header, 32 B committed-key bitmap and width/visibility
nibbles. A repeating 24-slot sequence takes 12 B, otherwise retain
all 768 B. The optional description adds the first cohort's ordered
committed keys, one time byte per cohort, then 4 B exceptions
`(visible ordinal u16, key u8, time u8)`. Keep it only when
complete, representable and at most 340 B including the entry.
The 72-key template therefore allows 18 exceptions. A single
unsupported time, irregular widths or overflow triggers the
original paid path. No per-value payload cache or audit credit.

## Point probes

The [runner](../../crates/reference/src/sector_order/volume.rs)
permutes all 12,289 cuts using `(997i+17) mod 12289`, including
genesis and every partially visible segment. For Latest and
Effective, choose keys from the original lower lane, upper lane,
moving keys and whole key space. Effective rotates through
`7,9,10,14,19,20,23,29`. Migration targets `175,176,177,178,141,225,254`
and times `9,14,18,28`. Cross both directory policies with both
omission masks and 512 B and 4 KiB transfer sizes on the same files.

The reader moves backward from the cut. The [scalar oracle](../../crates/goals/src/order_check/sector/volume/access.rs)
instead selects directly from each key's complete history and
derives how many segments the reader must visit. Only an exact
effective-time match or a visible Latest answer permits early
termination. Count every applicable on-disk key read, including
misses. Fetch only the winning body. Count older-generation winners
and cross-generation predecessor links separately. Check answer
digests including nulls, per-role reads, directory bytes and the
same thread and device counters as D051.

## Resource and ownership screens

The [ledger](../../crates/goals/src/order_check/mount/price/volume.rs)
keeps the [D049 six screens](mount-order.md#price-a-complete-placement),
hot Guarded control, growth, full audit, coding, two cold omissions,
weekly replacement, urgent 450 GB in 900 seconds and 20% reserve.
Reprice cold files by measured pack length, triplicated rounded
root and key files and an outer 66 B locator. Retain the 472 B
positive denominator. For `a` requests, `h` hits, `r` key reads,
`q=423729` hits/s and `n` sites, charge:

* `ceil(qa/h)` requests/s, `ceil(qr(w+64)/h)` route B/s,
  `ceil(q(w+64)(n+4)/n)` body B/s at transfer width `w`.
* The resident directory plus 66 B and eight 88 B stamps per
  rounded-up volume. Compare the same directory with eight sets
  of stamps and locators instead. These are accounting estimates,
  not measured file-descriptor, allocator or kernel resource costs.
* Reacquisition of all five packs, one rounded root and one key
  file at 4,160 B per page. Price isolated renewal as reading,
  writing and checking the entire volume including all replicas.
  No physical deletion or live repair is inferred.
* For a passing case, find the smaller of pool headroom and the
  remaining aggregate source allowance. Check that byte rate and
  the next failing byte. Convert to affordable extra guarded sector
  or page reads per million **requests** or complete reacquisitions
  at the same rate. These are alternatives, not cumulative credits.

The actual on-disk slot IDs and volume count are bounded. Repeating
measured densities to plan storage does not produce a global index
or extend those IDs. A production design must identify volumes,
authenticate their order, handle every correction and charge any
additional lookup. CPU time, true priced media, simultaneous load,
independent placement and the power-protected decision are not
established by this experiment.
