# Repair and verify while serving: `bench-scrub`

Can a replacement also do useful physical scrub work? Check a real
service against the **same empty target group, same withheld group
and same immutable objects** with background work off. Separately
measure offline group repair followed by an independent full scrub.
Compare equal-rate accounting with moving the separate work later.
Never turn a completed replacement into a completed logical audit.

Nushell and Bash, from a release build:

```sh
target/release/qoredb-goals bench-scrub --bin target/release/qoredb --work ./paired --profile periodic --rounds 64 --small-bytes 512 --ranges 16
target/release/qoredb-goals bench-scrub --bin target/release/qoredb --work ./late --profile periodic --rounds 64 --small-bytes 512 --ranges 16 --seed-package ./paired/package --return-after-s 2246400 --order reverse
target/release/qoredb-goals bench-scrub --bin target/release/qoredb --work ./partial --profile periodic --rounds 64 --small-bytes 512 --ranges 16 --seed-package ./paired/package --failure-at-s 648000 --checked-ranges 16 --json
```

Use a trusted operator and fresh disposable storage. **The benchmark
removes assigned files, hides directories and kills a serving process.**
Never point it at operational storage. As in [bench-window](window-benchmark.md),
the seed must be a generated six-position package. Compare the seed,
request fingerprint and sealed manifest; a fresh seed changes lengths
and assignments. The run deadline is 15 minutes.

## Inputs and controls

Use the [placement workload](placement-benchmark.md#workload) flags,
`--budget`, `--tier-work`, `--backlog` and `--protection-ms` as for
`bench-window`. `--ranges` bounds the offline repair, scrub and catalog
replay pages, not the number of objects. Use `--policy balanced`,
`online` or `window` (default). `--scrub-ms` defaults to 2 and accepts
1–25 for the benchmark. The operator permits longer intervals.

1. Reproduce the planned packing controls, placement, bounded replay,
   healthy reads, all six paired outages and all twelve ordered group
   rebuilds. After **each** rebuild, independently inspect the four
   assigned files, run a complete offline scrub and recheck the files.
   Charge every page, slot, read, write, verification and rejection.
2. For each ordered loss use two byte-identical closed catalog copies.
   Expose empty target slots and hide both directories of the other
   group. One service has transfers paused and no scrub; the other
   runs [automatic repair](coded-tier.md#automatic-scrubbing). With
   `--order reverse`, reverse the ordered-loss sequence for these live
   probes and run automatic before parked instead of parked first.
   Do not count the synthetic file setup as repaired bytes.
3. On both copies, offer 64 historical points against concurrent
   commits, including a revision. Require measured overlap. Check a
   two-event atomic write, an intervening-insert conflict and exact
   retry, a successful guarded transaction, original request replay,
   old cuts, ordered ranges, independently ranked scan results and
   a writable fork invisible on main. Acknowledge one stream page and
   leave another unacknowledged. Record progression during this mix;
   do not assume every individual request overlapped a repair step.
4. Require the automatic pass to stop in `waiting` with zero verified
   coverage. Restore the held pair and explicitly admit it to
   maintenance. Verify its assigned role and the first companion in
   role order, then verify all four actual pieces. The serving mask
   must remain degraded. Reopen both catalogs normally. Recheck
   the entire grown main feed and logical audit, guard decisions,
   both branches' answers, pending redelivery and final stream drain.
5. In an additional ordered loss (target 0, held 1), kill after
   `waiting`. Require a fresh complete **three-group** check before
   return. No durable certificate is inferred from an earlier bind.

`report.json` and `--json` use `qoredb-goals/bench-scrub/v1`.
`runs[0]` retains the original placement and separate control.
`comparison.scrub` contains the per-outage observations, interruption,
rates and cadence. A failed check withholds the comparison. `passed`
means the observations agreed, not that a deployment fits.

## Price and deadlines

Let H be the sum of rounded half lengths. A clean replacement reads
2H, writes H and reads back H. A separate scrub reads 4H. The combined
pass checks both donors against regenerated pieces and checks the
new target on read-back. A **healthy** return still reads 2H: the held
piece and a helper. Thus the measured incident uses **6H instead of
8H** in body traffic. If the service dies after the first phase and
restarts still degraded, add 3H for the fresh check. Damage on return
is a different case; never assume those two reads suffice.

The model scales by actual external logical payload, excluding the
hot tail and extra functional probe commits. Foreground terms come
from the common [packing budget](packing-benchmark.md#try-a-different-budget),
not the duration of the mixed test. Keep the independent catalog
replay and partial-cut allowance. The following catalog charges are
explicit modeling inputs, **not filesystem I/O measurements**:

* Each single-range step pays its 332-byte proof record and a 57-byte
  store header. Charge the full route (268 B plus the placement
  wrapper) at the start and end of each phase. The volatile cursor
  and rolling fingerprint have no durable byte credit or write.
* For a cold service start include two half reads for the first and
  last objects, four proofs and sixteen route visits. Charge another
  such start after interruption. For each offline command include
  three route visits and two headers, a record per range and one
  boundary record for each continuation.

`--failure-at-s` offsets the incident from the start of the audit
period (default zero). `--checked-ranges` prices an earlier complete
physical check of that many leading ranges (default zero, less than
the range count, requiring time before the incident). This is a
**sensitivity assumption**, not a receipt. `--return-after-s` is
relative to failure, defaulting to the repair period. These inputs
do not make the local runner wait for days.

* `equal_rate_*` spreads replacement work across the repair period
  and physical audit work across the audit period. Include prior work
  even if a combined pass rechecks it. `prefix_sensitivity_model_only`
  varies paid prefixes without assigning them timestamps. A byte
  screen alone cannot demonstrate that the time windows line up.
* `rescheduled_*` first checks the prior prefix can fit before
  failure. Reserve the entire repair window for replacement. A
  separate full scan can start after both replacement and handback.
  A combined return needs only the targeted check. The stronger
  `independent_split` control can scan the three survivors **after**
  offline repair but **before** handback, then run a targeted return.
  An interrupted automatic sweep also owes that three-group scan.
  Bound both total post-repair traffic over the remaining audit time
  and return-only traffic over the shorter window. Use the greater
  of these and the earlier phase rates, plus the fixed foreground
  and independent replay. Zero remaining time fails. Keep the direct
  replacement link test. `latest_return_after_s` is the latest viable
  handback under this fluid bandwidth model only.
* `cadence` separately counts the projected ranges. A lane can do at
  most one immediate step and one more per interval even with **zero**
  execution time. Also report a sensitivity using the slowest observed
  mean step time. No binary implements that many independent lanes.
  A bandwidth fit does not imply a service deadline, independent
  channels, headroom or multi-PB qualification.

See the [measured trade-offs](verification.md#automatic-coded-scrubbing--2026-12-16).
