# Span 028 — share an order, not the uncertainty

Freeze before implementation. [Workload](span-plan.json) ·
[bound](span-bound.json) · [Capacity 027](capacity-027.md).
Generated falsifier only. No external data, promotion or claim of
independent sites.

## Architecture admission

Three sites, one missing, majority decision, strict domain order.
Keep eight logical positions of combined uncertain or replay work,
not eight manifests. [Origin](origin-015.md) gives eight guaranteed
positions per independent wave even with three lanes at each site.
Four- and eight-position useful budgets at 100 MB/s with 20% spare
are 60,416 and 120,832 ns. If the earlier fastest 12,065 µs mean ACK
were all a nonoverlappable cycle it would take 799 positions or
100 such waves. **It is not a measured lower bound on a new design.**
Even free staging cannot hide a crossing that exceeds the cycle.
Enumerate the indistinguishable one-lost-site cases, including a
dangerous nine-position threshold. Keep 1,000 and 500 B sensitivities.

Allow predicted positions but not predicted confirmation
([Belfast §§3.2, 4.8](https://www.usenix.org/system/files/osdi25-bhat.pdf)).
Separate abandonable candidacy and journal choice
([DSQL §5.1.1](https://arxiv.org/html/2607.13276v2)), not snapshot
isolation. Allow deterministic order within a batch
([Quirinus §4](https://arxiv.org/html/2611.05882v1)), but not a
predeclared substitute for interactive input
([Tiga Appendix F](https://arxiv.org/html/2509.05759v1)). Keep
majority read fences; do not invent a free local reader lease.

Contrast a conditional **Log** with the same speculative application,
immutable commands, staged data, grouped installation and protected
order as **Span**. The distinguishing cost is a durable, directly
installable covering index at each voting replica. Predict fewer
re-executed commands on loss after learning but before serving sync,
not greater publication width. Compare to synchronous command
acceptance with the checked suffix and grouped learner at widths
four and eight. Keep learning durable before ACK. No predictor if
even free per-case selection misses the absolute budget.

## Timed cases

Use one sealed Domain prefix through 24 with its process losses,
branches, conflicts, held pages and stalled subscriber. Restore each
cell privately. Remove voter zero, prove refusal with a single
survivor. Run the same grouped nonvoter and ledger audit workers,
including the initial 24 positions owed. Do not weaken election or
publish a projection merely because its files exist.

One producer offers pairs independently of replies. Each pair
invokes eight actual transactions at a common authorized cut;
two consecutive Domain four-write cohorts, all inputs available.
This changes the second cohort's base from Capacity; never use
this packing rule for a dependent client. **Four** closes two
ordinary cohorts, paying the first serving flush before the next
vote. **Eight** closes one eight-position ordered cohort. **Log**
and **Span** prepare privately before the small acceptance and
learning calls. The decision timer starts only after preparation;
also measure preparation, start-to-ACK, due-to-ACK, proposer and
voter work, transport bytes, reads, flush, repair and end-to-end
drain. Never infer service capacity from decision time alone.

After each pair fully consume the two original sets of probes
and feeds, at the recorded intermediate and strict-current cuts,
then flush the checked voter tails. Require exact historical,
ranked, range and subscription answers. All arms retain individual
receipts and positions. Drain, switch membership, write with a donor
offline, resume the old pages and feed, fence an old term, test
policy and erase, capture and restore each package. Reconstruct
opaque transactions on a separate authority and retry every one.
Use an independent scalar replay of the mixed answers as well.

Three repeats, order slow to fast, reverse, then middle/slow/fast.
Rotate Four/Eight/Log/Span by one place after every matched set.
Finish with the long case. Keep overload. Require **all eight**
ACKs within 40 ms of the pair's due time, drain by N periods and
at most 80% occupancy separately on the foreground, repair and
busiest audit lanes. Record per-arm and free-choice successes.
Charge excess frame bytes, file allocation and transfer separately.
Use the existing fleet sensitivities at 2, 10 and 50 PB; this does
not measure power-loss durability, usable topology or fleet cost.

## Challenge the boundary

For both prepared designs, make a private client observe a real
prior result **before** obtaining one of two caller choices. Keep
the common history identical up to that input. Test a conflict
across the fourth/fifth boundary, abort receipts, and read-only
decisions. Kill a process after preparation, after acceptance and
after logical application before physical flush. Remove each of
the three voter directories in turn on isolated copies. Recover
on the other two, not from the desired result. Preparation alone
must not authorize a head, feed or retry. A lost reply may not
permit changed content. Check all selected positions, majority
read exclusion, current authorization and reopen again.

Reject stale parent, stale term, mixed or incomplete material,
wrong receipt, hidden demand, uncharged debt and attempts to treat
more than eight positions as one uncertain decision. Time actual
verification and any recovery fallback. Stop refinement if the
distinguishing case fails, or the measured decision alone still
excludes useful capacity. Retain the conditional log's equivalent
optimizations rather than claiming novelty for shared order.
