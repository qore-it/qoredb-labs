# A04 — where mixed-workload tails accrue

## Question and controls

[A03](audit-003.md) found complete verification in every separate-worker cell
but large, inconsistent foreground tails. Is the tail in backend durable
commit, before the product call, or in one of the read paths? Does a longer
window still meet the audit debt guard?

In the three A03 separate-worker cells with p99 above 500 ms, the largest
gaps between successive operation returns (1,319 ms, 443 ms and 657 ms) ended
at a write return. The old trace cannot distinguish time inside those writes
from a delay before they started.

- Use **64 MiB** synthetic seed history (2,048 one-event transactions, 32 KiB
  payloads, 32 entities). Offer **1,024** four-operation cycles, one operation
  every 4 ms, for a nominal 16.384 s of offers (over five times A03's window).
  Use the same fixed fixture seed, page budget (32 rows, at least 8 ms between
  starts), serialized writer, and four rotated repeats of Scan and
  AllocatorSnapshot crossed with inline and separate audit.
- Keep CPU and filesystem settings common across arms. Run cells and control
  experiments serially, record the host profile, and do not claim cache or
  device isolation. A single-host stall seen inside a phase is attribution to
  that elapsed phase, not proof of the scheduler or kernel cause.
- Record offer, product-call start and return, and p99 for each client class.
  Attribute write service separately to backend writer acquisition and
  durable commit. The latter includes backend work and sync elapsed time, not
  a direct `fsync` counter. Any separate syscall tracing is diagnostic only
  and must not replace untraced p99 samples.
- Record the window-end unverified count and age of the oldest unverified
  transaction. Sample the audit cursor around operations to retain the
  highest observed age and longest gap between samples. Age starts at
  successful acknowledgement for new work and the initial publication
  epoch for seeded debt; it is not application event time. The largest
  sample is a lower bound on the true maximum, not continuous monitoring.
- Keep the same write ACKs, exact per-operation checks and independent
  post-window oracle as A03. Admit no capped or partial evidence. End debt
  must be at most eight transactions and no greater in the candidate than in
  its inline comparator. Peak debt may grow at most 128 beyond the initial
  debt. Add a **2,000 ms maximum sampled age** for both arms: roughly four
  times the nominal 8 ms × 64-page initial audit ramp, not a production SLO.
  Supporting the separate lane requires a p99 gain of at least **20%** in
  every admissible pair and a complete admissible matrix. Disallow gains
  bought by missing verification or incomparable work.

No default durability, audit placement or storage policy changes on the basis
of an unranked observation. No owner dataset, volume qualification or
production claim is part of this study.

## Reproduction

Use release binaries and a fresh scratch directory. The 98,488 ms phase
allowance is applied separately to seeding, the foreground window, and the
oracle. It is not a product latency bound.

```sh
cargo build --release --all-features --locked --offline \
  -p qoredb-cli -p qoredb-goals --bin qoredb-audit-study --bin qoredb-audit-gate
# OUT names an existing disposable directory created for this study.
target/release/qoredb-audit-study --initial-transactions 2048 \
  --payload-bytes 32768 --entities 32 --paced-cycles 1024 \
  --paced-interval-us 4000 --audit-rows 32 --audit-interval-us 8000 \
  --repeats 4 --max-wall-ms 98488 --max-evidence-bytes 16777216 \
  --seed 0x4155444954202611 --base "$OUT" > "$OUT/report.json"
target/release/qoredb-audit-gate "$OUT/report.json" \
  --max-unverified 8 --max-peak-growth 128 --debt-tolerance 0 \
  --max-sampled-debt-age-ms 2000 --min-p99-gain-permille 200
```

For interpretation, partition the slowest foreground completions into
offer-to-call-start and product-call time. For a long offer-to-start delay,
inspect earlier calls that overlap that wait, not only the delayed call itself.
Audit snapshots can bracket overlapping work but cannot identify every
intervening page or stall. Preserve all outliers and failures.

An independent syscall control, if tracing is available, uses 256 seed
transactions and 48 cycles with one four-cell repeat. Trace only `fsync`
and `fdatasync` on this disposable process. Tabulate successful calls and
durations on the authority in the foreground window, separate from report
latencies. Tracing changes timing, so this control is not ranked or pooled
with the untraced study.

```sh
# DIAG is a separate disposable directory.
strace -ff --seccomp-bpf -ttt -T -y -e trace=fsync,fdatasync -o "$DIAG/sync" \
  target/release/qoredb-audit-study --initial-transactions 256 \
  --payload-bytes 32768 --entities 32 --paced-cycles 48 \
  --paced-interval-us 4000 --audit-rows 32 --audit-interval-us 8000 \
  --repeats 1 --max-wall-ms 45000 --base "$DIAG" > "$DIAG/report.json"
nu tools/audit-syscalls.nu "$DIAG/report.json" "$DIAG"/sync.*
```

## Observed results

The untraced matrix ran on 2026-12-11 on Linux/XFS. All **16 cells** completed
4,096 foreground operations and 1,024 writes each, with no client or audit
errors. The exact oracle passed at head **3,072**. An independent check read
all **65,536** raw operation records and reproduced the per-cell and
per-class p99s, every window-end debt age, the sampled peaks, and the sample
gaps. No trace was capped and no extra audit after the window was credited.

| Recovery mode | Repeat | p99 inline / separate (ms) | End debt inline / separate (tx) | Peak sampled age inline / separate (s) |
|---|---:|---:|---:|---:|
| Scan | 0 | 1,856 / 101 | 287 / 0 | 4.22 / 0.505 |
| Scan | 1 | 804 / 267 | 0 / 0 | 2.56 / 0.505 |
| Scan | 2 | 175 / 117 | 0 / 0 | 2.55 / 0.507 |
| Scan | 3 | 3,751 / 80 | 661 / 0 | 13.27 / 0.508 |
| AllocatorSnapshot | 0 | 4,331 / 9 | 449 / 0 | 9.43 / 0.505 |
| AllocatorSnapshot | 1 | 1,537 / 446 | 224 / 0 | 15.98 / 0.521 |
| AllocatorSnapshot | 2 | 982 / 1,374 | 0 / 0 | 5.13 / 0.506 |
| AllocatorSnapshot | 3 | 71 / 49 | 2 / 0 | 1.17 / 0.507 |

Separate audit reached the committed head and passed the sampled age bound in
every separate cell. Its raw p99 was lower in seven of eight pairs, but
**seven inline baselines were inadmissible**. The one admissible pair showed a
30.9% p99 reduction; it cannot support a matrix-wide gain. The gate returned
`inconclusive` / `keep_incumbent`. A count-only comparison would have admitted
three pairs: the age limit caught two more cases that finished with zero debt.
The longest gap between audit samples was 3.204 s, so a sampled peak is not a
continuous-age guarantee.

As a negative control, a copy of the admissible pair's report
claimed a 1 ns candidate p99 and zero end debt but exceeded the sampled age
limit by 1 ns. The gate refused that pair. This altered copy is not a measured run.

### Where the worst delays occurred

In all **five cells with p99 above one second**, at least **84%** of the
selected p99 sample elapsed while the serialized writer was in preceding
backend durable-commit calls. This is a lower bound: intersect each preceding
product call with the sample's wait, then subtract the maximum time in that
call that could have been outside durable commit.

For example, in AllocatorSnapshot/separate repeat 2, the p99 point read took
**46 µs inside the engine**, after **1.374 s** waiting to start. At least
**1.342 s** of that wait overlapped earlier durable commits, and the longest
write's durable phase was **1.414 s**. Moving audit off the foreground thread
did not remove that bottleneck.

The separate syscall control recorded **96 successful `fdatasync` calls for
48 foreground writes in each cell**. Those calls accounted for roughly
95–97% of the traced cells' total durable-commit wall time. This confirms what
the backend phase includes in the traced control. It does **not** prove that
specific syscall, the device, host load, or the audit worker caused any
untraced stall.

**Decision:** keep the separate audit lane opt-in and both recovery modes
unchanged. Investigate long durable writes and their knock-on queueing on a
controlled volume before tuning the audit schedule for latency. No owner
data was touched. This study did not qualify the then-current 10 TB target
or the [current multi-PB profile](../baseline-multipb.md).

[W05](write-005.md) subsequently traced the full workload and reproduced a
long sync-bound write with audit off on the shared scratch volume.

### Evidence identity

The release binaries and local `audit-004-evidence.tar.gz` bundle are in
`/tmp/opencode/qoredb-a04.qrGnHz/` (scratch, not a durable store). The bundle
contains the frozen protocol, reports, verdicts, all 20 operation traces,
the syscall control, and the reconciliation and focused test logs.

With the evidence paths in `report.json` available,
`nu tools/audit-timeline.nu "$OUT/report.json"` independently reconstructs
the operation and age statistics. Its output matched the archived
reconciliation. Copies with an altered class p99 or peak age were refused.

Workspace formatting, all-target/all-feature Clippy with `-D warnings`,
and **327 tests in each of debug and release** passed. Each build also passed
six engine process-abort scenarios and the CLI repair-admission harness. The
workspace logs are beside the bundle; `final-verification.sha256` records
their hashes.

| Artifact | SHA-256 |
|---|---|
| Frozen protocol | `d2b6040783f200be8b76ce18f9d661bc8e1a53c6f62873bd0d8842e3cb993b22` |
| Release runner | `795eaf82b6f20a668a1ce881f86ca491299238e1f433647a4dae5c9362da559f` |
| Release comparator | `5fc5f60f69d3d8b2b667b077d636d9e8a1365cdaa005e5dbf9e08d7625dd1` |
| Source manifest | `4e9d8756bbfd9c78e831ffc6ed5c7ad9317de968924305a5ad7800b395e42b2a` |
| Untraced report | `fdefce83b784ab25ac80bf0561832b1e9b09c718ef51c0beac9824a38bc3ad7a` |
| Independent trace reconciliation | `58d14d5ebd2ed8c11426f4fb832d537a3d669f1d8a09d459c49426ecd5b4de4f` |
| Age-aware gate verdict | `ff0e894cdd6c4c287843fe13aba9a2be73ad1762aa096f8e2baf58b66655df25` |
| Traced syscall projection | `105b14e8a12ed58bff898a5ac511dca0a5541f8531639d908592125a868fb3de` |
| Evidence bundle | `183e388a6d646f98d0aea165948556bed171b32cb082843ea41665d0c6e8d731` |
