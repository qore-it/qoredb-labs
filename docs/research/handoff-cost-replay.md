# Replaying the byte-boundary cost falsifier

[Decision protocol](handoff-cost-protocol.md)

This is a Labs-only falsifier, not an operator mode, product option or field
SLO. The ignored release test
`service::maintenance::handoff_lab::stress::paired_cost` runs the correctness
matrix and timed comparison; `verify-handoff-cost` reviews its retained trace
without opening a store. Read the protocol before running. Keep every result,
including a refutation or first failure.

## Build and identify

Run from the Labs root. These commands are identical in Nushell and Bash:

```sh
cargo build --locked --offline --release -p qoredb-goals --bin qoredb-goals
cargo test --locked --offline --release -p qoredb --lib --no-run --message-format json
```

From the second command's JSON output, use the unique `compiler-artifact` for
target `qoredb` with `profile.test: true` and a non-null `executable` as
`LAB_TEST`. Do not substitute `target/release/qoredb` or a debug test binary.
Do not rebuild `LAB_TEST` in place while a run is active.

Keep independent SHA-256 pins for the full raw log, extracted report,
`LAB_TEST`, the protocol file and the verifier binary. The report's
`fixture_sha256` is the hash of `/proc/self/exe`; require it to match the
independent `LAB_TEST` pin. Require `protocol_sha256` to match the independent
protocol-file pin, and ensure the verifier embeds that same file.

## Run

Use a fresh, short, absolute path under an owned `0700` parent on a disposable
Linux volume, outside both checkouts. Keep the raw log, report and pins there.
Point `TMPDIR` at a fresh private subdirectory so the fixture's temporary
stores stay in that private area. Do not reuse a work path or run comparisons
concurrently.

Run the test executable directly under a wall-clock bound. Substitute its
path for `LAB_TEST`. This Linux command is identical in Nushell and Bash:

```sh
timeout -k 10s 480s LAB_TEST --ignored --exact service::maintenance::handoff_lab::stress::paired_cost --nocapture --test-threads 1
```

Keep stdout as the full raw log and save stderr separately. The fixture's
internal 60 s waits do not bound the whole test. Require exit zero **and**
exactly one passed test. Preserve any failure or timeout; never retry for
a better result.

The fixture's fixed schedule is:

1. All 18 correctness cases: three shapes, delta `-1`, `0`, `+1`, refresh
   false and true. Stop on the first mismatch.
2. Timed `dense256` delta `+1`: control (`refresh=false`) first, then refresh.
   If this pair fails, stop and report the two timed arms.
3. Only if that pair survives, timed `dense256` delta `0`: refresh first, then
   control. Never rerun to select favourable tails or discard a failed pair.

## Extract and verify

From the full raw log, select lines beginning exactly `QOREDB_COST ` (a space).
There must be exactly one complete matching line. Strip that prefix and
the final LF. Save the JSON bytes unchanged, **without a trailing LF**. Reject
zero or multiple matches and any extra bytes. Never use
`QOREDB_COST_COUNTERS`, `QOREDB_COST_ARM`, `QOREDB_COST_PUBLICATION`, matrix
lines or a partial/truncated line. Keep the report pin independent of the log.

Run the offline review from Labs; this command is identical in Nushell and
Bash:

```sh
target/release/qoredb-goals verify-handoff-cost --report REPORT_FILE --sha256 REPORT_PIN --json
```

Exit `0` means `status` is `within_bounds`; exit `3` means `refuted`; exit `1`
means the input, pin, extraction or review was rejected. Malformed CLI syntax
exits `2`. A refuted result is a valid observation: retain it, do not turn it
into a retry. An invalid input is not a verdict.

The verifier checks compact JSON within 4 MiB, the raw pin, schema and
non-qualifying flags, protocol digest, fixture digest syntax, payload and decoded
sizes, all 18 unique matrix cases, timed case order, per-arm counters and
watermarks, the 1,200-slot schedule and ACK/publication order, lane overlap,
writer and scheduled limits, and per-pair relative p99 and outstanding deltas.
A slow control prevents a win. Continuing after the first failed pair
invalidates the trace.

## Limits

Offline review does not authenticate the host or prove the report came from
execution; a pinned synthetic trace can satisfy its checks. It does not open
stores, recompute rankings or searches, verify the feed audit, reopen or
retries, measure real lock contention, or validate wall-clock truth beyond the
recorded clocks. Those online assertions belong to the fixture and its exit
status; a nonzero test exit invalidates the run even if a report line exists.
A `within_bounds` review is synthetic evidence only: not qualification,
promotion, deployment authorization, a field SLO or a source change.
