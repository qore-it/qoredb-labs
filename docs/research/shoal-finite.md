# Finite shoal waiting-area checks

Labs `bff20b5b`, 2026-12-30. Independent control for
[Shoal](shoal-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/shoal_price/finite.rs).

## Model

Each of `T` arrivals has one shard. At its arrival boundary the planner may
emit any number of single-shard groups of at most `b` front members. After
handling an arrival the front has at most `H` unplaced names. Only first
outputs are charged; no rewrite, staging, readback or choice fee is added.
`drain=true` requires final front zero; `drain=false` permits up to `H` names
withheld. A name flushed at tick `t` after arrival `a` occupies the front for
`t-a` boundaries; an end-pending name occupies it for `T-a+1`. Thus area
`A = sum(post-handling front size)` equals group wait plus pending wait.
Exhaustive checks verify this action accounting on every cyclic witness.

## Area floor for cyclic arrivals

Tick `i` (1-based) goes to shard `(i-1) mod M`.
For `k` distinct names of one shard flushed together, arrivals differ by at
least `M`, so wait is at least `M*k*(k-1)/2` name-ticks. For `r` pending names
at the end, distinct arrival ticks give wait at least `r*(r+1)/2`. Hence
`A <= H*T`, and more strongly `A <= sum_{i=1}^{T-1[drain]} min(H,i)`. The
floor `area::outputs(T,H,M,b,drain)` tests balanced groups and pending
choice against that available area under ideal free staging. A shard
receives at most `ceil(T/M)` names and each untouched active shard
leaves at least one pending. Every exact plan
satisfies the floor inequality, so the floor never exceeds the exact optimum.
The floor is not always tight: cyclic timing can force an output before a
partner arrives.

## Counts

Cyclic grid: `T=1..10`, `H=0..4`, `M=1..4`, `b=1..4`, both endings = 1,600
cases. Clustered: `T=4..9`, `M=2..3`, contiguous runs `2..3`, `H=1..3`,
`b=1..3`, both endings = 432 cases. Skew: hot shard 0 with every sixth
arrival on another shard, `T=4..9`, `M=2..3`, `H=1..3`, `b=1..3`, both = 216
cases. Exhaustive all schedules: `M=2`, `T<=7`; `M=3`, `T<=5`; `H<=3`,
`b<=3`, both = 617 shard schedules and 14,808 DP cases.

| Family | Cases | Floor = exact | Floor gap (max) | Fullest = exact | Fullest gap (max) | Direct = exact | Direct gap (max) |
|---|---:|---:|---:|---:|---:|---:|---:|
| Cyclic | 1,600 | 1,361 | 239 (2) | 1,429 | 171 (2) | 994 | 606 (5) |
| Clustered | 432 | — | — | 421 | 11 (1) | 158 | 274 (5) |
| Skew | 216 | — | — | 192 | 24 (2) | 78 | 138 (4) |
| Exhaustive all | 14,808 | — | — | 13,846 | 962 (3) | 8,366 | 6,442 (4) |

Other controls on the 1,600 cyclic witnesses: 5,782 group-wait bound checks,
1,600 pending-wait bounds, 1,600 action/area checks, zero violations;
1,097 cases reached capacity, 1,113 empty the front before the final
tick, 640 allowed-withheld cases remain, 544 equal the full `H` withheld
bound, maximum withheld 4.

Causal rules use no future information. **Fullest-shard** flushes
`min(b,count)` from the shard with the largest current count (lowest index on
a tie), repeating only while the front exceeds `H`. **Direct** flushes the
arriving name alone whenever the front exceeds `H`. Both are valid plans, so
exact optimum is never above either; on the exhaustive family the fullest
rule is usually even optimal, while direct frequently loses batches.

## Concrete schedules (DP witnesses)

Groups are `[tick, shard, size, wait]`.

| Name | Shards | `M,H,b,drain` | Offline | Floor | Fullest | Direct | Area | Group / pending wait | Withheld | Groups |
|---|---|---|---:|---:|---:|---:|---:|---:|---:|---|
| cyclic gap withheld | `[0,1,0,1,0]` | `2,1,2,false` | 3 | 2 | 3 | 4 | 4 | 2 / 2 | 1 | `[2,1,1,0],[3,0,2,2],[5,0,1,0]` |
| cyclic gap drain | `[0,1,0,1,0]` | `2,1,2,true` | 4 | 3 | 4 | 5 | 2 | 2 / 0 | 0 | `[2,1,1,0],[3,0,2,2],[4,1,1,0],[5,0,1,0]` |
| exhausted front | `[0,1,0,1]` | `2,1,2,true` | 3 | 3 | 3 | 4 | 2 | 2 / 0 | 0 | `[2,1,1,0],[3,0,2,2],[4,1,1,0]` |
| clustered blocks | `[0,0,0,1,1,1]` | `2,2,2,false` | 2 | — | 2 | 4 | 7 | 2 / 5 | 2 | `[2,0,2,1],[5,1,2,1]` |
| skew hot | `[0,0,0,0,0,1,0,0]` | `3,2,2,false` | 3 | — | 3 | 6 | 8 | 4 / 4 | 2 | `[2,0,2,1],[4,0,2,1],[7,0,2,2]` |
| final `H` withheld | `[0,1,0]` | `2,2,2,false` | 1 | — | 1 | 1 | 3 | 0 / 3 | 2 | `[1,0,1,0]` |

The withheld cyclic case shows why the floor is only a lower bound: its
minimum area allocation uses two size-2 groups plus one pending name, but at
`H=1` the front cannot keep both matching pairs; exact DP needs three outputs.
The drain rows show the final withheld name paid as one extra output.
The exhausted-front row empties the front at tick 3 and drains the last name
at tick 4. The last row demonstrates an allowed final `H=2` withheld plan
(its early single output is one deterministic tie-broken optimal witness).

## Limits

This is a small synthetic control, not a weekly arrival forecast, hardware
measurement, qualification or deployment authorization. It assumes a serial
trusted planner, first outputs only, atomic boundary choices, single-shard
groups up to `b`, and no hidden staging or rewrite credit. Area accounting
uses histories only; it does not establish that a real page route exists.
Finite ranges above bound the exhaustive claim; cyclic floor comparison is
only inside the stated grid, and non-cyclic floor cells are not evaluated.
Tie-breaking selects one optimal witness, not a unique action history.

[Combined replay and checks](shoal-replay.md).
