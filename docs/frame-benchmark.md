# Verified tier point reads: `bench-frames`

How much external data does a historical point lookup actually fetch?
Compare [whole objects and individual frames](operator.md#verified-frame-reads)
using identical stored bytes, independent point requests and the real
operator. The result is a local measurement, not qualification.

Build the release operator and goals tool. Use a fresh, short work
path in an existing private directory. For Nushell and Bash:

```sh
target/release/qoredb-goals bench-frames --bin target/release/qoredb --work ./frame-cost --json
```

| Flag | Default | Accepted |
|---|---:|---|
| `--operations` | 128 | 16–256 generated one-document transactions |
| `--payload-bytes` | 2,048 | 1–8,192 per transaction |
| `--partition-rows` | 16 | 1–operations |
| `--repetitions` | 3 | 1–5 pairs |
| `--tier-work` | `objects` inside work | Optional, separate fresh path in an existing parent |

The benchmark runs only on generated data. Supplying a tier work
directory on another filesystem exercises positional reads there.
Both paths remain part of the artifacts. Only use trusted binaries.

## What is held constant

1. Ingest one fixed ordered history and place its ranges using `whole`
   with no protected tail, 1 ms intervals and no text indexing. An
   oversized batch can leave fewer than the configured number of
   positions unsealed. Only **externally routed** positions contribute
   point samples. Full replay and audit still cover every write.
2. Hash the `*.qpk` files and check their names, store ID, original
   directories, continuous position coverage and stored transaction
   checksums. Independently calculate each whole object length and
   selected frame length. Reject gaps or unaccounted bytes.
3. With the server closed, make a byte-checked private copy of the
   generated catalog. Both arms use the same immutable objects, never
   simultaneous writers. Backfill only the copy. Require exactly one
   full fetch per object for backfill and no new external movement.
   This fixture copy is **not** a backup procedure.
4. Alternate which catalog goes first on each repetition. Reopen each
   with placement paused. The control uses `whole` and has no proofs.
   The candidate uses `frame` and must cover the entire external
   prefix. Pin the end of that prefix and read every key in reverse
   position order. Each request must agree with generated content and
   charge exactly the expected bytes on just the selected path.
5. Replay the ordered feed and audit through the full head after each
   arm. Require whole reads for this work. Recheck the external
   inventory after the last pair. Each maintenance phase has a
   120-second wait bound, within the overall 15-minute deadline.

## Reading the result

The `report.json` file and `--json` stdout include the operator hash,
workload fingerprint, initial catalog digest, ordered object inventory
digest, setup, individual samples and per-arm medians. A failed run
does not produce comparison medians.

* `setup.build_us` includes starting the builder and observing complete
  coverage. `setup.build` separates preparation and writer time.
  `backfill_bytes` counts the one-time verified object reads, not
  additional bytes on every lookup. `proof_bytes` counts the appended
  proof records, not the coverage marker or tree space.
* `points` measures individual client requests, excluding verification
  and the status call after each lookup. Each reported aggregate
  percentile is a median of per-repetition percentiles. `open_us`
  measures startup separately. Startup checks full endpoint objects
  before the counters start, so this does not measure one CLI process
  per key.
* `read_bytes` counts successful tier reads for the point pass.
  `audit_and_replay_bytes` is separate. To charge the first pass with
  legacy backfill, add `setup.build.backfill_bytes` once to the frame
  arm. To compare external bytes per returned byte use
  `setup.inventory.transactions × workload.payload_bytes`, not the
  entire seed if a local tail remains.
* `catalog_bytes` and `allocated_catalog_bytes` measure file length
  and reported 512-byte blocks. The latter can include preallocation.
  Shared object lengths and allocation appear in `setup.inventory`.
  Application reads are not physical disk traffic or a guarantee
  about cold-cache latency.

See [observed results](verification.md#verified-frame-reads--2026-12-15).
