# Continuous performance: `check-performance`

Compare a control and a candidate on the same bounded generated inputs.
Each measurement runs [bench-server](server-benchmark.md), including
independent replay, a process kill and recovery. No engine calls, plan
commands or operator data are used. This is a local regression test,
not a production SLO, durability guarantee or multi-PB qualification.

**Always test the surrounding workload too.** For new performance
comparisons repeat the complete matched control/candidate plan in
both [host conditions](shared-host.md). This command alone does not
measure host pressure or supply a competing process. Multiple database
clients or `concurrent` server mode do not satisfy that requirement.
Retain the two reports and their time-aligned host evidence separately.

```sh
work=$(mktemp -d)
db=target/release/qoredb
goals=target/release/qoredb-goals
"$goals" check-performance --control "$db" --bin "$db" \
    --work "$work/paired" --plan examples/performance.json --json
```

Supply explicit paths to two **trusted** executable files. The runner
hashes each before and after measurement. `--work` must be new, with an
existing parent. Keep the absolute work path at most 64 bytes to leave
space for the Unix sockets. The built-in plan is the exact contents of
[examples/performance.json](../examples/performance.json); `--plan`
replaces it.

* **Compare settings:** the example uses the same binary, width 1 on
  the control and width 8 on the candidate. `group_size` limits the
  number of waiting main commits that can share publication, not the
  number of clients. Width 1 omits the flag for older binaries.
* **Compare builds:** pass `--control ./previous/qoredb` and `--bin
  target/release/qoredb`. Set both group sizes equal to isolate a code
  change. If you vary both code and width, the result measures both.
* **Estimate local noise:** use the same executable and width on both
  sides. Set thresholds before testing the candidate.

## Plan and decisions

Use one plan per deployment profile. The default plan runs three pairs
on each of two workloads: 4 clients × 64 commits × 1 KiB, then 8 clients
× 32 commits × 2 KiB. The two sides run sequentially. The baseline goes
first on odd repetitions, the candidate first on even repetitions. Both
sides always run the same simultaneous clients in **both** server modes:
`serial` takes the writer lock for reads; `concurrent` uses independent
snapshots. Each mode has the benchmark's 15-minute deadline. The default
plan runs 24 modes in total.

| Metric | Unit | Better |
|---|---|---|
| `committed_txns_per_s` | acknowledged transactions/s | Higher |
| `useful_payload_bytes_per_s` | acknowledged payload B/s | Higher |
| `commit_p95_us`, `commit_p99_us` | microseconds | Lower |
| `point_p95_us`, `point_p99_us` | microseconds | Lower |
| `file_bytes` | bytes including allocation slack | Lower |
| `bytes_per_logical_byte` | file bytes / logical payload bytes | Lower |
| `recover_seconds` | seconds in explicit recovery | Lower |
| `restart_seconds` | seconds from kill to serving again | Lower |

The runner compares the two medians for each metric, mode and workload
independently. For percentiles this is the median of per-run percentiles,
not a pooled percentile. Relative changes must exceed `tolerance_percent`
**and** the optional absolute `noise_floor` in that metric's units.
For example, point p95 rising from 70 to 90 µs exceeds 10%, but is within
the default 100 µs band. Both raw medians remain visible. A candidate
below a specified `floor` or above a specified `cap` always fails that
metric, regardless of noise. These thresholds are local screening
choices, not statistical confidence intervals.

Each complete metric also has `pairing` diagnostics. Subtract the
control from the candidate **within each repetition** in the original
units. Report the minimum, median and maximum of those signed deltas.
Count `improved`, `unchanged` and `regressed` pairs separately for
`baseline_first` and `candidate_first`, applying the same direction,
noise and absolute bounds to each pair. A positive latency delta
means slower; a positive rate delta means faster. A missing series
gets no paired estimate. These diagnostics cannot override a gate:
the median paired change can even have the opposite sign from the
difference of the two medians. See the
[identical-binary control](verification.md#voter-side-ordering--2026-12-17).

`gated_modes` must include `concurrent` and may also include `serial`.
Both must pass correctness and recovery. By default only `concurrent`
timing and cost regressions fail the comparison. A regression in
`serial` remains visible in its mode row. A gain in one workload or
metric cannot cancel another regression.

The `qoredb-goals/performance-plan/v1` file is limited to 64 KiB. Use
an odd `repetitions` from 3 to 9, both group sizes from 1 to 8 and
1–8 uniquely named scenarios. Names are 1–64 lowercase ASCII letters,
digits, hyphens or underscores. Each scenario permits 1–64 clients,
1–256 commits per client, 1–8192 payload bytes and at most 4096 commits.
List all ten metrics exactly once, each with a tolerance above 0% and
at most 20%. A noise band must be nonnegative. Only higher-is-better
metrics accept positive floors and only lower-is-better metrics accept
positive caps. Unknown fields are refused.

## Evidence and automation

Pin the **package** executable immediately after building it, not
after another workspace build. In D073 the all-feature release tests
left a different executable at `target/release/qoredb`. Rebuild
`qoredb-cli` separately after the tests and check its digest before
starting an unchanged-binary control. A mismatched comparison is
still evidence for those binaries, not a substitute for the requested
control. Keep both reports and the original thresholds.

For [production candidates](production-releases.md), use the pinned
[nine-pair plan](../examples/release-performance.json), not the shorter
default benchmark. Preserve its exact bytes, including the original
end of file. `stage-release` validates all 36 raw reports against the
candidate and recomputes the comparison. The packet can then move;
`verify-release` never opens a path supplied by a benchmark report.
Neither a successful comparison nor an identical-binary calibration is
an absolute service guarantee.

`performance-report.json` contains plan and binary identities, the
generated workload fingerprints, paired measurements, counters, medians,
thresholds and verdicts. Each raw `NN/rNN-<side>/report.json` is retained
under `--work`, with the first `NN` indexing scenarios starting at 01.
The framework checks the exact serialized bytes, validates the same
benchmark invariants used for `--against`, and checks every digest again
before reporting. Grouped runs require consistent publication counters;
legacy scalar runs may lack them. Hashes detect changes, not malicious
replacement of trusted executables or the entire evidence directory.

Exit 0 requires a complete `passed` comparison. A gated regression gives
`failed` and exit 1. A failed measurement or missing sample gives
`incomplete` and exit 1, never an invented zero or a median from a
shortened series. An incomplete workload stops at the failing pair;
other workloads still run. Unpaired evidence is listed under `partial`.
Invalid plans, setup errors or tampering can stop the command before
the top-level report is written. Use `--json` for machine output.
