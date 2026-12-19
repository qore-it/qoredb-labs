# When must a cleanup credit be held across a bank switch?

[D059](retire-order.md) released the selector while keeping retirement ownership.
D060 asks whether reserving cleanup capacity only when a pair is ready
has an advantage. **Every** policy reserves target space before
preparation. Compare the original two-pair limit, three pairs with two
cleanup claims and three pairs with three claims, on both histories.

[Decision](../architecture.md#d060--reserve-one-pair-through-the-bank-switch) · [Measurements](../verification.md#bounded-repair-admission--2026-12-19)

## Reproduce

Start with the [D059 retirement trial](retire-order.md#reproduce), earlier
reports, pins and executables. The D059 input is complete and **not
republished**: `admit-order` reads its retained report, inline-arm marker and
slots, copies slots (up to 22 files per arm) into fresh local XFS directories
outside the input tree, and writes only fresh output. It needs the Linux
direct-read and block-accounting prerequisites and space for copies and faults.
Commands work in Nushell and Bash; replace placeholders with retained paths and
pins. `RETIRE_SHA256` is the D059 report pin; `ADMIT_SHA256` is printed by
`admit-order`; `SCAN_SHA256` is the scan pin.

```sh
cargo build --locked --release -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo build --locked --release -p qoredb-goals --bin qoredb-goals --example admit-faults
target/release/qoredb-reference admit-order RETIRE_DIR RETIRE_SHA256 ./admit
target/release/qoredb-goals verify-admit --bin target/release/qoredb-reference --work ./admit --sha256 ADMIT_SHA256 --retire RETIRE_DIR --retire-bin RETIRE_REFERENCE --pair PAIR_DIR --pair-bin PAIR_REFERENCE --overlap OVERLAP_DIR --overlap-bin OVERLAP_REFERENCE --custody CUSTODY_DIR --custody-bin CUSTODY_REFERENCE --fence FENCE_DIR --fence-bin FENCE_REFERENCE --columns COLUMN_DIR --columns-bin COLUMN_REFERENCE --directory DIRECTORY_DIR --directory-bin DIRECTORY_REFERENCE --routes ROUTE_DIR --routes-bin ROUTE_REFERENCE --sector SECTOR_DIR --sector-bin SECTOR_REFERENCE --value VALUE_DIR --value-bin VALUE_REFERENCE --scan SCAN_DIR --scan-bin SCAN_REFERENCE --scan-sha256 SCAN_SHA256 --mount MOUNT_DIR --mount-bin MOUNT_REFERENCE --file FILE_DIR --file-bin FILE_REFERENCE --wave WAVE_DIR --wave-bin WAVE_REFERENCE --json
cargo test --locked -p qoredb --features "quorum,domain-trial" --lib quorum::indexed::generation::sector::volume::fence::overlap
cargo test --locked -p qoredb-reference --features mount-trial --bin qoredb-reference
cargo test --locked -p qoredb-goals --bin qoredb-goals order_check::
```

For the [negative controls](../../crates/goals/examples/admit-faults.rs), prefix
the complete `verify-admit` command above, including the checker path, with
`target/release/examples/admit-faults`. It clones the trial into a disposable
directory, checks **77 refusals** for altered evidence, immutable files, orphan
slots, gates, counts and pins, and requires the restored clean receipt byte for
byte.

The [decision note](admission-060.json) binds the [frozen admission
text](admission-protocol.md) and **this run's exact receipt**, including
its final newline. A fresh run has different file identities, timings
and counters. For the original receipt only, these commands work in
Nushell and Bash with a private archive:

```sh
target/release/qoredb-goals record-design --archive ARCHIVE --decision docs/research/admission-060.json --plan docs/research/admission-protocol.md --evidence ORIGINAL_RECEIPT --json
target/release/qoredb-goals designs --archive ARCHIVE --task qoredb.multi-pb --failure-family bounded-repair-admission --json
```

## D059 inline input and three policies

`admit-order` pins the D059 report and uses its **inline arm** as input:
it advances the starting selection through `A,B,C,A,B,C` to the pinned `ACTIVE`
marker, then copies slots into fresh sparse and scattered roots. The
checker replays the full chain and takes timing maxima only from the
D059 **queued** arm. The pair targets are
`A=[(0,0),(1,3)]`, `B=[(0,1),(1,2)]`, `C=[(0,4),(1,0)]`,
`D=[(0,2),(1,4)]`.

The [owner](../../crates/engine/src/quorum/indexed/generation/sector/volume/fence/overlap/retire.rs)
sets **combined** to two slots and two claims, **split** to three slots and two
claims, and **pool** to three slots and three claims. Both split and pool hold
A and B, reserve and prepare disjoint C; combined refuses C at reservation
before preparation. Split admits the third slot but cannot publish C while two
disposal claims are held: publish fails **before** writing `NEXT` or moving the
marker. After releasing one claim it revalidates staged work and publishes if
still valid. Pool selects C while holding two claims; its third claim allows
three outstanding pairs. Conflicting reuse `[A[0],D[1]]` is refused in all
arms, and the checker verifies each fourth reservation against the slot and
claim bounds.

The [reference trial](../../crates/reference/src/sector_order/volume/admit.rs)
runs eight cases in each split and pool arm: `Resume`, `Waiting`, `Replaced`,
`Donor`, `Failed`, `Staged`, `Published`, `Serving`. Combined runs only its
control. Releasing a claim then replacing the staged role-4 pack or linking
and unlinking a donor makes the prepared work `Stale`. Neither attempt
writes `NEXT`. After one interrupted unlink and one completed job,
the failed claim blocks reservation and in-process recovery. Reopening
from the prior selection recovers seven files. Interruption at `Staged`
leaves a pending marker and the old grant usable. `Published` leaves
service unavailable and `Serving` leaves the old grant stale. Neither
returns a ticket. Recovery requires the exact cut and removes nothing
on a second pass. The narrow two-pair owner refuses more than four
inactive roles; a matching station recovers up to six.

## Charged peak, evidence and recovery bounds

The checker rebuilds inactive-bank inventory after preparation and charges the
full peak: split and pool hold 6 slot entries, **22,495,888 B** sparse and
**22,758,032 B** dense, versus combined 4 entries, **15,053,292 B** and
**15,249,900 B**. Per split/pool episode preparation moves 111,143,160/111,929,592
B; when the third pair is not selected, two roles waste 36,881,040/37,077,648
B, or 184,405,200/185,388,240 B across five such cases. Cleanup reports zero
read/write charge, but unlink, directory sync, close and metadata service are
not free.

Each of the six arms checks 3 sweeps totalling 36,867 requests per arm
(**221,202 queries** total), answers and requested/thread byte equality, over
**138 read-only single-link files**. The [outcome scenarios](../../crates/goals/src/order_check/sector/volume/admit.rs)
verify peaks, debt, recovered file counts (10 combined, 69 split, 93 pool per
history), service restore and bounded restarts. Pins, identities, hooks,
markers, timings and counters are consistency checks, not attestations; this
local XFS run is not a power-loss test or a sustained-throughput claim.

## D059 maxima, priced cadence and screens

Independent D059 queued maxima in ns over the event windows are: sparse prep
**101,564,330**, selector **6,249,298**, tail **18,197,292**, cut **3,164,489**
(total 126,010,920); dense prep **115,644,850**, selector **7,032,980**, tail
**15,198,976**, cut **3,081,319** (total 137,876,806). The padded
totals sum separate maxima, not coincident observations.

The [price screen](../../crates/goals/src/order_check/mount/price/volume/admit/model.rs)
inherits D059 resources, deadlines, cut, selector, worker and minimum
useful-member screens, but recomputes credit and schedule. Use `P` lanes,
`N=P+4` reservations and `C` cleanup claims (four split, `N` pooled).
Keep one claim stalled. For `B=800,000,000` ns/s, wait `d` and `W` workers:
`total=prep+selector+tail+d`;
`cadence=max(2*cut, selector, ceil(tail/W), ceil((prep+selector+d)/P), split?ceil((selector+tail)/3):ceil(total/(N-1)))`.
Start pairs one cadence apart, assigning them round-robin to lanes.
For `s=900` and `604800`, completed pairs `R=0` when `B*s<total`, else
`1+floor((B*s-total)/cadence)`;
`H=floor(R/(P*g))*P+max(0,R%(P*g)-P*(g-1))` counts only whole
pairs of groups, each needing `g` steps on its lane. No group means no fit.
Take `m=max(D059 floor,ceil(q*s/(2H)))` across both horizons at `q`
useful repairs/s. Fit requires `m<=g` and
`residual=free_after-ceil(q*guarded_pack*(g-m)/m)>=0`. Baseline is `d=0,W=2`;
`d=1ms,5ms` test ready waits and `W=1` tests one lost worker.

At scattered (dense) 2 PB, 128 sites, `g=64`, `q=138`, `P=11`, `N=15`:
cadence 11,152,530 ns; `R900`
64,547, `H900` 1,001, `m900` 63; `Rweek` 43,383,866, `Hweek` 677,864, `mweek`
62; minimum useful 63; extra 8,091,795 B/s; residual 10,689,335 B/s. Maximum
whole waits are 2,307,690 ns at `m` and 3,719,958 ns at `g` (the next ns
fails); whole retry pairs per million due are 3,042. Sparse anchor floor is 59,
minimum useful 59, extra 43,201,953 B/s, residual 7,018,751 B/s and 1,899
retries. A 1 ms wait fits dense but 5 ms fails (`m=65>64`); sparse passes 5 ms;
one worker fails both (dense `m=85`). For each horizon, `due=ceil(q*s/(2*m))`.
Take the smaller of `H-due` and `floor(s*residual/(2*g*retry_bytes))`,
scale down to whole retries per million due and take the worse horizon.

Split and pool fit identically: **73 of 960** price rows pass both (44 low, 29
high; 45 sparse, 28 dense; all 2 PB), while none at 10 PB passes the inherited
screens; none passes `joint_device` (clock) or `single_preparer_fit` (one
foreground lane). Scratch is `2*N*g*(pack+key+8192)`: 7,313,817,600 B sparse and
7,439,646,720 B dense at `g=64`; restart roles are 30. Headroom adds `C-2`
claims of 32 watches, 4 instances, 16 files and 262,144 B per site: at the dense
anchor base 447,476/139,759/363,401 and 1,535,880,031,108 B becomes split
447,540/139,767/363,433 (+67,108,864 B memory) or pool
447,892/139,811/363,609 (+436,207,616 B); queue stays 16. Unchanged limits are
524,288 watches, 524,288 instances, 524,288 files, 16,384 queue and
2,048,000,000,000 B resident; edge tests admit split but reject pool under a
447,600-watch or 1,536,000,000,000-B cap.

## Scope and related system evidence

Only the **one-preparer** trial is measured; the 9–16 modeled lanes in
the surviving prices are assumptions. This local XFS study uses two generated
histories, one private local owner and two volumes; it establishes no independent
worker, placement, correlated-loss, power-cut recovery or qualification claim.

* [Dijkstra EWD123 §6/6.1](https://www.cs.utexas.edu/~EWD/transcriptions/EWD01xx/EWD123-2.html)
  compares sufficient maximum reservation with a safe completion sequence
  conditional on finite progress. The combined/pool arms are maximum-reservation
  controls; split defers disposal booking, but still pays separately for a
  stalled claim and a lost worker instead of assuming finite progress.
* [SQL Server transaction-log logical architecture](https://learn.microsoft.com/en-us/sql/relational-databases/sql-server-transaction-log-architecture-and-management-guide?view=sql-server-ver17)
  reserves rollback log space through completion. D060 likewise holds each
  disposal claim from selection through cleanup; the change is when that claim is
  booked (at verified readiness), not releasing it early.
* [Gray & Cheriton Leases §5/7](https://web.eecs.umich.edu/~mosharaf/Readings/Leases.pdf)
  uses time-bounded authority under clock assumptions. D060 never treats timeout
  or elapsed age as proof: it revalidates files, stamps and live selection, uses
  explicit revocation and exact-cut recovery, and prices waits without granting
  them authority.

SHA-256: runner `bf0f8e49e50d69d888eee2f0e0d0588e9a303768dfe2323d2464f66d0a50e56f`,
report `f4c52700d184daa0ac747b74b14afe24ab83152d5f1d2375b6eeaf78fe074417`,
checker `e23df7403ff0deb3c584a81d87cd7d063a4821cd7267bab5e5812885b50bd105`, receipt `d122e83744e38322e500958943aeef618d2c3f16b532965412b3d5f133e109bb`.
The `qoredb-reference/admit-order/v1` report is `generated-local`,
qualification `none`, and binds D059 report
`46308f7d5805d373f021beb06f8aa24f49af1b442e34e60365c7a6ff4aa339bc`.
