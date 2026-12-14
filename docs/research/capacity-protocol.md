# Capacity 027 — where does one service run out of room?

Freeze before building or measuring. [Profile](capacity-plan.json) ·
[reference](domain-026.md) · [joint requirements](../baseline-multipb.md).
Generated local falsifier. Keep all misses. No promotion, extrapolated
qualification, real user input or inference of owner limits.

## Model first

Use Domain's Native authority, not the additional projection. The
three Native records in the verified archive used 454.68–465.30 ms
of foreground work per 12 groups. At 20% reserve that suggests
**47.36–48.47 ms** minimum spacing if service stays unchanged. Copy
windows of four positions averaged 35.24–35.70 ms. Paying 38 windows
(six initially owed, 32 new) in 32 periods at 80% suggests
**52.32–52.99 ms**. The earlier 125 ms offer did not distinguish
these possibilities. Extra history and a live subscriber can change
both. Do not extrapolate a throughput ceiling from that mean.

Strong control: Complete quorum, exact ordered validation, grouped
serving, current majority fences, complete transaction replay and
concurrent ledger audits and replacement. Hold its membership,
failure and consistency contract fixed. Compare the observed reader,
decision and repair constraints before changing any implementation.
Use earlier serial and independently installed paths as controls,
not components whose best timings can be added together.

## One history, increasing demand

Use the same backed-up genesis and authenticated prefix for each
isolated cell. Exercise the Domain prefix including the two physical
publisher kills, late tie, conflicts, read-only outcomes, sibling
forks, delete/restore, old page and stalled subscription. Preserve
the active receipt and old policy checks across the whole study.
Copies are isolated and sequential; no authority is elected alongside
its own source. Before the timed test commit either zero or 32 extra
four-position groups. Replay enough to start with exactly 24 **learned**
positions owed by the nonvoter. Never interpret that as the eight
unresolved/recovery positions. Record setup separately.

Use 32 timed groups per cell. Offer at fixed due times from a
separate producer into a queue bounded by the entire offer count.
Do not skip, merge, retry or postpone an arrival when the writer is
late. Count all scheduled-to-ACK, start-to-ACK and due-to-checked
durations. Inability to finish a cell is a failed run, not a smaller
denominator. In addition to the fixed 40 ms ACK screen retain
the nearest-rank p50/p95/p99, queue peak and wait, first and last
quarters, service time and completion after the horizon.

Use the Domain mixed records continuously, not a reset of keys or
timestamps: four decisions, each with four 472-byte writes, three
on the parent, the fourth on alternating siblings. The first six
groups on the global timeline have repeated tails; later values
are higher entropy. The depth comparison thus includes content
history; it is not an isolated cache test. No model training.
Old and latest, effective and exact probes, ranked current and
effective search, an effective range and **all versions of two
keys** must be fully consumed after every group. Keep the previous
three-row client pages. Also follow the parent feed from the last
completed cut on every group. Compare each result and every feed
member with independent replay. Charge assertion and transport
instrumentation separately where possible.

Run each depth × period three times, ascending offered rate,
descending, then a fixed middle-out permutation. Alternate depth
order. Use all cells, no smoothing across a failed rung. While
voter zero is absent measure each install, donor, acceptance and
learning interval; log audit target, verified position and service.
Drain all work, promote only at equality, require the replacement
while a donor is offline, resume the old reader and subscriber,
fence the old term, test policy exclusion and erase/regrant.
Reconcile history, logical bytes, receipts and views after backup
and independent restore. Charge the switch, recovery and restore
separately from foreground capacity. Do not put them outside the
evidence. Track growth in replica frames and observed file allocation
separately from retained logical payload.

## Decision rule

The offer horizon is N periods. Report served B/s using the longer
of horizon and last ACK, and again including background drain.
Report a local deadline fit only if every group is timely and
the complete work drains by the horizon. Report a **reserved**
fit only when that also holds and each of the following uses at
most 80% of the horizon: total serial foreground occupation, summed
repair-window wall times, and the busiest ledger audit service.
These overlapping times are **not** additive. Report the longest
initial sequence of passing rates across all three repeats,
separately by depth, and the fastest isolated fit. A single tail
outlier, a capacity miss and sustained debt are different results.
Test 96 timed groups from the short prefix at the highest contiguous
joint reserved rate and its next faster neighbor. If none or all
fit use the two slowest or fastest respectively. This is a longer
challenge, not an unbounded sustainability claim.

Distinguish queued work from intrinsically late decisions. Compute
the free-write, free-read and free-repair limits on the **observed**
schedule, including the strongest non-oracle case. If historical
service dominates the load-dependent increase, target repeated
history or ranking work, not the disk codec. If repair binds,
compare independently grouped learner materialization with the
existing per-position path. If decision service binds, test its
publication dependency rather than count a shorter queue as a
faster ACK. Freeze the targeted trial after the control, before
changing it. Keep the matching controls and any displaced cost.
No adaptive winner unless it preserves the entire service contract.

Keep the [deployment calculation](capacity-fleet.md) separate. Use
2, 10 and 50 decimal PB in one domain and continuing growth. Identify
storage, rebuild, traffic, compute and cost assumptions and expose
which prices require unavailable placement evidence. Stop local
refinement if the integrated path has no credible route to the
absolute budget. Keep the runnable benchmark for future designs.
