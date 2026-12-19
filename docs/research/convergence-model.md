# D062 convergence model: math and report guide

Frozen, deterministic, **non-promoting** planner in `crates/goals/src/convergence/`. Inputs are digest-pinned (`convergence-plan.json`, `frontier-plan.json`,
`convergence-protocol.md`, `convergence-sources.json`); history is the explicit `bundled()` set unless `--archive DIR` supplies an existing archive. Planning
math and report map only, not experimental evidence.

## Axes, baseline and preserved guards

Axes: `authority` (`indexed`,`cells`,`deposit`), `placement` (`three`,`pair4`,`array8`), `serving` (`run`,`side`,`twin`,`scan`), `terms` (`borrow`,`literal`),
`indexed_eighths` (`4`,`8`), `repair` (`group`,`unit`), `priority` (`foreground`,`recovery`). `scan` collapses to `(scan,none,0)`; other servings expand
`terms × eighths`; the product is capped at 512 designs (468 for this grid, 36 scans). A design ID is `authority-placement-serving-terms-eighths-repair-priority`;
axes must be distinct, `terms` cannot contain `none`, and eighths are `1..=8`. `grid.generate` requires `indexed` authority, `group` repair, `run` serving and
`foreground` priority: the indexed outcome log remains eligible under the same layout, placement, scheduling and hardware as challengers.

Preserved invariants: one ordered prefix and eight-position window (`max_positions=8`); durable majority acceptance/application and exact retry are retained
(assumed, not simulated); `450_000_000_000 B` urgent repair in 900 s, weekly `604_800 s` and 30-day `2_592_000 s` obligations; 20% reserve (80% service limits,
`ceil(100*x/80)` space reserve, `800_000_000 ns/s` decision and selector budgets per owner); `guarded(x)=ceil(4160*x/4096)`,
`cold(x)=guarded(x+ceil(16*x/4096))`; decimal `PB=10^15 B`; and the required 2 PB local floor plus a continuing `>2 PB` scenario (10 PB growth; 50 PB is in the
frontier grid but not selected). All combinations retain the common contract; the model checks capacity, not correctness.

## Distinct hypothetical scenarios

`local-floor` is the baseline: 2 PB, `small=0`, local device `646_641 ns`, `helper_pct=25`, `due=63`, burst 60 s at 160%, `hot_pct=50`, `coverage=surprise`,
`capacity_pct=100`, `owners=1`, `lanes=1`, `space_multiple=16`. Other rows are hypothetical (protected device `32_000 ns`), not measurements:

| id | changes from `local-floor` |
|---|---|
| `clock-only` | protected device only |
| `grouped` | protected; helper 100, capacity 200, owners 4, lanes 11 |
| `dispersed` | `grouped` with `due=1` |
| `link-loss` | `dispersed` with helper 25 |
| `branch-drift` | `small=1000`, helper 100, `due=32`, burst 120 s/200%, `hot_pct=80`, `coverage=withdraw`, capacity 200, owners 4, lanes 11 |
| `growth` | 10 PB, `small=0`, protected, helper 100, `due=1`, burst 60 s/160%, `hot_pct=50`, `surprise`, capacity 200, owners 20, lanes 11 |

Rows are bounded, uniquely named and sorted; 2–12 are required, with a 2 PB local row and a `>2 PB` row. `helper_pct` selects the degraded quote before the
week (month uses helper 100); `capacity_pct` scales the five frontier byte rates before price/20% reserve; `hot_pct` is only a Cells hot-position assumption,
**not** data temperature or caching. `small=0` is all-write 1,888-byte Span; `small>0` is mixed small/bulk.

## Cold/hot, workload and window math

Frozen workload: `bytes=724_992` (`472×1536`), `versions=1536`, `postings=9214`, `vocabulary=1839`, `literal_bytes=650_631`, `posting_bytes=12`, `term_bytes=16`, `scope_runs=128`, `docs_per_run=512`, `visible_bytes=16`, `rank_top=10`; `resident_bytes=2.048e12`.
Let `U=100_000_000 B/s`, day `=86_400 s`, week `=604_800 s`, month `=2_592_000 s`, `M=10^6`, `PB=10^15 B`. Flow: `small=0` gives `n=ceil(U/1888)`,
`positions=n`, `versions=4n`, `private=ceil(n/4)`, `rejected=bulk=0`; `small=s>0` gives `n=100s`, `m=100(10-s/200)`, `positions=n+m`, `versions=floor(n/2)+m`,
`private=n/4`, `rejected=1000n/4`, `bulk=m`. Every quote passes `private=true`. `base=U+rejected+128*positions+32*versions+128*private+512*bulk`;
`I=ceil(U*(12*9214+16*1839+dictionary)/724_992)` with `dictionary=650_631` for `literal`, else `0`; `indexed=ceil(I*k/8)`;
`stream=base+indexed+(serving==twin ? U : 0)`. `scan` has `terms=none,k=0`; `side` has `clock()=none` (no eager index window charge) but still pays its ledger stream and rebuild cost.

Cold/hot: `seconds=pb*PB/U`, `old=seconds-day`, `hot_bytes=day*stream`, `cold_bps=cold(stream)`, `cold_bytes=old*cold_bps`. Placement `sites/divisor`: Three
`3/1`, Pair4 `4/2`, Array8 `8/5`; `share(v)=ceil(v/divisor)`, `share_bytes=share(cold_bytes)`, `archive=share(cold_bps)`,
`stored=4*hot_bytes+sites*share_bytes`. Four hot copies include overlap/reserve, not extra votes; only day one is hot; retirement after cold verification is
assumed, not proved. Convergence uses **cold** `row.cold[coverage]` and `card.point_cold`; `row.cached`/resident fraction is not modeled; `resident_bytes` is
only the directory/lane memory limit. `point_cold` uses 5×64 B memory traffic per point plus random 4 KiB pages (lookups and 3 map-miss pages; placement
factors `1,1.5,2.25`); `range` uses guarded sequential bytes. Coverage order is `Uniform, Known, Surprise, Rotate, Withdraw` (denominator 56): with
`known=0 if k=0 else 48+k`, `covered` is `7k` Uniform, `known` Known/Rotate, `56 if k=8 else k` Surprise, `0 if borrow else known` Withdraw. Fit computes
`cost=covered*ranked+(56-covered)*scan`, `search=ceil(100*cost/56)`, then pool/source demands and a six-limit mask; convergence recomputes failures from its own
queue instead of trusting that mask.

Window constants: `useful_bytes=9440`, `voter_bytes=20_480`, `max_positions=8`, `validation_ns=200`, `apply_ns=5000`, `flight_ns=2000`, `link_gbps=10`, `cells=8`, `cross_owner_pct=25`, `queue_limit_ms=40`. `windows=max(ceil(U/9440),ceil(positions/8))` (10,594 for Span; `branch-drift` positions 100,500 gives 12,563). `wire(x)=ceil(8x/10)`,
`decision_cpu_ns=2000`; `durable=646_641` local or `32_000` protected.
`serial=durable+4*flight+wire(20_480)+apply+decision_cpu` plus extras; `checks=positions`, `authority_io=0` for Indexed. Cells adds
`remote=ceil(positions*cross_owner_pct/100)`, `checks=max(ceil(positions/cells),ceil(positions*hot_pct/100))+remote`, `authority_io=remote*2*128`, serial
`ceil(2*flight*cross_owner_pct/100)+wire(ceil(authority_io/windows))`; Deposit adds `durable+2*flight+wire(4096)`, `authority_io=windows*4096*3`. If
`clock()!=none`, `terms=ceil(full_terms/windows)` and serial adds `wire(terms)+ceil(terms/8)`. Thus `ordered_ns_per_s=windows*serial+checks*validation_ns`,
`guard_window_ns=ceil(ordered_ns_per_s/windows)`; audit requires both positive and `ordered_ns_per_s >= guard_window_ns`.

Frontier limits: `bps_sized=floor(bps*capacity_pct/100)`, `cap=floor(bps_sized*pb*80/100)` for pool/source/link/ingress/target; link gives
`slow=floor(link*helper_pct/100)`. Bill: `h=ceil(hot_repair/2)`, `r=cold_repair`, `hot_repair=ceil(hot_bytes/week)`, `cold_repair=ceil(share_bytes/week)`; Three
`slow=min(floor(r/2),max(0,lim.slow-h))`, `fast_link=h+r-slow`, `slow_link=h+slow`, `ingress=2h+r`; Pair4 both links `h+r`, `ingress=2(h+r)`; Array8
`x=min(ceil(r/2),lim.slow)`, `fast=max(x,r-x)`, `fast_link=h+fast`, `slow_link=x`, `ingress=5*fast+x+2h`; `donors=6` for Array8 else `2`. Also
`target=repair+stream+archive`, `pool=6*stream+sites*archive+shared_read+2*abandoned+rewrite+audit+ingress+repair(+rotation)`,
`source=fast_link+stream+ceil(hot_bytes/audit_seconds)+ceil(share_bytes/audit_seconds)`, where
`shared_read=stream+4*flow.base+rebuild(side?U:0)+rewrite+2*abandoned+read_rotation`, `abandoned=ceil(stream*10_000/M)`, `changed(ppm)=ceil(stored*ppm/M)`,
`rewrite=ceil(changed(1_000)/86_400)+ceil(changed(100)/86_400)`. Full ledger/space/rotation formulas are in `frontier_space/ledger.rs` and `frontier-ledger.md`;
rotation applies only for eighths `1..=7`.

## Repair geometry, growth and stock

Geometry: `pack=3_637_248 B`, `group_size=64`, `prepare_ns=115_644_850`, `selector_ns=7_796_154`, `metadata=8_320 B`, `locator=32 B`. For `repair=group`
`(unit,due)=(64,s.due)`; for `repair=unit` `(unit,due)=(1,1)`. Baseline repair rate `R=card.repair=ceil(hot_bytes/week)+ceil(share_bytes/week)` B/s;
`attempts=ceil(R/pack)`, `guarded_pack=ceil(4160*pack/4096)`, `step=max(selector_ns,ceil((prepare_ns+selector_ns)/lanes))`,
`reread=ceil(attempts*guarded_pack*(unit-due)/due)`, `meta=ceil(attempts/due)*metadata`, `target=2*R+meta`, `selector=ceil(attempts*step*unit/(2*due))`. Repair
charge rates per resource: `[0, ingress+target+reread, fast_link+ceil(reread/donors), fast_link, slow_link, ingress, target, selector]`.

Growth/stock: `growth=card.archive*sites*month`; `unit_bytes=unit*pack`; `entries=ceil((stored+growth)/unit_bytes)`; `directory=entries*metadata`;
`new_metadata=ceil(card.archive*sites/unit_bytes)*metadata`; `memory=entries*locator+owners*(lanes*64 MiB+(lanes+4)*256 KiB)`;
`private=owners*(lanes+4)*2*unit*(pack+229_376+8_192)`; `space=card.rotating_space` for Rotate else `card.space`;
`growing_space=space+ceil(100*(2*(growth+directory)+private)/80)`; `whole=hot_bytes+share_bytes+ceil(directory/sites)` (required `>=450_000_000_000`);
`extra_audit=ceil((growth+directory)/month)`; `audit=card.audit+extra_audit`; `available=space_multiple*pb*PB`; `memory_limit=resident_bytes` (`2.048e12 B`).
This is one 30-day stock increment checked once at build (`STOCK` if growing space or memory exceeds its limit), not a compounding timeline.

## Schedule, whole due stages, queue and rounding

Four phases: `[0,b)`, `[b,900)`, `[900,604_800)`, `[604_800,2_592_000)` with `b=burst_seconds`. Cumulative due: at `b`, `ceil(450_000_000_000*b/900)`; at 900,
`450_000_000_000 B`; at week, `whole`; at month, `whole` again (no new due; only leftover weekly debt/convergence tested). Row is degraded for `from<604_800`,
normal at month. With `fit=row.cold[coverage]`, `dem=fit.search+card.point_cold+card.range`, `read=burst_pct` in phase 0 else 100,
`more=ceil(dem*(read-100)/100)`, `other=authority_io+new_metadata+extra_audit`, foreground per second is
`[ordered_ns_per_s, fit.pool-bill.ingress-card.repair+more+other, fit.source-bill.fast_link+ceil((more+other)/donors), 0,0,0, bill.target-card.repair+ceil(new_metadata/sites), 0]`.
Resource order: `decision_ns, pool_bytes, source_bytes, fast_link_bytes, slow_link_bytes, ingress_bytes, target_bytes, selector_ns`; capacity rates:
`[800_000_000, limits.pool, limits.source, limits.link, limits.slow, limits.ingress, limits.target, 800_000_000*owners]`.

Per phase, `span=to-from`, `pending=due_bytes-restored` (cumulative); per resource `demand=debt+foreground_per_s*span`, `capacity=capacity_rate*span`. Under
`priority=foreground`, `available=max(0,capacity-demand)` so repair yields to debt and foreground; under `recovery`, `available=capacity` so repair goes first
and foreground queues. For nonzero `charge_i`, `bound_i=floor(available*R/charge_i)`; zero-charge resources impose no bound.
`allowed=min(pending, all bound_i)`; `repair_i=ceil(charge_i*allowed/R)`; `paid_i=min(demand_i, capacity_i-repair_i)`; `debt_i=demand_i-paid_i`. Multi-resource byte queue, not a
latency/stability proof. Queue observation is only phase-end `ms_i=ceil(debt_i*1000/capacity_rate_i)`; `peak_queue_ms` is max over phases/resources, breach is
`ms_i>queue_limit_ms` (40, strict), month-end debt sets `terminal_queues`. Repair failure at 900/week/month occurs when `allowed<pending` and a bound equals
`allowed`; `limiting` lists those bound resources whenever overdue occurs (next-byte proof). Shortfalls: `urgent_shortfall` (900), `weekly_shortfall` (week), `final_repair_debt` (month).
Scheduled 30-day totals: `sum_phase(foreground_i*span+ceil(charge_i*delta_due/R))`; `cost_link_bytes` is resource index 5 (`ingress`), not a link rate;
`payload_growth_bytes=month*U` is diagnostic, not added to stored bytes.

Rounding is concrete: frontier capacity limits are integer floors (80% reserve); shares, charges, queue ms, growth and space reserve ceil; `guarded`/`cold` use
`4160/4096` frame rounding plus `ceil(16x/4096)` cold guard; repair uses `ceil(charge*bytes/R)`; `delta_due` subtracts adjacent cumulative due bytes.
`Demand.repair_unit_bytes` is `R` (B/s), not `unit_bytes=unit*pack`.

## Audit, relief groups, Pareto and learner isolation

`audit::verify` independently recomputes with checked arithmetic from `Model` and trace: four contiguous phases with exact endpoints, burst due `500_000_000*b` and 900 due 450 GB,
monotone due, positive spans/capacities, exact `cost_pool_bytes`/`cost_link_bytes`, guard-window sanity, maximal restored/overdue, conservation
(`paid+repair<=capacity`, full capacity when debt>0), trace repair/debt, queue latency/flags, deadline shortfalls, and the next-byte proof that `limiting` is
exactly the set whose `allowed+1` charge exceeds available. It verifies internal conservation/trace consistency, not realistic inputs or protocol correctness.

Six relief groups are bits of a 64-bit truth table: `decision` (decision_ns), `media` (pool+source), `transfer` (fast_link+slow_link+ingress), `target`
(target_bytes), `selection` (selector_ns), `stock` (static growing-space/memory check). Setting a lever gives its resource(s) capacity for all demand plus
repair; `stock` skips the static check. Per candidate and scenario, `relief` runs mask 0 (observed) and all masks `1..=63` on that **same** model and returns
the fit table; `minimal` returns inclusion-minimal fit masks in ascending mask order (not minimum cardinality; `[0]` if observed fits). `joint` is the bitwise
AND across a candidate's scenario tables; `joint_minimal_ideal=minimal(joint)`; `explain-convergence` reports `minimal_ideal_relief` plus 63 `diagnostic_only`
rows (`ideal`, `remaining`, queue, shortfalls). Ideal relief is diagnostic, not a price.

Pareto: over a scenario set, only candidates surviving every listed scenario are eligible; `a` dominates `b` when `a` survives and all six costs
(`growing_space_bytes`, `memory_bytes`, `cost_pool_bytes`, `cost_link_bytes` (ingress), `ordered_ns_per_s`, `peak_queue_ms`) are no greater in every scenario
and strictly less in at least one coordinate. Frontiers are non-dominated ID lists; `failed` is a 6-lever blocker mask, queue/terminal masks are 8-resource
bits.

Acquisition (`experiment_budget=24` for this plan) is deterministic simulated replay per scenario: 468 candidates, seven-axis feature codes, Hamming distance.
Baseline is maximin diversity with the shared budget; `prefix_length=clamp(budget/4,1,8)` (=6) is the common prefix given to both arms before adaptation.
Learner observes prefix labels, then explores every 4th post-prefix step (or while a class is unseen) with maximin, otherwise exploits nearest labeled survivor,
then farthest failed label, then novelty; ties keep canonical id order. Report includes both arms, `oracle_ceiling=min(budget,total_survivors)`, outcome
(`learner_ahead`/`control_kept`/`baseline_ahead`), recommendation (`fresh_holdout_only`/`keep_baseline_control`), or skip reasons (`no_inventory_headroom`,
`no_adaptation_budget`, `no_oracle_headroom`). The last skip retains the evaluated baseline. Always `simulated_replay_only`, advisory, no promotion/held-out/safety claim. Learner state
is isolated per scenario and sees only that scenario's simulated labels from the same model; `Renewable` and `Learned` share the modeled non-Run/non-Scan
controls. No measured ML result is claimed.

## Report map and what this does not establish

`review` emits schema `qoredb-goals/convergence/v1`, false `qualification_evidence`/`representative`/`deployment_authorized`, `status` (`no_joint_model_fit` or
`conditional_model_only`), counts (`designs=468`, `cells=designs*scenarios`, `simulations=64*designs*scenarios`), `joint_model_survivors`, `joint_pareto`,
`joint_minimal_ideal`, `joint_interventions`, `limit_bits`, `cost_order`, `shortfall_order`, `scenarios` (pareto, blockers, counterfactuals, acquisition),
`distinctions` (one-axis verdict pairs plus mechanism-matched source IDs), `experiments` (`Native`,`Renewable`,`Learned`), `rows` (candidate receipts),
G01–G09 `obligations`, `limits`, `unverified_mandatory_checks` (49 for the frozen gate), research digests, task/window/repair and input SHA pins. `verify`
recomputes exact report bytes and rejects a changed digest, rehashed winner or substituted history. `explain-convergence` emits one model/trace, `violations`,
`minimal_ideal_relief` and 63 diagnostic masks.

What this does **not** establish: no product qualification, deployment approval, representative evidence, winner, transaction authority, latency/SLO/capacity
guarantee, correctness, or success of any unbuilt protocol/hardware. Capacity across eight modeled resources is necessary, not an ACK, durability or stability
proof. Local-floor's 646,641 ns is local observation; protected 32,000 ns, other scenarios, cold/hot conversion, retirement, one-month growth and synthetic
workload are assumptions, not measurements. Pareto/learner comparisons use deterministic modeled labels, not held-out generalization; ideal relief, source
matches and simulated arms are advisory. Missing representative and physical evidence stays missing; 49 mandatory checks remain unverified.

## CLI examples (identical in Nushell and Bash)

Flags checked against `usage.rs`: `converge --plan FILE --sources FILE [--archive DIR] [--out FRESH_REPORT] [--json]`;
`explain-convergence --plan FILE --sources FILE [--archive DIR] --candidate ID --scenario ID [--json]`. `--out` requires a new path (`create_new`) and writes exact report bytes while returning
a receipt/digest; omitting `--archive` uses `bundled()` history.

```sh
target/release/qoredb-goals converge --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --out FRESH_REPORT --json
target/release/qoredb-goals explain-convergence --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --candidate indexed-array8-run-borrow-8-unit-foreground --scenario local-floor --json
```
