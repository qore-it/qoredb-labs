# Always test with other processes running

The intended machine often does unrelated work. **Every new
performance, timed recovery and capacity comparison needs both
conditions below.** This includes the control, not just a proposed
improvement. It applies at all scales. Correctness-only checks,
models and historical protocol replays do not become performance
evidence by passing. Do not change a frozen release plan or pool
new observations with an older panel.

1. **Low contention.** Declare the baseline thresholds and observation
   interval before the run. Measure the actual host. With no injected
   work, label a normal shared machine *ambient*, not idle. If the
   thresholds fail or counters are missing, preserve the result as
   ambient and withhold the low-contention claim.
2. **Concurrent work.** Keep the same database workload and add a
   separately bounded process, or measure authorized everyday
   activity against a declared profile. Specify CPU work, working
   set, storage placement, access and sync pattern, duty cycle and
   limits as applicable. Demonstrate achieved activity **during**
   the foreground window. Process existence or a target rate is
   not a receipt. Check early and late coverage. A synthetic writer
   tests that interference, not the owner's mix of applications.

## Freeze the contrast

Use the same build, data, cache policy, resources, arrival schedule,
durability, maintenance, fault checks, recovery and observer on both
sides. Repeat in both orders. Keep other builds, unrelated test jobs
and cleanup out of the measured interval. Leave normal applications
running: do not pause, kill, inspect their contents, change priorities,
drop caches or tune the machine. No root access, private traces,
raw-device writes or unapproved field work. If no safe second
condition can run, say exactly which evidence is missing.

Use a common monotonic clock or a checked clock mapping. Record:

* Host CPU utilization and pressure, foreground runtime and scheduler
  wait where available, available memory, memory pressure, dirty
  pages and writeback. Measure the actual scratch device's operations,
  time, outstanding requests and I/O pressure. Report sampling gaps,
  counter resets and unavailable sources. Aggregate counters cannot
  identify which other process did work.
* Planned and achieved competing work, missed offers and actual
  overlap. Keep clocks for scheduled requests, issuance, replies,
  stalls, queue depth, background debt and recovery phases including
  final sync. Do not move the start of a delayed request.
* Per-condition throughput, tail latency, deadlines, peak queues,
  resource use, refusal and restore checks. Retain negative and
  insufficient-delivery rows. Compare matched pairs in each order;
  never average away a failed busy run. Apply the original gates
  separately, without a special background-load allowance.

No process names, command lines, tokens, application data or machine
identifiers belong in public reports. A controlled effect is local
to the defined profile. Temporal overlap alone does not assign cause.
Before an operating claim, require both valid host conditions and
an owner-reviewed representative workload on the intended placement.

Prior evidence: [W05](studies/write-005.md) saw long sync waits
without audit. [L06](studies/sync-load-006.md) varied a co-resident
writer and verified completed work. [Basin](research/basin.md)
showed why a final count and occasional queue samples are insufficient.

For an earlier rejection, check the [historical decision review](research/host-retrospective.md).
Do not retire a correct design solely on an uncontrolled ranking.
Do not erase the failed observation or waive independent blockers.
