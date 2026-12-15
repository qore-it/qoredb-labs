# What does online partitioning cost?

`bench-partition` compares the same local binary, store identity, initial
file and ordered transactions with movement off and on. It checks the
history independently using the public CLI and service protocol. The
question is whether older positions leave the active frame tree while
the service keeps accepting writes, and what that costs. It does not
test remote placement or set a speed threshold.

Build `qoredb` and `qoredb-goals` in release mode. Use a trusted
operator and a new, short path under an existing private directory.
The following works in Nushell and Bash:

```sh
target/release/qoredb-goals bench-partition --bin target/release/qoredb --work ./range-cost --json
```

| Flag | Default | Accepted |
|---|---:|---|
| `--operations` | 128 | 16–256 per phase (`N`) |
| `--payload-bytes` | 2,048 | 1–8,192 per transaction |
| `--partition-rows` | min(16, floor(N/2)) | 1–256 |
| `--hot-rows` | min(32, floor(N/4)) | 0–N |
| `--partition-ms` | 5 | 1–100 |
| `--repetitions` | 3 | 1–5 pairs |

Require `hot_rows + partition_rows <= N + 1`. By the time a worker
drains at head `2N`, every seed position must be sealed. This is a
benchmark restriction, not an [operator limit](operator.md#online-range-partitioning).

## Method

1. Generate `N` distinct one-document transactions. Ingest, back up and
   restore a separate byte-checked copy for every arm. Run `control`
   first in odd pairs, `sealed` first in even pairs. Both have one
   writer, one observer, no text index and no commit grouping.
2. Pin the seed. Publish `N` new transactions in a second namespace.
   For each ACK verify the receipt, pin the new head, read the newest
   value, read an old value at the seed pin in reverse sequence order,
   and record cumulative frame bytes. These requests run in sequence;
   only maintenance runs concurrently. Require identical retained byte
   totals across copies at every observed cut.
3. Wait at most 120 seconds for eligible movement to drain. Check that
   the reported sealed bytes equal the frame total observed at precisely
   the sealed cut. Check directory size, policy, protected rows, monotone
   work counters, batch bounds and the absence of movement on the control.
4. Shut down, measure the file, reopen without a movement policy and
   verify the durable placement and reset counters. Read **all** seed
   keys again using the original pin and retry the first request. Replay
   every acknowledged position against generated content and audit both
   the full history and the moved prefix. Require the latter's decoded
   frame bytes to match the worker's charge.

## Interpreting `report.json`

`--json` also writes the report to stdout. `samples` retains each measured
arm, `medians` aggregates by arm only for a successful run. Each p95 in
that aggregate is the median of the individual p95s, not a pooled
percentile. The report binds the binary digest, workload fingerprint,
backup digest and policy. A failed run is not a comparison. The entire
command has a 15-minute execution budget.

* `commits_per_second` includes the foreground reads and client checks,
  not initialization, draining or replay. `commit`, `newest_point` and
  `seed_point` are individual operation timings in microseconds.
* `through_at_start`, `through_at_end` and `final_state.through` separate
  work before, during and after the foreground loop. Equal start and end
  do **not** establish progress concurrent with foreground work.
* `final_state.writer_us` includes installation under the writer, not
  lock acquisition. `drain_us` includes polling. File length includes
  allocation slack. Decoded bytes are not device reads or write traffic.
* `reopen_us` measures clean startup to readiness. `reopened_seed_point`
  compares individually stored frames with fully sealed seed frames. A
  reopened file need not have cold pages in the OS cache.

See the [local measurements](verification.md#online-partitioning--2026-12-15).

## External placement

Add `--tier-work FRESH_DIR` to change the pair from **control vs sealed**
to **sealed vs tiered**. Now both servers use the same partition policy.
Only the second policy moves ranges out of the catalog. Example for
Nushell and Bash, using fresh paths under existing parents:

```sh
target/release/qoredb-goals bench-partition --bin target/release/qoredb --work ./placement --tier-work ./objects --tier-ms 5 --json
```

Choose the second parent on another filesystem to test placement there.
`--tier-ms` accepts 1–100 ms, default 5. It requires `--tier-work`.
Each repetition gets a fresh subdirectory, so no object reuse is
expected. The common 120-second drain deadline covers both queues.
The matched histories must agree on the sealed boundary, counts,
directory bytes and original frame lengths. The external prefix must
reach the sealed boundary. Reopen the tiered arm with movement paused;
require identical routes, reset counters and the same answers and retry.

`qoredb-goals/bench-tier/v1` adds `tier` measurements. The top-level
`through_at_start` and `through_at_end` on a sample refer to sealing;
the corresponding fields under `sample.tier` refer to external movement.
`file_bytes` still means the catalog. `total_file_bytes` adds all
external objects; `allocated_bytes` uses reported 512-byte block counts
for those files and the catalog. Neither counts directory inodes,
allocator metadata, backup packages, temporary staging or replication.
`different_filesystem` compares device IDs, not physical failure domains.

After timing the reopened seed reads, inventory each file, hash it and
check its name, store and position range. The benchmark reconstructs
how many bytes each isolated point had to fetch, using the range length
times the number of seed positions in it. Their sum must equal
`tier.reopened_point_bytes` and the service must have counted one
object fetch per point. This counts application reads, not page-cache
misses. A smaller catalog alone says nothing about total storage or
read efficiency. See [the results](verification.md#external-placement--2026-12-15).
