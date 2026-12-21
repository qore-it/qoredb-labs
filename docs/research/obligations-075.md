# D075 · When should agreement protect inputs instead of outcomes?

**Only one of eight resource profiles favored inputs.** Closing the
transcript before computing the result lets two voters check it privately
while the device protects it. That advantage disappeared when the two
validators could also run in parallel with each other. Giving the outcome
control the same resources matters more than finding another proposer.

**Do not select a production protocol.** The most generous complete
price admitted **18,894 ns** for the protected vote; **18,895 ns** failed.
The fastest earlier [local persistence observation](../verification.md#indexed-outcome-files--2026-12-17)
was 646,641 ns, about 34.2 times that allowance. This is a comparison with
a requirement, not a measured slowdown, a universal device bound or
evidence of power-loss safety. No new device timing was needed.

[Frozen protocol](obligations-protocol.md) · [Plan](obligations-plan.json)
· [Research](obligations-sources.md) · [Replay](obligations-replay.md)
· [Decision](obligations-075.json)

## First falsify the scoring rule

[D074](tournament-074.md) priced a complete joined outcome implementation
and then added expenses for competitors. That made its winner inevitable.
The [new inventory](../../crates/goals/src/convergence/causal/prices/portfolio/inventory.rs)
checks the original 112 rows against source requests, remote transfers,
loss point, reads, probes, caller and budget. It exports no old local,
traversal or serving totals. The [compiler](../../crates/goals/src/tournament/obligations/graph.rs)
chooses operations, not discounts. The [checker](../../crates/goals/src/tournament/obligations/audit.rs)
requires their dependencies and rejects missing or duplicated producers.
The [scheduler](../../crates/goals/src/tournament/obligations/price.rs)
takes the latest prerequisite completion, **sums** CPU on both branches,
and retains seal cadence and support work. No concurrency credit outside
the declared forks.

1. With the historical probes and two serial validations at 100 ns per
   check, both joined control prices reproduced exactly: View 1,568 ns
   spare, Fields 1,502 ns, four joint fits each. The limiting elapsed
   and CPU clocks also matched, not just the verdict.
2. Before enumeration, compare two specified protocols. Both use
   early facts, paid checked shadows, joined input delivery and
   materialized reads. At 200 ns per check with a single validation
   lane, outcomes had 494 ns spare, inputs **missed by 2,183 ns**.
   Allowing only the protected write to proceed independently changed
   inputs to **1,017 ns spare**, with no CPU reduction. The ordering
   reversed and each winner had at least one complete price.
3. At the binding row the input transcript adds 21 ns of transfer,
   32 ns of evidence visits, 1,024 ns of readback and 1,600 ns of
   deterministic validation at predecessor installation. Overlap of
   **2,677 ns** ties outcomes; **2,678 ns** first beats them. Both
   neighbors were checked across the workload. The available overlap
   here is 3,200 ns. The 523 ns advantage is conditional on actually
   getting it.

With two independent validation lanes, the largest removable wait is
one validator time V. Reconstructing the input at handoff already costs
V, before readback or evidence. For otherwise identical routes there
is then no net saving. This is a bound on **this** handoff rule.

## What the search found

Exhaust the frozen product of three agreement objects, three ownership
splits, two readers and five evidence/recovery choices per owner. Remove
eight dead split variants: 450 expressions, **442 recipes**, **150
different operation graphs** per resource profile. Key placement can
change demand without changing the graph. No claim of 442 inventions or
of exhaustion beyond this grammar. No training or proposal feedback.

The six graphs differ from the earlier six even after key renaming and
request permutation. All are now public regressions. Each price must
cover every task, both caller modes and both loss points at the same
service tuple, including steady workloads. **NS values below are spare
time per decision; negative is failure.** Fits count recipes with at
least one price; backup is the subset also covering both primary state
paths paused. Lanes refer to validation, not a smaller quorum.

| ns/check | Lanes | Write overlaps | Outcomes | Inputs | Effects | Fits | Backup | Vote limit ns |
|---:|---:|:---|---:|---:|---:|---:|---:|---:|
| 100 | 1 | No | 2,094 | 217 | −2,550 | 46 | 30 | 18,094 |
| 100 | 1 | Yes | 2,094 | 1,817 | −2,550 | 90 | 48 | 18,094 |
| 100 | 2 | No | 2,894 | 1,017 | −1,750 | 74 | 48 | 18,894 |
| 100 | 2 | Yes | 2,894 | 1,817 | −1,750 | 100 | 48 | 18,894 |
| 200 | 1 | No | 494 | −2,183 | −4,150 | 6 | 6 | 16,494 |
| 200 | 1 | Yes | 494 | **1,017** | −4,150 | 30 | 30 | 17,017 |
| 200 | 2 | No | 2,094 | −583 | −2,550 | 40 | 24 | 18,094 |
| 200 | 2 | Yes | 2,094 | 1,017 | −2,550 | 64 | 48 | 18,094 |

The best route in each family uses both checked shadows and View; the
three splits tie. The same maxima hold when requiring independent
backup coverage. Across profiles **50 outcome and 50 input recipes**
fit somewhere, 24 of each with backup coverage. No participant-effects
recipe recovered the expense of its separate preparation and close.
No generated symbol survived cold compilation: the closest still missed
by 450,834 ns. A reusable compilation certificate would need priced
creation, invalidation, turnover and exact fallback. A runtime model
cannot select its way out of these results.

All best prices bound at scalar late loss on `steady:0:1000`: 12,563
decisions per 800,000,000 ns, about 63,679 ns each including terminal
work. The best grid point has 500 ns check and write overheads, 32 B/ns,
500 ns flight, 16 µs vote and 1 µs local protection. For all nine extra
wire charges, the 50 Gbit/s route failed on cold work. The 100 Gbit/s
route first fit at 297%, not 296%, for all three allocations. Keep
both term loads, full scan, 450 GB/900 s urgent restoration, seven-day
replacement, 30-day audit, growth and 20% reserve. These are conditional
capacity requirements, not measured independent services.

The vote ceiling extends the grid by one sensitivity, not another
search. At 16 µs even two serial validators with all 16 possible extra
predicates take at most 9,600 ns. The vote is on the critical path.
Increasing it by one ns costs one ns per decision, with no change to CPU.
At every feasible fastest point, divide each row's elapsed slack by
its decision count, round down, take the minimum and test the resulting
price and its failing successor. No slower tuple can rescue a miss.

## What was checked, and what was not

* Exact ordering includes read-only requests, distinct conflict and
  uniqueness failures, temporal absence and the feed. The old `mixed`
  collision still fails as ambiguous. Projecting observations preserves
  decisions and writes, **not** the untouched predecessor state.
* [Sharing checks](../../crates/goals/src/tournament/obligations/proof.rs)
  cover 1,296 permitted earlier/current pairs per template and split.
  One complete predecessor at one voter can supply both halves, never
  another voter's evidence. Altering even an overwritten base with
  the same recovered tip fails. Checked participant images can form the
  materialized result of the same order and cut, not field delivery.
  Exact identities and contents matter; a fingerprint alone never suffices.
* Serial eight-key replay checks composing two disjoint four-request
  groups. The pricing stress uses two copies of each task, not an
  arbitrary joint distribution. The slots are not extra useful bytes.
  Eight is a **union** across unresolved, replay and catch-up work.
  A ninth cannot be admitted by labelling it differently.
* Every model uses the verified predecessor as a precondition, full
  recoverable contents, current authority and two applications after
  two acceptances. In the [input races](../../crates/goals/src/tournament/protocol/overlap.rs)
  private results have no authority. A crash losing both private results
  must allow replay from the ballot alone. This is finite execution, not
  a new election protocol or an implementation of independent hardware.
* All 442 recipes were compared with actual ordered decisions on 14
  local histories. Only the incumbent voted. **288** recipes restored
  state from independent evidence throughout the bounded outage test;
  **none** could do so if backup disappeared with primary. Waiting is
  safe but not available service. No branch-scale, search-scale,
  erasure, cost, organization-transfer or deployment qualification follows.

## Decision

Keep the graph checker and the two shadowed controls. Stop searching
this menu. A new architecture needs to change the causal cost of
protecting information that only exists after the caller's observation,
not merely move validation between voters. The [campaign](../campaign.md)
specifies the distinguishing loss case. All 49 mandatory checks remain
unverified by this experiment.
