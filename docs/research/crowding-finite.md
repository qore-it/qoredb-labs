# Finite controls for crowding packing and schedules

Post-screen controls for [Crowding](crowding-protocol.md). Source:
[`finite.rs`](../../crates/goals/tests/crowding/finite.rs) with
[`packing.rs`](../../crates/goals/tests/crowding/finite/packing.rs) and
[`schedules.rs`](../../crates/goals/tests/crowding/finite/schedules.rs).
`finite::verify()` returns the read-only JSON report; the parent test wires the
`QOREDB_CROWDING` envelope and protocol hash.

These are exhaustive enumerations on an abstract read-only model, not a proof
for all key distributions, not a hardware measurement and not qualification,
promotion or deployment evidence.

## Packing cuts

Pages have capacity `b`; entries are counted per page. Distinct ordinal
assignments with the same page counts have the same majority property and are
not multiplied. The threshold is `t=floor(3b/2)`; a new entry's fresh page has
`2*fresh>b` when it is a strict majority.

* Single owner, labeled two-page cuts for `b=1..5` and `n=0..2b` old entries:
  320 candidate cuts, 140 feasible, 28 feasible threshold placements,
  **0 majority violations**. Fresh pages include both full (`40`) and
  underfilled (`100`) cuts.
* Adjacent occupancy, minimum fresh-page members just below `t` versus at `t`:
  `b=1`: 1 vs 1 (no non-majority page is possible since the fresh entry alone
  is 1); `b=2`: 1 vs 2; `b=3`: 1 vs 2; `b=4`: 2 vs 3; `b=5`: 2 vs 3.
* One owner-entry below threshold (`n=t-1`) has a counterexample for every
  `b>=2`: `b=2`: old 2, fresh page 1 of 2 (other 2);
  `b=3`: old 3, fresh page 1 of 3 (other 3);
  `b=4`: old 5, fresh page 2 of 4 (other 4);
  `b=5`: old 6, fresh page 2 of 5 (other 5).
* Joint two-owner placements on four labeled pages (each owner at most two
  pages), both owners with `n_a,n_b` in `t..=2b-1` over `b=1..5`:
  8,064 candidate assignments, 1,344 feasible, **0 shared fresh pages,
  0 mixed-owner pages, 0 fresh-majority violations**. Page occurrences were
  3,072 full and 2,304 underfilled. Thus a page cannot serve two such fresh
  owners even with prepacking; the enumeration also shows each used page must
  devote more than half of its slots to that owner.
* At the adjacent boundary `n_a=t-1, n_b=t`: 3,792 candidates, 840 feasible
  assignments and 48 with a shared fresh page. Witnesses occur at `b=3`
  (shared page: 1 member of A and 2 of B; other pages 3 of A and 3 of B) and
  `b=5` (shared: 2 A and 3 B; other pages 5 and 5). One below threshold is
  therefore genuinely tight in this finite grid.
* Exemption control: an owner allowed unlimited selected pages at `b=4`, `t=6`
  old entries can put its fresh entry alone in a page (1 member, `2*1<=4`)
  while old entries occupy two pages. This is only a control; see
  [the price and exemption calculation](crowding.md).

## Fixed-trace schedules

Owners `M=1..5` are visited once in order `0..M-1`, then owners `0..R-1`
receive second offers in the same order, `R=0..=M`, `T=M+R`. The hot front
`H=0..=T` bounds pending names after every action; initially pending is empty.
At each arrival the exact dynamic program enumerates every subset of pending
owners to flush, including proactive flushes, and each selected owner costs
one page and clears that owner's pending names (one or two). `0` violations of
the offline lower `max(0,T-H-min(H,R))` over **125 cases**; the lower was tight
in 63 cases and slack in 62, with maximum gap 3. Zero lower occurred in 55
cases, 35 of which still needed pages (e.g. `M=1,R=1,H=1,T=2`: offline 1,
lower 0). Tight example: `M=1,R=0,H=0,T=1` (offline 1, lower 1).

Terminal drain (flush all remaining pending at the end) had exact value
`T-min(H,R)` in all **125 cases**, 0 violations, and never reduced the free-final
value.

The original lower bound used only the number of first visits
waiting at the boundary. Accounting for the simultaneous need to
leave names pending at the end gives
`T-H-min(H,floor(R/2),floor((T-H)/2))`. This second expression
matched the optimum in **all 125** cases. Clearing less than all
pending names for one charged owner cannot help in this relaxation:
it only removes free space from the front. With free exemptions, 1,762
comparisons checked that excluding repeated owners first minimizes
the remaining cost, both on drain and with a final hot allowance.

## Adaptive arrivals

The adversary chooses an owner with zero pending, at most two arrivals per
owner, for `M=1..5`, `H=0..=M`, `T=1..=2(M-H)` so
`M>=H+ceil(T/2)` guarantees eligible targets. A minimax dynamic program
enumerates every legal target and every flush subset (publication clears one
fresh name here because the target was zero-pending). Over **70 cases**
(maximum `T=10`), the exact value was `max(0,T-H)` with **0 violations**:
53 forced-first-output cases (`T>H`) and 17 free-hot cases (`T<=H`).
Example: `M=1,H=0,T=1` forces 1 output. The condition supplies enough targets,
so adversary choice cannot exceed the planner's exact `T-H` flush count.

## Limits

The packing grid and schedule grids are exhaustive only over the listed
parameters. Page counts do not enumerate distinct ordinal assignments; joint
placements are labeled-page counts. The single-boundary estimate is
not exact offline (62 slack cases); the two-cut and drain formulas are.
Adaptive value is exact on the grid. No key distribution, routing, search,
service cost, hardware timing, weekly rate, qualification, promotion or
deployment claim is made. The model is read-only and synthetic.
