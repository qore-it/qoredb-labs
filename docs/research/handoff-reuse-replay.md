# Replaying the reuse handoff falsifier

[Decision protocol](handoff-reuse-protocol.md)

Labs-only falsifier, not an operator mode, product option or field SLO. The ignored release test
`service::maintenance::handoff_lab::stress::reuse::paired_reuse` runs the matrix and timed comparison;
`verify-handoff-reuse` reviews its retained trace without opening a store. Read the protocol first; keep
every result, including a refutation or first failure.

## Build

Use the shared build, `LAB_TEST` identification, fresh private path, `TMPDIR` and independent
SHA-256 pin procedure in the [cost replay](handoff-cost-replay.md). Do not substitute
`target/release/qoredb` or a debug binary; do not rebuild `LAB_TEST` during a run. Keep the log,
report and pins in that private area with separate log and report pins. Require `fixture_sha256` to
match the independent `LAB_TEST` pin and `protocol_sha256` the independent protocol pin.
Before timing, run the small engine tests for stale adoption, version chains,
row limits and repeated overtaking. This command works in Nushell and Bash:

```sh
cargo test --locked --offline -p qoredb --lib search::index::online::reuse
```

## Run

Each trial uses a fresh temporary directory and restored seed under private `TMPDIR`. Do not reuse a
trial directory, store or clock origin from `paired_cost`, another trial or an earlier run. Time zero
is the return of commit 3 (`signal`), including slot zero; retain the racing commit's latency and
never delay or reset offers.

Substitute the executable path for `LAB_TEST`. This Linux command is identical in Nushell and Bash:

```sh
timeout -k 10s 480s LAB_TEST --ignored --exact service::maintenance::handoff_lab::stress::reuse::paired_reuse --nocapture --test-threads 1
```

Keep stdout as the full raw log and save stderr separately. Require exit zero **and** exactly one
passed test; preserve any failure or timeout and never retry. The fixture runs the structural
dense256 matrix for deltas `-1`, `0`, `+1`, then timed `+1` (ordinary first, reuse second); only if
that pair passes writer checks does it run timed `0` (reuse first, ordinary second), stopping
otherwise. Never rerun for ordering or noise, or discard a failed pair.

## Extract and verify

From the full raw log, select lines beginning exactly `QOREDB_REUSE ` (a space). Require exactly one
complete matching line. Strip that prefix and the final LF; save the JSON bytes unchanged, **without a
trailing LF**. Reject zero or multiple matches and extra bytes. Never use `QOREDB_REUSE_COUNTERS`,
`QOREDB_REUSE_TURN`, `QOREDB_REUSE_MATRIX`, `QOREDB_COST_PUBLICATION` or other diagnostic/arm
lines. Keep the report pin independent of the log. Run from Labs; this command is identical in
Nushell and Bash:

```sh
target/release/qoredb-goals verify-handoff-reuse --report REPORT_FILE --sha256 REPORT_PIN --json
```

Exit `0`: `closed_once` (both pairs passed and exact-fit reuse closed the locked head). Exit `3`:
valid observation `prefix_only` (no pair failed, exact-fit reuse did not close) or `writer_refuted`
(a pair failed); retain, do not retry. Exit `1`: invalid input, pin, extraction, schema or review,
not a verdict; malformed CLI exits `2`.

## Evidence versus assertions and limits

The fixture asserts online conditions: analysis counts, closure facts, counters, scan ranks,
watermark, feed/audit reconciliation and reopen/drain. Those belong to the fixture and its exit
status; a nonzero test exit invalidates the run even if a report line exists. Offline review checks
compact JSON within 4 MiB, raw pin, schema/non-qualifying flags, protocol digest, fixture digest syntax, 2- or
4-turn order, per-turn facts and clocks, RSS peaks, slot schedule and ACK rules, writer/scheduled
limits and per-pair relative p99, outstanding and intervening deltas. It does not authenticate the
host or prove execution (a pinned synthetic trace can satisfy its checks), open stores, recompute
analyses, rankings or searches, verify the feed audit, reopen or retries, measure real lock
contention, or validate wall-clock truth beyond recorded clocks. A `closed_once` review is synthetic
evidence only: not qualification, promotion, deployment authorization, a field SLO or a source change.
