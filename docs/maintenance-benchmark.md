# Online index cost: `bench-maintenance`

Use this command to measure what foreground clients pay while the
server builds a text index. It runs a trusted local operator on generated
data only. It does not open a supplied store or use engine APIs.

To ask whether the index can catch up on a populated store while
clients continue to arrive on a fixed schedule, use
[`bench-backfill`](research/backfill-replay.md). This smaller test
measures sequential client cost, not offered-load headroom.

```sh
work=$(mktemp -d)
target/release/qoredb-goals bench-maintenance \
  --bin target/release/qoredb --work "$work/index" \
  --operations 128 --payload-bytes 2048 --maintenance-rows 4 --maintenance-ms 5
```

The example shows the benchmark defaults. Choose 16–256 operations,
32–4096 ASCII payload bytes, 1–16 transactions per batch and 1–100 ms
between batches. Keep the work path short enough for Unix sockets.
`--work` must be new under an existing parent. The benchmark limits are
narrower than the [operator bounds](operator.md#automatic-online-maintenance):
the entire first payload is also the search term.

## What is compared

Generate `N` one-document transactions and a byte-verified backup. Each
arm restores the identical store ID, positions, payloads and file bytes.
The order is fixed:

1. `off` — no text index. Every search scans.
2. `prebuilt` — run the existing `index` command before serving. Report
   its cost separately. Foreground writes now update the index.
3. `auto` — start without an index. Three qualifying searches trigger
   [online backfill](server.md#automatic-index-maintenance). While the
   index lags, the server scans; afterwards it maintains the index on
   commits.

All three issue the same three initial searches, then add `N` more
transactions, pin and read each acknowledged write, and search after the
first write and every eighth write thereafter. The two connections are
a publisher and an observer, not simultaneous load generators. The
maintenance worker runs concurrently. The workload's two generated
namespaces identify the seed and live populations. Each payload contains
one alphanumeric token. Check the unique hit, version, corpus and exact
score at **every** search. Wait up to 120 seconds for any outstanding
work, issue a final probe, replay every transaction and audit the full
history. Check backfill bytes against an audit of its exact prefix. The
whole comparison has a 15-minute deadline.

## Reading the report

`report.json` in the work directory and `--json` stdout carry the binary
digest, workload fingerprint, policy, per-arm results and any failure.
Exit 0 requires all arms to complete, the final automatic lookup to
decode the same bytes as the prebuilt lookup and fewer than the scan,
and verification to succeed. A setup or execution failure is not a
performance observation.

* `prebuild_us`, `trigger_us`, `foreground_us` and `drain_us` are separate.
  `commits_per_second` covers only the foreground phase including its
  reads, search probes and client checks. Do not count this as total
  throughput for an indexed service. Commit, point and search rows give
  end-to-end latency in µs. The search row includes the three initial
  queries and final probe.
* `backfill_at_start`, `backfill_at_end` and `final_state.text_transactions`
  count background positions before, during and after foreground work.
  If the first two agree, the run does not demonstrate overlapping
  progress. Subtract the second from the last for the measured tail.
  Once caught up, new writes maintain the index synchronously and
  therefore do not appear in the background counters.
* `decoded_search_bytes` includes all queries, not the background build.
  Add `final_state.decoded_bytes` for the automatic path. The offline
  control reports `prebuild_us`, not a background cost of zero.
  Decoding is not disk traffic. File lengths include allocation slack.

These are short single-host comparisons, not a production cost model,
a claim about all workloads, or a new qualification gate. See the
[measurements](verification.md#online-maintenance--2026-12-15).
