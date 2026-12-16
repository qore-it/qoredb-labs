# Larger physical units or fewer wake-ups? `bench-extent`

This benchmark changes how the same authenticated coded pieces
are stored and scheduled. It does **not** increase the logical
partition size. It compares grouping against batching individual
files, not only against a timer per file.

Nushell and Bash, with fresh work directories:

```sh
target/release/qoredb-goals bench-extent --bin target/release/qoredb --work ./extent32 --profile periodic --rounds 64 --small-bytes 512 --extent-ranges 32 --batch 2 --lanes 2 --ranges 32
target/release/qoredb-goals bench-extent --bin target/release/qoredb --work ./extent8 --profile periodic --rounds 64 --small-bytes 512 --extent-ranges 8 --batch 8 --lanes 2 --ranges 32 --seed-package ./extent32/package --order reverse
target/release/qoredb-goals bench-extent --bin target/release/qoredb --work ./trickle --profile periodic --rounds 64 --small-bytes 512 --extent-ranges 32 --batch 2 --lanes 2 --ranges 32 --backlog 1 --seed-package ./extent32/package
```

Use only trusted binaries, generated seeds and disposable storage.
The runner hides directories, **damages a file and deletes assigned
pieces**. Never use an operating store or tier. The comparison
deadline is 15 minutes.

## Inputs

Use the [placement workloads](placement-benchmark.md#workload) and
the [backlog protocol](window-benchmark.md#timing-and-evidence).
`--backlog 1` permits no accumulation. Otherwise deliberately stage
at most that many ranges with transfers paused, including a short
last group. Default: the full backlog. Keep the logical and storage
identities fixed with `--seed-package` when comparing runs.

* `--extent-ranges E` (default 16, 2–256) caps ranges per physical
  extent. `--batch B` (default min(4, floor(256/E))) caps extents
  per turn. Require E × B ≤ 256 so the individual-file control
  can request the same logical work. `--lanes L` (default min(4,B))
  accepts 1–min(8,B).
* `--ranges` bounds logical ranges per offline repair and paged
  catalog replay. Default max(32,E), maximum 256, at least the
  smaller of E and backlog. Never round a page up silently.
* `--policy` selects `balanced`, `online` or `window` (default).
  `--scrub-ms` selects 1–25 ms between turns (default 2). `--order
  reverse` reverses layout construction, the live policies, ordered
  losses and which copy exercises foreground traffic first.
* `--tier-work`, `--budget` and `--protection-ms` have the
  [window comparison](window-benchmark.md) meanings. Changing a
  projection does not change a check or the production contract.

## Independent evidence

1. Verify the same compact, independently compressed and planned
   controls. Regenerate each assignment and half-shard length from
   those bytes. Group only within the visible backlog, never beyond
   E or the encoded ceiling. Require every observed transfer to end
   at a complete boundary. Compare live and offline census, maximum
   publication size, accumulated work and actual protection delay.
2. Derive the expected `.qex` name and every slice **without consulting
   the operator's offsets**. Reject unexpected or aliased files.
   Interleave systematic pieces, check zero padding, re-encode all
   parity, check every range and frame and demand the same manifest,
   slot assignments and link matrix as the single-file control.
3. On both layouts read every external position before and after
   recovery and under all six paired outages. Include any dictionary
   anchor. Require the same actual shard bytes; grouped records must
   charge 76 more proof bytes per lookup. Rebuild every target group
   with each other group withheld. Verify every page, file count,
   physical allocation and donor charge. A short page may not split
   the next file. Reinspect the inventory after each repair.
4. Choose the piece with the **largest file-to-piece ratio** and
   flip its first byte in both layouts. Require a failed independent
   inspection, then exactly one physical replacement and read-back.
   Verify the entire file, intact neighbours and the complete
   inventory again. This is a worst-case fault, not a fault rate.
5. Run each live policy below on all twelve ordered losses. Use the
   same [mixed workload and cold rebind checks](scrub-benchmark.md#inputs-and-controls)
   with automatic work on and off. Each service gets a private copy
   of the closed catalog. `progress_during_mixed` counts observed
   advances, not thread presence. A single long turn can overlap the
   work but publish its counters only after the sample.

| Policy | Files | Physical units per turn | Lanes |
|---|---|---:|---:|
| `single` | individual | 1 | 1 |
| `serial-batch` | individual | E × B | 1 |
| `batch` | individual | E × B | L |
| `extent` | grouped | B | 1 |
| `parallel` | grouped | B | L |

At L=1 omit duplicate policies. These are caps: a short backlog can
give the grouped arms **more** turns. Report actual work, including
`max_live_lanes` (workers dispatched), `max_batch_bytes`, `scrub_us`
(elapsed worker-turn time, excluding interval pauses), and the upper
bound from open until the observed `waiting` phase. No assumptions
about simultaneous device requests or independent machines.

## Projections

Normalize by actual external logical bytes. Include the extra 64-byte
route wrapper and 76 bytes per proof, visits during growth, cold
opens, bounded replay, point reads and page-aligned repair. Keep
the [separate and combined assumptions](scrub-benchmark.md#price-and-deadlines)
distinct. The grouped model uses one store header per turn, a route
at each sweep boundary, and the measured number of records. The
targeted return requires one companion. `rescheduled_shared_bps`
uses the audit time left after replacement; no overlap credit
changes logical verification or the direct repair-link limit.

For cadence, price a repeated sample with one interval per turn.
Report the worker sets needed with only the timer, with the measured
mean busy time over the twelve rebuilds, and with the slowest.
Divide by the repair window at 80% utilization, rounding up, and
multiply sets by the dispatched lanes for the lane estimate.
The independent, combined and rescheduled bandwidth screens also
reserve 20% on **both** the shared and direct budgets. These are
planning sensitivities, not claims that more workers scale linearly.

`report.json` (`qoredb-goals/bench-extent/v1`) and `--json` retain
the two layout runs and `comparison.extents` with the physical,
damage and per-policy observations. A failed comparison withholds
the result. `passed` means the checks agreed. It does not require
a positive cost saving, acceptable delay or multi-PB qualification.
See [the measured limits](verification.md#coded-extents-and-parallel-repair--2026-12-16).
