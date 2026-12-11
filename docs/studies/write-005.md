# W05 — durable write stalls with and without audit

## Question and limits

[A04](audit-004.md) placed the longest observed queue delays inside earlier
durable writes. Its small syscall control did not trace those long writes.
W05 asks whether a long durable phase is spent in authority sync calls and
whether a similar stall occurs with no concurrent audit work.

- Use the same 64 MiB seed and 1,024-operation-cycle workload as A04:
  2,048 seed transactions, 32 KiB per transaction, 32 entities, a 4 ms
  offer interval, and at most 32 rows per audit page with an 8 ms cadence.
  Keep the same seed, exact oracle, immediate two-phase commits and ACKs.
- Run inline, separate, and **audit off** in both recovery modes, for
  three repeats (18 cells). Rotate the three placement groups each repeat,
  reversing mode order within a group on odd repeats. Off starts no audit
  worker or page during measurement; the same post-window oracle still runs.
  A no-audit cell cannot qualify or serve as an equivalent-maintenance win.
- Run all six arms under the same `strace` settings, tracing only `fsync`
  and `fdatasync` with fd paths and wall timestamps. Do not pool any of these
  p99s with the untraced A04 matrix. The process phase ceiling is 98,488 ms,
  applied separately to seeding, foreground, and the oracle.
- Place each cell in a fresh private directory on the same disposable Linux
  scratch mount. Record mount identity, device counters and host I/O/CPU
  pressure at about 100 ms intervals. There is no approved dedicated device
  or writable cgroup; the shared host and device are **not** isolated.
- Define a stall as a foreground backend durable-write phase of at least
  **100 ms**, regardless of audit placement. Bind authority sync calls to
  ordered foreground writes using actual write start/return spans and
  co-sampled window clocks. Require successful complete sync evidence and
  clock agreement before assigning sync time to an individual write. Pairing
  uses the two authority sync calls of this profile; unexpected counts,
  unmatched calls and clock drift withhold attribution rather than filling
  gaps. The wall/monotonic alignment allowance is 2 ms at each window edge;
  allow 50 µs for trace/timestamp containment.
- Report sync wall time per stalled write and pressure in the buckets that
  overlap its sync interval. Pressure and block counters include other host
  work. They are not process I/O, and a sync syscall's elapsed time does not
  distinguish device service, kernel writeback and scheduling.

An observed stalled write with audit off rules out audit as a **necessary**
condition for that observation, not as a possible contributor elsewhere.
Absence of such a stall in this finite sample does not establish the opposite.
No traced p99 qualifies a production policy, no durability is weakened, and
no owner's data is used.

## Run and reconcile

Use a newly created private scratch directory for `OUT`, with `work/` and
`trace/` directories inside it. Resolve the device from the **actual** work
directory, not from a hard-coded device name:

```sh
cargo build --release --all-features --locked --offline -p qoredb-cli \
  --bin qoredb-audit-study --bin qoredb-write-evidence
DEVICE=$(findmnt -nr -o MAJ:MIN -T "$OUT/work")
target/release/qoredb-write-evidence watch "$OUT/pressure.ndjson" \
  "$DEVICE" 100 5500 -- \
  strace -ff --seccomp-bpf -ttt -T -y -e trace=fsync,fdatasync \
  -o "$OUT/trace/sync" target/release/qoredb-audit-study --write-diagnostic \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 1024 --paced-interval-us 4000 --audit-rows 32 \
  --audit-interval-us 8000 --repeats 3 --max-wall-ms 98488 \
  --max-evidence-bytes 16777216 --seed 0x4155444954202611 \
  --base "$OUT/work" > "$OUT/report.json"
target/release/qoredb-write-evidence inspect "$OUT/report.json" \
  "$OUT/pressure.ndjson" "$OUT"/trace/sync.* > "$OUT/write-evidence.json"
```

The watcher launches exactly one bounded command, reserves its log without
overwriting, and records monotonic and Unix sample stamps. Inspection
reconciles raw client operation order, counts, ACKs, timing arithmetic and
p99 before aligning the sync pairs. An incomplete join produces a diagnostic
report with a reason and exit 3; a malformed input exits 1. Neither status is
an admission decision for the audit or product gate.

## Observed results

All **18 traced cells** completed on 2026-12-11: **73,728** foreground
operations, including **18,432** durable writes. Every cell matched the
independent oracle at head 3,072. All six audit-off cells ran zero audit
pages during measurement and had all 3,072 transactions unverified at the
window end. The diagnostic report is explicitly not promotable.

| Recovery mode | Audit placement | Stalls ≥100 ms, by repeat | Longest durable write |
|---|---|---|---:|
| Scan | Inline | 9 / 0 / 0 | 149 ms |
| Scan | Separate | 15 / 6 / 0 | 1,021 ms |
| Scan | Off | 5 / 0 / 1 | 516 ms |
| AllocatorSnapshot | Inline | 12 / 0 / 0 | 373 ms |
| AllocatorSnapshot | Separate | 2 / 6 / 2 | 799 ms |
| AllocatorSnapshot | Off | 3 / 4 / 0 | 1,443 ms |

### Trace attribution

The predeclared two-sync check admitted all nine AllocatorSnapshot cells and
withheld attribution for all nine Scan cells: each had **2,049**, not 2,048,
in-window authority sync calls. The original projection and refusal are
retained. An independent **secondary** `inspect-by-span` analysis, run on
the saved traces, assigned every call to a unique write under a common
allowed clock offset:

- All **36,873** sync calls were mapped. Scan had one write with a third
  call at sequence **2,820** in every repeat and placement. None of those
  writes met the 100 ms stall threshold. In each, the sum of sync durations
  exceeded the elapsed durable phase: not all of the traced work belonged
  to that phase. The trace does not identify why the extra call occurred.
- For secondary attribution, subtract time that could have been outside the
  durable phase (including timestamp allowance) from the sync total for
  each write. On that conservative bound, **64 of 65** stalled writes spent
  at least **90%** of their durable phase in authority sync calls.
- **13 stalls** occurred with audit off, across four of its six cells.
  The longest was **1.443 s** with AllocatorSnapshot and audit off: at
  least **1.442 s** of its durable phase was in sync calls. A host I/O
  pressure sample during the stall reported full pressure around **43%**.
  There were 6,560 pressure samples, with a longest gap of 119 ms.

```sh
target/release/qoredb-write-evidence inspect-by-span "$OUT/report.json" \
  "$OUT/pressure.ndjson" "$OUT"/trace/sync.* > "$OUT/write-evidence.by-span.json"
```

**Decision:** audit was not necessary for a stall on this host. The result
points to sync latency as the immediate performance target; it does not
establish whether the underlying cause was device contention, writeback,
or scheduling, and does not show audit is irrelevant to other workloads.
Keep durability, recovery defaults and audit placement unchanged. A
dedicated or controlled-load volume is needed to separate those causes.
The [L06 load intervention](sync-load-006.md) deliberately varies a
competing file writer while keeping foreground work and durability fixed.

### Evidence

Local archive:
`/tmp/opencode/qoredb-w05.oUVfNY/write-005-evidence.tar.gz`. It contains the
frozen protocol, all 18 operation traces, raw syscall and pressure traces,
both projections, and the captured projection source. It is scratch
storage, not a durable archive.

| Artifact | SHA-256 |
|---|---|
| Traced run report | `e33df7a7d22026e32a906df3d9ccb1d19a2aca3de51c3075fbc9dc9d162d6849` |
| Pressure samples | `7dddae03b9f30e6b5f07e81c5c222be3ff2aa4d5067866ef9ad37d9d83f71c6b` |
| Predeclared two-sync projection | `626cf19446dee47b43ef874029d74d66506659f9092325d75493d9f4f155f8b4` |
| Secondary span projection | `92a8f9e29d130c04de30a6a18b347fd09a376ce1dbbd097cf30b617454bb4` |
| Evidence archive | `c6ca956bd38871e03a42f5333067a850cda813c564ca8d53a2a16380eb607041` |
