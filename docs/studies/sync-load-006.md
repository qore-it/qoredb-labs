# L06 — a bounded write-load intervention

## Question and controls

[W05](write-005.md) found durable sync stalls even with audit off. L06 varies
one deliberate source of contention: a separate bounded file writer on the
same scratch filesystem. It does not vary the engine's durability, ACKs,
recovery modes or foreground operation schedule.

- Use W05's 64 MiB seed: 2,048 one-event commits of 32 KiB, 32 entities, and
  seed `0x4155444954202611`. Offer 1,024 four-operation cycles at 4 ms per
  operation. Use the same post-window exact oracle in every cell.
- Cross Scan and AllocatorSnapshot with the competing writer off and on.
  Rotate the four-cell order across four repeats (16 cells). During
  measurement, **neither arm runs audit**. This isolates the injected load;
  it is not maintenance equivalence or a production comparison.
- Prepare a 64 MiB private sidecar on the same filesystem before the clock
  starts, in both arms. On starts at most one overwrite of 256 KiB followed
  by `sync_data` per 8 ms offered slot. The common offered window is
  16.384 s, with 2,048 slots and at most **512 MiB** offered per on cell.
  Skip missed slots rather than issuing catch-up bursts. Do not count
  a flush that completes after the foreground freezes.
- Trace `fsync`/`fdatasync` for all cells. Reconcile authority syncs with
  foreground writes and sidecar syncs with the measured window. Sample
  host pressure and in-flight device I/O at about 100 ms intervals. These
  are shared-host counters, not process-level device attribution. Traced
  results are not pooled with untraced timings.
- The available scratch is **shared XFS**, with no dedicated device or
  writable I/O cgroup supplied. Off means no **injected** competitor, not an
  idle host. The command can be run on an authorized dedicated scratch
  mount with the same controls, but this run cannot stand in for that result.

Only count a pair if both cells complete the same work, pass independent
verification, have complete phase/trace evidence, and the on arm completes
at least **half** its offered sidecar writes within the window. A repeatable
local effect requires a higher durable-write p99 **and** more writes with
a durable phase of at least 100 ms in at least **three of four** pairs of
one mode. Preserve all valid, inconclusive and refused pairs. Even a
positive result would show a deliberate load effect on this host, not
establish the root cause of W05's earlier stalls.

No owner's data, raw-device writes, mount tuning or production policy is
part of this study.

## Reproduction

Use an absolute path to a fresh private scratch directory for `OUT`; create
`work/` and `trace/` inside it. The outer watcher allows 4,900 seconds for
all sixteen cells and their individually bounded phases. Do not reuse an
authority or a source-export directory as work space.

```sh
cargo build --release --all-features --locked --offline -p qoredb-cli \
  --bin qoredb-audit-study --bin qoredb-write-evidence
DEVICE=$(findmnt -nr -o MAJ:MIN -T "$OUT/work")
target/release/qoredb-write-evidence watch "$OUT/pressure.ndjson" \
  "$DEVICE" 100 4900 -- \
  strace -ff --seccomp-bpf -ttt -T -y -e trace=fsync,fdatasync \
  -o "$OUT/trace/sync" target/release/qoredb-audit-study --sync-load-diagnostic \
  --initial-transactions 2048 --payload-bytes 32768 --entities 32 \
  --paced-cycles 1024 --paced-interval-us 4000 --repeats 4 \
  --max-wall-ms 98488 --max-evidence-bytes 16777216 \
  --seed 0x4155444954202611 --base "$OUT/work" > "$OUT/report.json"
target/release/qoredb-write-evidence inspect-by-span "$OUT/report.json" \
  "$OUT/pressure.ndjson" "$OUT"/trace/sync.* > "$OUT/projection.json"
nu tools/sync-load-assess.nu "$OUT/projection.json" > "$OUT/paired.json"
```

An in-window competing-file sync must be consistent with its completion
receipt under the clock interval established from the authority trace.
The projection reports lower and upper completion counts with 100 µs
edge allowance; it refuses a receipt outside them. Read-back, scratch
initialization, and a flush that finishes after the measured horizon do
not count as delivered intervention work.

## Observed results

The traced run completed all 16 cells on 2026-12-11 on the shared XFS
scratch mount. Its foreground digest matched W05. The oracle and raw
evidence reconciled **65,536 operations**, **16,384 durable writes**,
and **32,776 authority syncs**. Both arms remained audit-off during
measurement. The load-off cells had zero competing writes. The load-on
cells delivered **13,839** credited writes in total (about 3.38 GiB of
user-level write payload, not device bytes).

| Mode | Repeat | Durable-write p99 off / on (ms) | Stalls ≥100 ms off / on | Load writes delivered / 2,048 | Paired result |
|---|---:|---:|---:|---:|---|
| Scan | 0 | 60.07 / 104.77 | 1 / 11 | 1,825 | Both increased |
| Scan | 1 | 13.08 / 57.91 | 0 / 1 | 1,903 | Both increased |
| Scan | 2 | 17.87 / 30.00 | 0 / 0 | 2,001 | p99 only |
| Scan | 3 | 55.86 / 71.59 | 3 / 5 | 1,909 | Both increased |
| AllocatorSnapshot | 0 | 31.85 / 39.60 | 0 / 0 | 1,998 | p99 only |
| AllocatorSnapshot | 1 | 35.10 / 55.73 | 1 / 2 | 1,921 | Both increased |
| AllocatorSnapshot | 2 | 10.93 / 24.40 | 1 / 4 | 339 | Insufficient delivery |
| AllocatorSnapshot | 3 | 62.99 / 65.43 | 1 / 3 | 1,943 | Both increased |

The injected writer met the preregistered local effect rule for **Scan
(3/4)**, not for **AllocatorSnapshot (2/3 admissible, with one
insufficient-delivery pair)**. Seven pairs admitted the intended load
contrast. This is evidence that contention can reproduce the joint
p99/stall effect on this shared mount in Scan. It is not a recovery-mode
ranking or evidence that a particular device caused W05's stalls.

### Offline checks and corrections

- The original runner report marked `unique_cell_names` false because it
  treated reused arm names across different repeats as duplicates. The
  corrected check uses `(repeat, cell)`. A separate reconciliation
  verified all sixteen identities and rotated orders; no measured rows or
  other controls changed, and no cell was rerun.
- One sample interval had a decreasing block-device write-millisecond
  counter. The projection omitted only that interval's write-time delta
  and retained the monotonic clocks, PSI and sampled in-flight I/O.
- The writer's raw completion count uses its **nominal offer horizon**.
  Two cells had one traced sync apiece that finished after this horizon
  but before the slower measured foreground ended. Receipt validation
  now uses the nominal cutoff; credited delivery uses the earlier of
  that cutoff and the foreground terminal, including trace uncertainty.
  The prior whole-foreground projection is retained for inspection.

**Decision:** retain both modes and the existing durability and audit
defaults. The scoped load effect makes storage contention a concrete
condition to test on a dedicated volume. It does not establish the
production latency envelope. The [representative rehearsal](../import-rehearsal.md)
still needs an approved export and physical placement.

### Evidence

`/tmp/opencode/qoredb-l06.lqfoEY/sync-load-006-evidence.tar.gz` holds the
frozen protocol, original reports, both accounting projections, all 16 raw
operation traces, syscall traces and pressure samples. No owner data is
included. This is local scratch, not a durable archive.

| Artifact | SHA-256 |
|---|---|
| Original runner report | `60c6ec06f0b3649a39e5b91866f3b88b7ec444ae7effc7aa6a673c7b61e63e10` |
| Reconciled report | `568e4ae6887d3148ddfa24594585604f3c3c7c43e1c76078ec189b79a022f8e9` |
| Final trace and pressure projection | `cb14963677cdbbb39cf0577d4adcb9ebc36c692b16d49d2a8bf8bb9184268a74` |
| Paired assessment | `20fedd5fcf9d50988c58e9aa4633ab9f29f8614b51f0d8b16eca5023cab0eb1` |
| Local archive | `edba4dbefcf3bce7493a2f3944cdc2483b9a2b4c9ff73f1abb9e0cfd81745547` |
