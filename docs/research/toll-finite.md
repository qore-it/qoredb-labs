# Exact finite games for toll refresh

Control for [Toll](toll-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/toll/finite.rs) with
[`game.rs`](../../crates/goals/tests/toll/finite/game.rs),
[`config.rs`](../../crates/goals/tests/toll/finite/config.rs) and
[`free.rs`](../../crates/goals/tests/toll/finite/free.rs).

## Paid-refill game

Regions have old-input lengths `p_i`; `q_i=ceil(a*p_i)` is the rebuild
requirement (`a=1` or `1/2`). Offers are fixed `d`-subsets (`d=1,2`;
all `d`-subsets of the `m` regions are enumerated). Pending is the
multiset of uncleared offers after a turn, with `|pending|<=H`; `T`
distinct requests arrive one at a time. Caches obey
`0<=z_i<=q_i`, `sum z_i<=Z`.

Before each adversary turn the cache is the resident vector `z`
already held; the initial cache is free (`min_z V_T(empty,z)`).
After seeing the offer the planner publishes any region set, clears
any touched pending requests (full clearing checked against independent
partial enumeration), and selects the next resident cache `z'`. The
charge is

`C` per published region `i`, plus `max(0,q_i-z_i)` for each published
region, plus `max(0,z'_i-base_i)` for each region, where
`base_i=q_i` if published and `base_i=z_i` otherwise. Read sectors
from a publication can be retained free up to `q_i`; for an
unpublished region, prefetch above its resident count costs one per
sector. Dropping cache is free. The recurrence is
`V_0=0`, `V_t(s,z)=max_offer min_action,z' (charge+V_{t-1}(next,z'))`.

The ticket floor checked is `lambda*(T-H)_+` with
`R=max(0,sum q_i-Z-sum_{d-1 largest} q_i)`: for `H>0`,
`lambda=min(C,R/(dH))`, improved to `lambda=C+1` strictly when
`R>(C+1)*dH`; `lambda=0` is allowed at `R=0`. For `H=0`,
`lambda=C+1` if `R>0` else `C`. All arithmetic is integer, comparing
fractions by scaling.

## Paid checks

898 configurations, 3,366 cases: `d=1` 510 and `d=2` 388; `a=1` 473
and `a=1/2` 425; `Z=0` 330 and `Z>0` 568; `H=0,1,2` 294/310/294;
`C=1` 514 and **`C=4` 384**; 374 nonuniform `p` configurations;
`max_pending_states=10`, `max_cache_vectors=10`. Full enumeration made
351,567 action evaluations, 62,631 offer evaluations and 804,580
cache-move evaluations; 9,798 proactive transition moves were included.

**Zero paid ticket violations (0 base-lambda violations) asserted.**
Neighbour coverage: base `R=C*dH` equal/below/above 73/74/57
configurations; strong threshold `R=(C+1)*dH` equal 46 and above-one
34; `H>0,R=0` 138 configurations; 801 cases overall with `R=0`.
For `H=0` there were 69 configurations with `R=0` and 225 with
`R>0`. The floor is not exact: 761 nonzero tight cases, 1,707 slack
cases, 898 `T<=H` zero-left cases (all value 0).

Partial clearing was evaluated on 256 selected configurations / 960
cases / 10,048 clearing options with **0 mismatches** against full
clearing.

## Free-relocation negative control

`free.rs` retains the earlier game where cache can be relocated
between turns with no prefetch charge. This is a negative control, not
a floor: both examples violate the paid-floor formula.

| Game | `t` | Paid value | Free value | Floor |
|---|---:|---:|---:|---:|
| `m=2,d=1,p=[2,3],C=1,Z=2,H=1` | 3 | 5 | 3 | 4 |
| `m=5,d=1,p=[3,3,3,3,3],C=1,Z=3,H=1` | 2 | 4 | 1 | 2 |

The first shows why refills matter: charging for what is fetched changes
the exact value from 3 to 5, restoring the floor. The paid oracle asserts
its own value against the bound for both; the free game fails both
(`free_floor_failures=2`). Do not claim a free-refill floor.

## Examples and falsifier

* Tight paid: `m=1,d=1,p=[1],a=1,C=1,Z=0,H=0,T=1` value 2, bound 2.
* Slack paid: `m=1,d=1,p=[1],a=1,C=1,Z=0,H=1,T=2` value 2, bound 1.
* Cheaper primitive: `m=1,d=1,p=[3],a=1,C=1,Z=0,H=0,T=1` has paid
  value 4 and bound 2; charging only `C` per publication without
  reading old input gives 1, below the transferred bound.

## Limits

Small synthetic minimax DP, not hardware timing, weekly rate,
qualification or deployment evidence. The grid is exhaustive over its
listed parameter sets only. Values are optimal costs, not a record
of every optimal path.
