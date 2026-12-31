# Rake: repeated cuts compete for the same waiting space

**A single publication per path is too optimistic.** Take 28
visits to each of 3,890,160,000 paths over a week. Even a planner
with hindsight must publish at least **14,421,030,769** path changes
to drain, up from [Shoal](shoal.md)'s 12,967,200,001 necessary
outputs for this schedule. A constructive staggered plan uses
17,019,450,000. These are counts of logical publications, not
commands or a measured service.

[Protocol](rake-protocol.md) · [Price certificate](../../crates/goals/tests/apron/rake.rs) ·
[Finite checks](rake-finite.md) · [Files](tenon.md) · [Replay](tenon-replay.md)

## Why promotion can increase writes

Give each leaf a distinguished minimum and position, plus `b−1`
unordered slots. Start from [Pitch](pitch.md)'s full target, `d−1`
full intermediate leaves, and a singleton at distance `d`. At most
`v=b−1` new names arrive strictly between the target's original
smallest and second smallest. A single publication admits `k`
of them. Keep the leaf identities and responsibilities fixed.

* The target retains its minimum and replaces `k` residual members.
* Each subsequent leaf receives `k` new members, all smaller than
  its previous minimum. One becomes the pivot. The other `k−1`
  **and that previous minimum** enter the residuals. This replaces
  `k` residuals or fills `k` empty slots at the destination. Each
  intermediate sends on `k` of its own largest old members.
* Thus `(d+1)k+d` distinct records change. Retain all unchanged
  slots and place each demotion in the vacated or newly filled
  slot. This attains the count. For `p` publications across the
  path, the pivot term becomes `dp`. A duplicate-minimum layout
  instead changes `(d+1)k` membership slots and `d` **keys**,
  not another `d` full records.

The conditions matter. A member above the old maximum can pass
straight through. A left carry can promote the incoming member
without changing a target residual. Neither counterexample occurs
in this rightward burst. The [small check](rake-finite.md) tested
45 layouts, 171 ordered batch partitions and 45 births. This is
not a theorem about relabeling physical pages or mixing changes
across paths into one protected write.

## Put a different price on each backlog checkpoint

Use `T=108,924,480,000` fresh names and `H=15,560,640,000` pending
after each arrival. This hot capacity is for already protected
decisions awaiting archiving, **not** the eight-position recovery
budget. Use `M=1801 floor(T/(1801v))` working paths in `v` complete
rounds of `M` visits each, one per path in fixed cyclic order.
Every round contains whole frames with 1,351/450 scope proportions.
[Fret](fret.md) supplies at least this many full paths per scope.
Any leftover names fill other paths after the cycles. Give their
publication fees away for the lower bound, not their ordinary record
changes. Even if the last cyclic groups drain during those extra
arrivals, advancing them to the final cyclic tick cannot increase
pending work or charged publications.

Price a publication at `Q=10⁹` and a pending name at the end of
round `j` at `wⱼ≥0`. Ignore intra-round peaks for this lower bound.
For each path, an output can clear all pending visits for one fee.
Any schedule paying to clear only a subset can clear the rest as
well without using more space or publications. For a partition of
the path's visits, publish each group at its last visit to minimize
weighted waiting. With `D[0]=0`, the minimum combined fee is

```
D[e] = min over i<e of D[i] + Q + Σ(j=i+1…e−1) (j−i)wⱼ
publications ≥ ceil((M D[v] − H Σwⱼ) / Q).
```

For the final-hot-day control also permit an unpaid suffix from
`i+1` through `v` with wait including round `v`. Use the minimum
over all endpoints and the drained option. The total charged wait
over all paths cannot exceed `H Σwⱼ`. This proves the bound for
**any** nonnegative price vector. The generator raises prices on
overfull cuts of the cheapest partition and reduces them elsewhere.
Its convergence is not assumed. The report retains every integer
vector. A separate forward recurrence verifies its objective and
the preceding integer. Exhausting 762 partitions checked the two
recurrences through eight visits. The previous area floor remains
available: use the stronger bound, never their sum.

## Feasible scheduling control

For period `l`, assign phases `0…l−1` cyclically in path order.
Flush a path when its visit number plus phase is divisible by `l`,
then drain the rest at the end. Before the first flush its real age
is no larger than that of a preloaded periodic path. Partway through
a round, the processed prefix and unprocessed suffix each contain
complete phase cycles and at most one incomplete cycle. Therefore
`ceil(M(l−1)/2)+2(l−1)²` bounds the pending count after every visit.
Only use periods whose bound fits `H`. Compare also clearing every
`1+floor(H/M)` visits synchronously. These schedules pay for the
final partial groups but not physical verification time.

| Visits | Paths | Shoal drain | Weighted drain | Weighted with final day | Constructed drain |
|---:|---:|---:|---:|---:|---:|
| 7 | 15,560,640,000 | 38,901,600,001 | 44,088,453,558 | 33,712,506,707 | 62,242,560,000 |
| 14 | 7,780,320,000 | 23,340,960,001 | 26,182,061,479 | 19,944,783,449 | 33,066,360,000 |
| 28 | 3,890,160,000 | 12,967,200,001 | 14,421,030,769 | 10,963,809,601 | 17,019,450,000 |
| 38 | 2,866,431,978 | 9,834,852,952 | 10,860,725,424 | 8,235,563,766 | 12,508,066,812 |

At 38 visits there are 64,836 other names. The weighted drain
bound improved on the aggregate area test at all 61 widths.
Do not infer optimality of the vector, access latency or uninterrupted
archival capacity. A different destination rule or a shared physical
output can break the link from these counts to [cost](apron.md).
