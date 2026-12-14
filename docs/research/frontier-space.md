# Frontier space: price a service, not just its writes

`qoredb-goals frontier-space` is an integer resource calculator.
It does **not** create a store, run a deployment or qualify a design.
See the [price sheet](frontier-plan.json), [equations](frontier-ledger.md),
[experiment](frontier-protocol.md) and [results](frontier-029.md).

## Run a comparison

In the project environment, from the workspace root:

```nu
cargo build --locked --release -p qoredb-goals --bins --example frontier-sync
let out = (mktemp -d /tmp/opencode/frontier.XXXXXX | str trim)
let plan = 'docs/research/frontier-plan.json'
let rows = $out | path join resources.jsonl
let summary = target/release/qoredb-goals frontier-space --plan $plan --out $rows --json | from json
target/release/frontier-audit $plan $rows
$summary | select designs scenarios any_design_cold any_design_cached
```

Without `--out` the calculator prints the summary only. With
`--out` it creates a **fresh** JSONL file. Exit 0 means at least one
uniform all-cold case has a resource fit; 3 means none; invalid data
or execution failure is not a valid negative result. A new plan
must be a bounded `qoredb-goals/frontier-space/v1` document, not
qualification evidence. SHA-256 binds exact input bytes.

The scenario family fixes the 100 MB/s denominator, width eight,
20% reserve, 1 MB pending and the existing three input contracts.
Vary the declared inventory sizes, mixture subset, funding, search
rate, candidate sizes, working set or renewal prices in a **copy**
for sensitivities. See [validation](../../crates/goals/src/frontier_space.rs).
Keep all sizes in decimal bytes or PB, times in seconds except
`*_ns`, and integer work rates per second. For example:

```nu
let study = open $plan | update search_qps 500
let next = $out | path join higher.json
$study | to json -r | save --raw $next
target/release/qoredb-goals frontier-space --plan $next --json
```

This only changes a resource price. It does not relabel the frozen
publication schedules. The independent audit recomputes the rows,
rejects missing or duplicate designs and checks adjacent integer
prices. Its exit 3 means **inconsistent evidence**, not lack of
storage headroom.

### Read a row

`scenario.small=0` means the homogeneous 1,888 B/position profile.
Other values count small requests in the 10 ms mixed frame, not
bytes or successful writes. `design.indexed` is the number of
equal populations with a term index. `card` records the physical
inventory and constituent rates. `bill` is the unrotated base,
before point, range and search. `limits` includes reserve. The
five elements in each of `cold` and `cached` are Uniform, Known,
Surprise, Rotate and Withdraw, in that order. Each is a **complete**
charge, including movement in Rotate. Never add the base bill again.

- `covered` is in parts of 56. `search`, `pool` and `source` are
  B/s. `failed` is a bit set: 1 pool, 2 busiest source, 4 fast
  repair link, 8 throttled link, 16 ingress, 32 target. Zero means
  resource fit, not deadline fit.
- `max_qps` is the greatest integer scoped search rate that fits
  all constraints, or null if even zero fails. Zero means one
  query per second already breaks a feasible base.
- `min_ppm` is the minimum **common provision scale** in millionths
  on all five bandwidth prices. The solver rebalances donors at
  every price. At 1,170,186 ppm the nominal allocation would need
  to grow by 17.0186%. It is not a predicted percentage speedup
  or the price of changing a single resource. A larger rate can
  also restore a more efficient repair pattern.
- The coverage and price masks are accounting estimates. A cache
  assumption does not certify hit rates, a dictionary may not
  cross an access boundary, and deployment changes must recheck
  actual failure domains.

## Join publication to the same physical case

```nu
let proof = $out | path join clocks
let hot = $out | path join clocks.json
let joint = $out | path join combinations.jsonl
target/release/frontier-clocks $plan $proof | save --raw $hot
target/release/frontier-join $plan $rows $hot $joint | save --raw ($out | path join report.json)
target/release/frontier-intersection $plan $rows $hot $joint
```

Use the exact frozen profile here. `frontier-clocks` reuses the
Mix generator, the Prefix forward solver, a reverse feasibility
calculation and independent witness replay. `max_ns=null` means
impossible even at zero. A 0 ns maximum permits only a free step.
Its 112 certificates contain the schedules. Only three index
construction prices and three bulk prices were measured **by the
model**. For a changed price or workload, regenerate and review
the clocks rather than joining incompatible recordings.

Each joint context fixes the input family, timing mode, bulk price,
PB, placement, helper, map residency and coverage assumption.
`result.by_design` is in the reported design order. A hexadecimal
mask's bit `i` names the original State calendar `4i+2` in that
family. `fixed` counts the best fixed design and `free` the union,
over physical, exact 32 µs, Greedy and Fill respectively. The last
two are zero when the rule does not apply; check the clock summary
for null. `best` is the first design maximizing the exact probe
count, **not** a recommendation. `zero_step` retains all preparation
and dependency constraints. `worst_ppm` gives the resource scale
for covering every calendar with free design choice at the probe;
null means a timing miss survives unlimited storage capacity.

`hardware` counts the union at each `seal_ns × flight_ns` in
row-major order, paired as causal-edge sensitivity and confirmed
two-round path. `tightest` is the smallest maximum among calendar
IDs that passed the nominal probe with any design. `ceilings` inverts
the two prices at each flight for **that set**, not all demand.
`frontier-intersection` independently reconstructs the intersection
and upper bounds from the physical bit patterns.

## Physical falsifiers and replay

`target/release/examples/frontier-sync PLAN FRESH` writes two
local 4 KiB marker files. It makes no remote calls and is not
safe as a commit protocol. `target/release/frontier-terms PLAN
HISTORY` takes the original Span long Log `history.json` as a
generated fixture. The history digest in the result must match
the archived receipt. It is not a parser for real customer data.

`nu tools/frontier-replay.nu DATA FRESH --bins target/release`
expects the extracted study bundle as DATA. It reruns both
resource grids, the hot schedules, their join, the topology loss
check, the term experiments and negative controls. Verification
reconciles the recorded clocks and final marker bytes. It does not
substitute timings from a new machine.
