# Finite adversarial game for thin pages

Post-screen control for [Thinnest](thinnest-protocol.md). Source:
[`game.rs`](../../crates/goals/tests/shoal_price/game.rs).

## Exact game

A state is the front after each arrival. An output selects up to `b`
first-output members that share one legal shard; unused front slots (`H`)
are free at the final cut. The adversary chooses any `d`-subset of `M`
shards from the current state, then the planner acts.

* **Immediate**: the arriving name is assigned to one of its `d` shards
  before any output, and held names never move. State counts are per shard.
* **Deferred**: arriving names retain their `d`-subset until flushed. An
  output group is valid when all its members share a common shard. State
  counts are per `d`-subset; removed masks are covered by the minimum
  number of common-shard groups of at most `b` members.

For both games the dynamic program computes `V_r(state)` for `r` remaining
arrivals: adversary maximum over all `d`-subsets, planner minimum over every
output preimage with at most `H` left pending, using `V_0=0`. All partial
and proactive outputs are enumerated; immediate transitions pack removed
names per shard into groups of `b`, while deferred transitions use the exact
group-cover DP. The finite grid is `d=1..3`, `M=d..4` for `d=1` and
`M=d..5` for `d=2,3`, `H=0..3`, `b=1..3`, `T=1..8`: 132 parameter sets,
1,056 cases including `H=0`, `b=1`, `M=d` and `T<=H`.

## Checks and counts

The independent expected immediate value
`ceil((T-H)_+ / min(b, 1+floor(H/(M-d+1))))` matched every computed
immediate game value: 0 mismatches over 66,696 input evaluations,
150,672 assignment evaluations and 133,200 output preimage evaluations.
The deferred game evaluated 209,472 inputs and 661,176 preimages.
Its count lies between the lower and upper bounds built from
`K_lo=min(b,1+floor(dH/(M-d+1)))`,
`L=ceil((T-H)_+/K_lo)` and
`K_hi=min(b,ceil(d(H+1)/M))`, `U=ceil((T-H)_+/K_hi)`:
0 violations of `L <= deferred <= U`, and deferred never exceeded
immediate. Deferred strictly improved on immediate in 83 cases, with
maximum benefit 3 outputs.

## Strict-benefit witness

`M=3, d=2, H=1, b=2, T=3`: immediate value 2 (formula 2), deferred value 1
(bounds `L=U=1`). Step arrays are `[input, groups, held]` for deferred and
`[input, assigned shard, groups, held]` for immediate, with groups
`[shard, size]`.

* Deferred: input `{0,2}` hold 1; input `{0,2}` output `[0,2]` leaving 0;
  input `{0,2}` hold 1. Total 1 output.
* Immediate: input `{0,1}` assign 0 and output `[0,1]`; input `{0,1}`
  assign 0 and output `[0,1]`; input `{0,1}` assign 0 and hold 1. Total 2
  outputs. The first two steps are proactive/partial outputs under the
  deterministic optimal policy; holding names does not improve the value.

## Limits

Small synthetic adversarial DP, not a weekly rate forecast, random-demand
model, hardware timing, qualification or deployment claim. Only first
outputs and one-shard outputs up to `b` are charged; no lookup, movement
after placement, staging, rewrite or real-system cost is modeled. Ties use
deterministic enumeration order, so the witness shows one optimal path, not
the unique one. The exhaustive bounds above delimit the checked finite
claims.
