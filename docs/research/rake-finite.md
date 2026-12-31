# Finite Rake controls

Labs `aac957d4`, 2026-12-31. Independent small controls for
[Rake](rake-protocol.md). Source:
[`rake_finite.rs`](../../crates/goals/tests/apron/rake_finite.rs),
[`grouped.rs`](../../crates/goals/tests/apron/rake_finite/grouped.rs) and
[`cold.rs`](../../crates/goals/tests/apron/rake_finite/cold.rs).

These are synthetic finite controls, not a weekly forecast, a tightness
proof, hardware timing, qualification, promotion or deployment evidence.

## Grouped promoted records

Each leaf has `b` physical slots in arbitrary order, one promoted
`(minimum, ordinal)` record and unordered residuals. A changed record is a
promoted record whose minimum or ordinal changes, or a residual record not
shared with the previous image under free residual reordering. The layout
is target full, `d-1` full intermediates and a singleton at distance `d`.
Right-going carries move the maximum right; all new names lie strictly
between the target's original smallest and second-smallest names.

Grid: `b=2..6`, `d=1..3`, `1<=k<=b-1` gives **45 rows**. Every row
changes exactly `(d+1)*k+d` records: `(d+1)*k` residuals and `d` promoted
records. Stale residual cleanup identities total `d*k`; free slots fall
from `b-1` to `b-1-k`. Each row exposes its exact `row`, `id`, promoted
identity pairs, cleanup identities and free-slot counts.

* 45 grouped layouts passed, including reversed/unsorted slots.
* 171 arbitrary batch-composition checks passed. A partition into `p`
  nonempty batches changes `(d+1)*k+d*p` in total, each batch of size `c`
  changing `(d+1)*c+d`; the grouped single batch is always minimal.
* 45 birth controls passed: a pass-incoming birth creates the right
  singleton without changing prior leaves, then the batch attains the same
  table and cleanup counts.
* 15 left-going controls (`k=1`) change `2d`, not the right formula
  `2d+1`: for `b=4,d=2`, promoted 2 and residual 2 change (total 4,
  cleanup 1), versus right 5. A left vacancy/tie is therefore a distinct
  control, not an instance of the right-going count.
* Excluded new names above the target maximum but below the next cut
  change 2 records instead of 3 at `d=1` for every `b=2..6`; `k=0` is a
  no-op and `k>=b` exceeds the singleton capacity.

## Exhaustive cold-output schedules

Cyclic arrivals visit `M` paths for `v` visits each (`T=Mv`). At a tick,
one name arrives, then an arbitrary subset of any path's pending names may
be flushed, charging one output for each path that removes names; the
group cap is `v`. The post-arrival front is at most `H`. `drain=true`
requires zero at the end; `drain=false` leaves up to `H` names free. The
independent DP enumerates every encoded pending vector and every
componentwise-feasible post vector at every tick.

Grid: `M=1..3`, `v=1..4`, `H=0..5`, both endings = **144 cases** (72
drain, 72 no-drain). `area::outputs(T,H,M,v,drain)` is the Shoal area
floor; fullest-path and direct causal flushes are constructive upper
controls.

| Control | Equal | Gap | Max gap |
|---|---:|---:|---:|
| Shoal area floor | 120 | 24 | 1 |
| Fullest-path causal | 124 | 20 | 1 |
| Direct causal | 82 | 62 | 6 |

Clairvoyance cannot finish with `M` outputs in **33** drain cases
(examples: `M=2,v=2,H=1` opt 3, `M=2,v=2,H=0` opt 4, `M=3,v=2,H=1`
opt 5; maximum excess over `M` is 9 at `M=3,v=4,H=0`).

For drain and integer weights `q=1..6, w=0..12`, all **5,616** checks of

```
M * min_partition sum_groups (q + w*k*(k-1)/2) - w*(v-1)*H <= q*opt
```

passed, with 2,154 tight and maximum slack 177. Of the 3,365 nonnegative
left sides, every ceiling `ceil(lhs/q)` is at most `opt`. This is a
verified necessary inequality on this small grid, not a claim of general
tightness.

## Limits

Record counts are logical membership changes, not transfer commands,
file writes or grouping discounts. Slot layouts and name values are
synthetic; the grouped grid is finite and the left/excluded cases are
explicit counterexamples only. The cold model counts first outputs with a
serial trusted planner and arbitrary subset batching; it omits reordering
fees, page routes and steady-state weekly totals. Boundary-price checks
apply only to drain cases in the stated small grid.
