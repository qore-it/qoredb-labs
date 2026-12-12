# Catalog recovery with a fixed active tail

**Decision:** can the current single decision catalog serve a correct pinned
read after a crash without work proportional to cold history? The two-unit
proof counted payload opens, not catalog work.

## Frozen test

- Use 16, 256 and 1,024 cold transactions per mode. Each adds a distinct
  version, index entries and a retry identity, but no application payload.
  Fork each clean prefix for three fresh cells. In every cell the acknowledged
  tail is one identical two-fragment transaction with small non-empty payloads.
  Keep a 1 MiB catalog cache, immediate two-phase commit and filesystem
  placement fixed.
- **Clean:** close after the tail commit. **Dirty:** abort the writer after
  the same commit. **Forced repair:** after the tail commit, write the same
  committed application metadata in one additional two-phase catalog
  transaction with quick-repair recording disabled, then abort. This
  deliberately withholds the final allocator checkpoint without corrupting
  committed data or changing the logical head or receipt.
- Count catalog bytes, calls and syncs at the file-backend boundary, separately
  at open and at the first correct pinned lookup. Forward to the actual file
  backend including locks. These are backend-request bytes, not physical device
  reads or counts of distinct pages. Save readiness time descriptively; the
  OS cache and shared scratch placement are uncontrolled. No full audit is
  included in readiness.
- Admit a cell only if the retained counts and both tail fragments agree,
  the prior cut cannot see the tail, and the repair path matches its input:
  no full repair on clean opens; full repair on dirty Scan, no full repair
  on dirty AllocatorSnapshot; full repair on both forced controls. A normal
  open must read zero payload fragments. The first lookup verifies the two
  published fragments before returning.
- Screen each path against **256 KiB** of catalog reads through readiness
  and at most **2×** growth from the smallest to the largest cold prefix.
  These are an engineering work budget and a growth check, not owner SLOs.
  Report every path separately. A miss is a design result, not a failed
  correctness test. Even a pass is not proof of a total-history-independent
  bound at multi-PB scale.

Stop after this contrast. If full repair grows with cold metadata, keep it
explicitly separate from fast readiness and test a bounded metadata recovery
design before increasing payload. A packed payload unit only addresses file
fan-out, not a growing catalog repair.

```sh
ulimit -c 0
QOREDB_CATALOG_STUDY_FULL=1 cargo test --release -p qoredb --locked --offline \
  --lib two_unit::catalog_study::catalog_recovery_work -- --exact --nocapture
```

The regular test uses an eight-transaction prefix to check the controls;
the command above runs the frozen contrast.

## Observed work

All 18 cells admitted. Every open read zero payload fragments and the
first lookup read both tail fragments. The retained application payload
was 19 bytes in every cell; the largest pre-open catalog was about
0.9–1.2 MB, depending on the path.

| Mode and start | Catalog bytes through readiness, 16 / 256 / 1,024 cold transactions | Full repair | Work screen |
|---|---:|---|---|
| Scan, clean | 49,481 / 57,673 / 57,673 | No | Pass |
| AllocatorSnapshot, clean | 49,481 / 57,673 / 57,673 | No | Pass |
| AllocatorSnapshot, dirty | 49,481 / 57,673 / 57,673 | No | Pass |
| Scan, dirty | 82,249 / 250,185 / 700,745 | Yes | Refuted |
| Scan, forced | 86,345 / 254,281 / 704,841 | Yes | Refuted |
| AllocatorSnapshot, forced | 86,345 / 254,281 / 704,841 | Yes | Refuted |

The admitted fast paths took 2.3–5.8 ms through the first checked lookup.
Full-repair paths took 8.0–13.8 ms, but read roughly 8× as much at the
largest cold prefix as at the smallest. A valid allocator checkpoint is
therefore a promising local readiness path, not a guarantee that recovery
is bounded. Do not switch defaults from this test: it did not measure
steady commit costs, actual power loss, or a large-catalog readiness SLO.

Keep the single decision catalog as the local reference. Treat full
repair as a distinct operation, and test a durable catalog checkpoint
with a bounded replay tail before relying on bounded crash readiness.
The opt-in `two_unit::open_without_full_repair` path refuses with
`FullRepairRequired` rather than entering that repair. Refusal is not
readiness, and the [payload-pack experiment](packed-unit.md) does not
speed up catalog recovery. The small automatic test checks that admission
on separate copies, so it does not mutate the measured inputs.
