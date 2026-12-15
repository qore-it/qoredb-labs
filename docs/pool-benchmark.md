# Selective member recovery: `bench-pool`

How much of an external history actually needs rebuilding after one
storage member is lost? Can the same history still be read when two
whole pairs are unavailable? This comparison uses the real operator
and [pool protocol](pool.md), not just a placement simulation.

Use a trusted release build and fresh paths. Nushell and Bash:

```sh
target/release/qoredb-goals bench-pool --bin target/release/qoredb --work ./pool-cost --json
```

`--operations` (16–256, default 128), `--payload-bytes` (1–8,192,
default 2,048) and `--partition-rows` (1–operations, default 16)
set the generated history. `--ranges` bounds the number of catalog
entries per repair call (1–256, default 64). `--tier-work` can supply
a separate **fresh** path with an existing parent for the pool root.
The benchmark creates all eight directories, temporarily renames
them for outage tests and removes generated member files for recovery
tests. Never supply an existing store or valuable data.

## Controls and observations

1. Ingest one generated history, restore a byte-checked copy before
   placement and form the original [single-tier inventory](frame-benchmark.md).
   Verify each `.qpk` name, digest, frame, directory, ordinal and
   position. Seal movement can leave a local tail.
2. For three full copies, keep the original and create a second copy
   before reconstructing an empty third location with `repair-tier`.
   Check a fresh pass without rewriting it. This control uses the same
   verified donor and destination read-back rule, not a second donor
   scan. Record full-copy recovery and the single-tier reverse point pass.
3. Use the restored catalog to publish three copies per range directly
   with frame proofs. Verify placement, read-back charges and all slot
   inventories against the original bytes. Catalog coverage describes
   only one copy. Allocation includes filesystem block rounding.
4. With movement paused, reopen healthy, then with each of the six
   choices of two missing pairs. Start a separate server for each.
   Pin the externally routed end and query every external point in
   reverse order. Check exact attempts and bytes, the answer, the
   original first retry, the ordered feed and a complete audit. The
   reported expected per-member serving bytes are *predictions*;
   the aggregate counters and point latencies are measured.
5. Empty one member at a time, rebuild it with `repair-pool --member`
   and verify all eight inventories before continuing. Even a member
   assigned no objects must advance its catalog cursor. Verify every
   page's selected ranges, source reads, writes and read-back charges.
   Repeat the healthy reads after the eighth repair.

Use `report.json` for individual attempts, per-member charges, wall
times, input binary and inventory hashes. The control and pool differ
in setup: the former backfills proofs, the latter publishes them on
movement. No timing comparison of those setup phases is implied.
Recovery times include command startup, catalog walks and syncs;
the independent post-repair inventory is separate. All trials are
generated, local and non-qualifying. The model is withheld on failure.

## Budget sensitivity

The model compares fixed full copies, an unpaired triple chosen by the
first 16 digest bits modulo the 56 possible triples, and the measured
pair-aware placement. It counts unavailable object bytes for each
paired outage. `one_member` and `one_pair` use the largest measured
share of one copy, assuming one stored byte per payload byte.
`encoded_member` and `encoded_pair` instead retain the actual ratio
of external object bytes to **external logical payload**, excluding
the local tail. Zero-fill, padding and index storage outside the
objects are not free in deployment; they are absent from this model.

For logical history H, scale the observed single-copy length B and
largest loss L to H. Charge three copies every 30 days and the lost
share three times over seven days (one donor read, one write, one
read-back). No audit credit. Compare with 4 GB/s usable per PB at
2, 10 and 50 decimal PB. For a lost pair, assume both members are
replaced over the same interval. Report the largest single donor→target
flow under first-available selection at the observed expansion and
compare with full and quarter links of 800 and 200 MB/s per PB.

These are necessary bandwidth checks, **not** a forecast from small
histories. Generated store identities affect bytes and placement.
Do not extrapolate one favourable distribution or infer physical
failure domains, foreground headroom, power-loss safety, repair time
at scale, or full service feasibility from a directory test.

See [recorded results](verification.md#rotated-tier-pools--2026-12-15).
