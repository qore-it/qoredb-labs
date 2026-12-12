# Locality 005: frozen predicate-placement screen

**Decision:** when does moving an exact empty-range check to the pointer
owner save more than the extra work on writes, forks and recovery? Is
a compact per-predicate record a distinct architecture or a layout of
an ordinary transactionally maintained index?

Use the [Dependency 004](dependency-004.md) private path: the caller
cannot legally guess a target before the pointer resolves. Use the same
post-invocation cut, exact validation and durable closure in all arms.
Study a closed set of predicates, not arbitrary queries. No training,
storage provisioning, timing or product qualification.

## Crossover before implementation

Let `R` be conditional reads and `W` already-formed write groups in a
window. Each local decision can save at most one four-tick hop versus
exact forwarding. Let `P` be extra read probes, `U` extra synchronous
write work, `S` extra resident transfer units at the pointer owner and
`H` windows of use spanning one move and one repair. A necessary strict
cost win is:

```
H (4R − P − U) > 2S
R/W > (U/W + 2S/(HW)) / (4 − P/R)
```

Only use the ratio when `4 > P/R`. Equality is not a win. For example,
one affected batch sending one delta and changing three counters at a
four-tick coordination price costs `1 + 1 + 3 + 4 = 9` extra ticks.
Even with no renewal cost or extra probes it needs **more than 2.25**
reads per write group. A remote validation round would spend the saving
again. Keep the read and write queues in the comparison.

## Common semantics

One domain with a parent and a private fork. Preserve logical identity,
branch, current-cut and permission checks across ownership changes.
The pointer selects one of `[0,4)`, `[2,6)`, `[4,8)`, `[0,8)`. A successful
empty test publishes an outcome outside these ranges. Every affecting
write changes a conflict stamp, even when a later decision in the same
group undoes its effect. Readers validate the real pointer and predicate;
current membership cannot stand in for historical visibility.

Assume a trusted, fenced commit service. It atomically orders the
source changes, index deltas, exact retry outcomes and a complete
coverage watermark. Validation and decision are indivisible. A local
authority must reject a gap, stale generation, wrong scope or lost
coverage. An unaffected batch may reuse a root only with positive
proof from that same service. No asynchronous catch-up masquerading as
current. Count the dependency on this service; do not claim to have
implemented distributed commit.

## Four alternatives

1. **Forward:** P sends the resolved request directly to the source D.
   Give D an exact indexed lookup and allow its validation to use the
   common commit step. No new state at P.
2. **Co-locate:** put the eight covered current key slots at P, not
   the entire history. Give it the same exact lookup. Compare freely
   routed writes against writes that must still involve D.
3. **Indexed:** compile each range into a non-overlapping cover of
   adjacent tiles, split only at internal registered endpoints. Share
   identical tiles across predicates. Each tile maintains a live count
   and last touch. Enumerate **all 64 layouts** (2 × 2 × 2 × 8),
   including shared elementary tiles and one record per whole range.
4. **Summary:** maintain a count and last touch directly per registered
   range. Compare to the best feasible index, not just the elementary
   layout. Require agreement with the unsplit indexed variant, including
   work, if they have the same dependencies.

Use the same before/after changes, batching and eligibility for a
shared tile or a summary. Check every layout against replay of the
original events. Test non-empty ranges and holes, a transient phantom,
an effective-time correction, private divergence, pointer changes,
lost ACK, rejected or incomplete updates, a stale owner at the same
cut and loss of the local authority. Restore only from complete
independent state, or refuse. Do not shorten history or raise the
eight-decision local recovery bound.

## Workload and prices

One window has four alternating parent/fork write groups. Each arrives
as **two already ordered decisions**, insert then delete the same key;
both remain in history. Follow each group by `r = 1, 2, 4, 8` reads on
that branch. Rotate ranges continuously in the listed order, or always
select the widest range. Maintain all four registered predicates in
both mixes. Healthy screen reads see an empty endpoint. The conflicting
and failing cases are separate correctness tests, never cheap ACKs.

- Use key sequences `edge = [0,6,1,7]`, `overlap = [2,4,3,5]`,
  `outside = [8,9,8,9]`. The outside keys stay at D. Both branches
  begin empty and share the initial placement. Charge each privately
  changed tile or key slot once more for the divergent copy. Reuse
  that state in subsequent windows.
- Compare `H = 1, 16`, freely routed vs anchored writes, and an extra
  coordination cost `b = 0, 4` per affected distributed group (complete
  overlap versus one serialized hop). These 192 cells are conditional
  scenarios, not samples of a workload distribution.
- Four ticks per hop. The common read cost is 20 ticks locally, 24
  forwarded. Add one tick per tile probed beyond the first. Check
  the branch head at validation; an unchanged head avoids a rescan.
  Check intervening changes explicitly in the safety tests.
- Each prepared write **group** costs 20 common ticks. Price work per
  offer, not per decision; the input grouping is identical for all
  designs. An anchored co-located group crossing back to D costs `b`
  plus four 64-byte units per mutation (eight per affected group).
  A freely routed co-located group has no extra write charge. An
  affected projection at P costs `b`, one coverage update, one 64-byte
  delta per distinct changed key, and one update per distinct touched
  tile. One tick per unit or update. Empty net changes still carry
  the last mutation. Charge disjoint coverage proof to the common fence.
- Count resident state at P in 64-byte transfer units: four per hot
  primary slot or one per index record, plus private copies as above.
  Charge one verified transfer per unit for each of a move and a repair.
  The base history, backing replicas, pointer directory and publication
  fence are common. This optimistic charge does not price arbitrary
  rebuilding, downtime or a cold-history scan.

## Decision rule

Replay one serial lane at 24 ticks per offer over the full horizon.
Require correct outcomes, total work **including** the two transfers
at most 90% of the horizon capacity, and healthy foreground peak
offer-to-completion at most 32 ticks. Report queue waits and end debt.
Budget transfers as reserved capacity, not foreground pauses. Price
faults as recovery work and show separate refusal/repair behavior;
no tail claim during an outage. Select the lowest total work among
passing layouts, then lowest peak and lowest layout number.

Stop on a missed dependency, loss of coverage, unauthorized visibility,
or a false retry. Do not pursue locality in a regime if maintenance
consumes its saving. If a conventional index implements the same
summary at equal or lower cost, retain it as the control and change
the architecture question. No encoding tweak or larger fixture.
