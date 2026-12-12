# A03 — separate audit work without losing coverage

## Decision and isolation boundary

[P02](pilot-002.md#mixed-service-observations) found much larger completion
tails in some 64 MiB cells when the foreground owner performed audit pages
inline. A03 tests a candidate change, not an operating-system QoS claim:
verify the same immutable logical history through one background audit lease
under an explicit cadence. Keep one writer, immediate two-phase commits,
caller-issued pins and checked transactions. No owner data is used.

The reader holds a single in-process lease. It takes a short backend snapshot
per bounded page; it does not retain an old snapshot between pages or hold
the authority open while idle after the writer closes. A committed cut is
verified using the same authority and indexes as the foreground audit, from
one snapshot. A corruption failure poisons the live store; a staged commit
refuses before publication once poison is visible. If poison is observed
around durable publication, the writer reports an uncertain outcome, never
an invented acknowledgement or guaranteed abort.

## Measurement and falsifier

- Compare inline and separate execution of the same bounded audit-page work.
  Present both with the same initial audit debt and publish each resulting
  committed cut. Drive the same deterministic foreground plan on a wall
  clock, measuring completion from offer time. Capture the audit frontier at
  the end of the foreground window, before any cleanup or post-window
  verification. A finished page after that horizon earns no credit.
- Compare both `Scan` and `AllocatorSnapshot`, under the same seed shape,
  payload, allowed cadence, and durability. Use 8 and 64 MiB of initial
  logical history (256 or 2,048 one-event transactions with 32 KiB payloads).
  Follow with 192 cycles of write, pinned latest, range and feed. Offer one
  operation every 4 ms. Audit pages have up to 32 rows and start no closer
  than 8 ms apart. Rotate the four-cell launch order across four repeats.
  In the inline arm, dispatch the earlier eligible audit page or client offer.
  Record launch order and all per-run results, including refusals. No simulated
  power loss, controlled device cache, production SLO or multi-host claim.
- Match every offered and completed operation and the exact final logical
  history before ranking latency. Require end debt of at most **eight
  transactions** and a peak no greater than **initial debt + 128** in both
  arms. The separate arm may finish with **no more debt than inline**.
  Require at least a **20%** foreground p99 reduction in every admissible
  matched pair to support the candidate for a profile. These are local
  pilot criteria, not owner-approved production targets. The larger
  profile is the decision case; the smaller one is a scope check.
- The goal-side check derives debt from the authoritative end sequence
  minus the audited prefix. It must reject faster-but-incomplete work,
  mismatched traces, failed or incomplete oracle checks, and missing or
  unreasonable progress evidence. This check binds local declarations
  and comparisons; hashes do not independently authenticate a runner.

The [runner](../audit-study.md) and [independent comparator](../audit-gate.md)
are separate binaries. Run the profiles serially on a disposable path,
retaining the JSON and the referenced per-operation traces:

```sh
cargo build --release --all-features --locked --offline -p qoredb-cli -p qoredb-goals \
  --bin qoredb-audit-study --bin qoredb-audit-gate
# Run once with SEED_TX=256 (44,984 ms per phase), then with
# SEED_TX=2048 (71,864 ms per phase). OUT is a fresh scratch directory.
target/release/qoredb-audit-study --initial-transactions "$SEED_TX" \
  --payload-bytes 32768 --entities 32 --paced-cycles 192 \
  --paced-interval-us 4000 --audit-rows 32 --audit-interval-us 8000 \
  --repeats 4 --base "$OUT" > "$OUT/audit-$SEED_TX.json"
target/release/qoredb-audit-gate "$OUT/audit-$SEED_TX.json" \
  --max-unverified 8 --max-peak-growth 128 --debt-tolerance 0 \
  --min-p99-gain-permille 200
```

If the lane does not meet the criteria, keep the existing policy rather
than hiding queueing or pushing verification past the window. Results
here can support the next benchmark design, not qualify actual 10 TB
capacity or a production recovery or maintenance policy.

## Observed results

Release matrix run on 2026-12-11.

All **32 release cells** completed 768 foreground operations and 192 commits
each, with zero client or audit errors. Their independent oracles matched the
full feed, request content, ACKs, point/range results and audit totals. The
final head was **448** or **2,240**, depending on the seeded profile. A separate
check read all **24,576** operation records, checked their order and outcomes,
and recomputed all 32 reported p99 values without any capped traces.

**Coverage improved:** the separate worker reached the final head in all
16 of its cells, as did inline audit in 14 of 16. The two inline misses left
139 and 83 unverified transactions, above the eight-transaction bound.
Peak published debt was at most 257 and 2,113 transactions for the two
profiles, within the respective initial-debt-plus-128 limits. No cell
added audit progress between the measured snapshot and the post-stop report.

**Latency did not reliably improve.** The table shows foreground completion
p99 from offered instant to product-call return, in milliseconds. A debt
refusal leaves both raw values visible but excludes the pair from ranking.

| Seed | Recovery mode | Repeat | Inline p99 | Separate p99 | Paired gate |
|---|---|---:|---:|---:|---|
| 8 MiB | Scan | 0 | 12.26 | 9.41 | ≥20% gain |
| 8 MiB | Scan | 1 | 92.69 | 10.18 | ≥20% gain |
| 8 MiB | Scan | 2 | 552.32 | 133.49 | Inline debt 139 |
| 8 MiB | Scan | 3 | 9.46 | 9.04 | Below threshold |
| 8 MiB | AllocatorSnapshot | 0 | 11.75 | 10.13 | Below threshold |
| 8 MiB | AllocatorSnapshot | 1 | 10.61 | 1,354.42 | Regression |
| 8 MiB | AllocatorSnapshot | 2 | 49.61 | 754.60 | Regression |
| 8 MiB | AllocatorSnapshot | 3 | 9.66 | 8.85 | Below threshold |
| 64 MiB | Scan | 0 | 161.14 | 10.64 | ≥20% gain |
| 64 MiB | Scan | 1 | 110.41 | 42.95 | ≥20% gain |
| 64 MiB | Scan | 2 | 308.72 | 140.04 | ≥20% gain |
| 64 MiB | Scan | 3 | 34.26 | 1,262.84 | Regression |
| 64 MiB | AllocatorSnapshot | 0 | 181.67 | 159.12 | Below threshold |
| 64 MiB | AllocatorSnapshot | 1 | 33.68 | 411.56 | Regression |
| 64 MiB | AllocatorSnapshot | 2 | 155.48 | 312.05 | Regression |
| 64 MiB | AllocatorSnapshot | 3 | 435.46 | 9.79 | Inline debt 83 |

Each profile produced seven admissible comparisons. **2/7** met the gain
criterion at 8 MiB and **3/7** did so at 64 MiB. Both full matrices returned
`refuted` / `keep_incumbent` (exit 3). As a control, a copy of a report claiming
a 1 ns candidate p99 but leaving 20 unverified transactions was refused for
debt. The altered copy is not an observed run.

**Decision:** keep the lane opt-in and leave default audit behavior and both
recovery modes unchanged. The four larger Scan repeats show why: three
admissible gains of roughly 55–93% but also a regression from 34 ms to 1.26 s
with zero debt on both sides. This test cannot attribute those tails to the
audit thread, the writer, filesystem stalls or other host load. A stronger
comparison needs longer steady-state windows, debt age as well as count,
and instrumentation that separates write sync, audit work and host contention.
The [A04 trial](audit-004.md) separated durable-commit time from foreground
waiting and tracked debt age in a longer window.
These measurements are single-owner, synthetic local results on XFS with
uncontrolled caches, not a network, device or 10 TB qualification.

## Evidence and verification

- Format and all-target, all-feature Clippy (`-D warnings`) passed.
  **292 debug and 292 release tests** passed, zero failures and zero ignored,
  plus six engine process-abort scenarios and the CLI repair-admission harness
  in both builds.
- Local evidence: `/tmp/opencode/qoredb-a03.4OyzPO/audit-003-evidence.tar.gz`,
  with exact reports, verdicts, all 32 traces, operation reconciliation, and
  build/test logs. This temporary path is not a durable archive. The pinned
  executables are beside the bundle.

| Artifact | SHA-256 |
|---|---|
| Release audit runner | `c5f7f98bd43ca3c90b045f433621ba363c3bdd8f73875eb71cc6276f1928a1dc` |
| Release goal comparator | `49109a9ed172b1bd6d0a9693cb4beae588177c8f33e589fb64f203d21619c857` |
| Source manifest | `8e7513fa5c0add1e6d147ead242f0d610fa78d5b1400b08c3e9da0056753b774` |
| 8 MiB measured report | `60a97c30a5e8c4de5c04cfa44c722df94cd4f475b53d9701cd9e5da42252eeab` |
| 64 MiB measured report | `5aa1c0e02fe50e16efe8afb97609e554391defcd2062f80e9bb26fbf4c7f3d7d` |
| Operation trace manifest | `216c5a67092a97e1c7fda681247c361e58b4e0bbd410b1e7d0519e2710fd8446` |
| Evidence bundle | `61bf078ae308262e5a94f42a7c4d2e0abb384c7c18f891f17cddb1d50a785100` |

No owner data was used. Representative testing still needs the approved
read-only sample or export and mapping, sufficient store and restore capacity,
and declared owner limits in the [current baseline profile](../baseline-multipb.md).
