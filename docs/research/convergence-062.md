# D062 · Which architecture still works when the constraints interact?

**No measured architecture qualifies.** No fixed design survived
all seven planning scenarios. The smallest set of resource limits
that had to be removed together was **ordered decisions, shared
media and repair selection**. Even then, only 12 hypothetical
designs remained. A faster decision device by itself did not save
one design at the 2 PB baseline. Neither did free repair selection.

This is a change in the research programme, not a replacement for the
database or its [contract](../contract.md). Retain the indexed outcome
stream as the control. Compare publishing its postings immediately
with a rebuildable secondary and a full scan at the same authority,
hardware and permissions. Test finer repair addressing as a separate
choice. Do not schedule another selector optimisation by default.

[Admission](convergence-protocol.md) · [Decision](convergence-062.json) ·
[Model](convergence-model.md) · [Source intake](convergence-intake.md) ·
[Local deployment](convergence-deployment.md)

## Reproduce

Start from the repository root with a fresh report path and two new
sibling directories. These commands work in both Nushell and Bash.
Use the expected hash of an independently trusted reference build for
`BIN_SHA256`; `sha256sum` identifies the bytes but does not certify them.
Substitute the reported pins for `REVIEW_SHA256` and `TRIAL_SHA256`.

```sh
cargo build --release --locked -p qoredb-goals -p qoredb-reference --bin qoredb-goals --bin qoredb-reference
sha256sum target/release/qoredb-reference
target/release/qoredb-goals research-intake --sources docs/research/convergence-sources.json --json
target/release/qoredb-goals converge --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --out review.json --json
target/release/qoredb-goals verify-convergence --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --report review.json --sha256 REVIEW_SHA256 --json
target/release/qoredb-goals explain-convergence --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --candidate indexed-array8-run-borrow-8-unit-foreground --scenario local-floor --json
target/release/qoredb-goals trial-convergence --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --report review.json --sha256 REVIEW_SHA256 --bin target/release/qoredb-reference --bin-sha256 BIN_SHA256 --work trial --json
target/release/qoredb-goals verify-convergence-trial --plan docs/research/convergence-plan.json --sources docs/research/convergence-sources.json --report review.json --sha256 REVIEW_SHA256 --bin target/release/qoredb-reference --bin-sha256 BIN_SHA256 --work trial --trial-sha256 TRIAL_SHA256 --scratch restored --json
cargo test --locked -p qoredb-goals --test convergence
```

The review uses nine published decisions by default. For a private
archive, pass the same `--archive DIR` to all six research commands;
freeze that archive through verification. The plan pins the exact
source file. A new intake needs a new plan digest and a separate
review. Files, source notes and historical advice never supply code,
executable paths or operator permissions. A verified result can report
**no joint fit** or missed service deadlines. Exit zero means the
requested calculation or verification completed.

## What changed in the search

The [frozen grid](convergence-plan.json) combines three order paths
(indexed outcomes, partitioned validation with a common prefix, and
deposited bodies plus a durable directory), three placements,
thirteen serving layouts and two choices each for repair granularity
and priority. The no-index scan is one layout, not four aliases.
Cells still pay for remote checks and the same prefix. A protected
deposit does not buy a free marker. Separately addressable units
trade rereads for metadata and memory. Run and Twin pay for eager
postings; Side pays for building and consulting a separate projection.

The first engineering pass omitted Scan, charged storage but not the
eager publication clock and throttled the helper only during the burst.
We kept those results separate and corrected all three before the
recorded comparison. The 432-design preview and final grid are not
a matched performance comparison.

Each of **468 designs × 7 scenarios** is evaluated with normal
constraints and all 63 nonempty sets of ideal resource changes:
**209,664 simulations**. Arrivals continue during the burst, the
900 s urgent window, the rest of the replacement week and the rest
of a 30-day audit. The same number of useful repair bytes must fit
all charged resources. Late work carries forward but cannot erase
a missed deadline. The [independent trace audit](../../crates/goals/src/convergence/audit.rs)
checks work conservation, payment priority, the first unfundable
byte, stocks and deadline flags, not the realism of the inputs.

| Scenario | Model fits | Grouped / unit repair | Non-dominated | Survivors found in 24 evaluations: diverse / adaptive |
|---|---:|---:|---:|---:|
| Local floor | 0 | 0 / 0 | 0 | 0 / skipped |
| Change decision clock alone | 0 | 0 / 0 | 0 | 0 / skipped |
| Grouped, 63 of 64 due | 72 | 36 / 36 | 6 | 4 / 12 |
| Dispersed, 1 of 64 due | 36 | 0 / 36 | 6 | 1 / 7 |
| Dispersed with one quarter-rate helper | 36 | 0 / 36 | 6 | 1 / 7 |
| Branch mix, skew and withdrawn dictionary | 0 | 0 / 0 | 0 | 0 / skipped |
| Growth to 10 PB | 52 | 0 / 52 | 6 | 2 / 6 |

The last five rows assume **twice** the original byte-service
provision, a 32 µs protected device, eleven lanes per repair owner
and four owners at 2 PB or twenty at 10 PB. They are not comparisons
at the local machine's price. Array8 assumes independent cold
failure domains, not merely eight endpoints. The [paired-loss
counterexample](frontier-029.md#the-cold-service-can-fail-before-publication-matters)
still applies. The all-scenario intersection is a robustness test;
the local and hypothetical devices are alternative environments.

## Which constraints actually matter?

For `indexed-array8-run-borrow-8-unit-foreground` the local case
first shows a decision backlog and a repair-selection shortfall.
The latter hides additional constraints. Only removing **decision,
media, transfer and selection** together rescues this particular
case. Changing just the device lowers modeled ordered demand from
7,211,462,328 to 699,955,574 ns/s against 800,000,000 available,
but leaves the same 407,622,416,310 B urgent shortfall. At the
funded dispersed point the unit layout clears its debts; its grouped
neighbour misses the urgent target by 420,865,412,630 B.

The only inclusion-minimal common relief set across the grid is mask
19 (decision + media + selection). Its twelve survivors are all
Array8 **scan** designs. Unlimited media is not a recommendation to
scan. The result explains why a four-volume repair win cannot rescue
the current baseline. No credit transfers across designs or scenarios.

Matched comparisons with one design axis changed distinguished
384/3,276 placement pairs, 196/3,276 order pairs, 136/3,024 serving
pairs, 124/1,638 repair-unit pairs, 4/1,512 each for dictionary and
coverage, and 0/1,638 priority pairs. These are counts on a finite
grid, not probabilities. Scan changes three fields together and is
not a one-field neighbour of an indexed layout. Different schedules
can move debt even when final pass/fail agrees.

### A finite follow-up sensitivity, not part of the frozen verdict

Thirty-six designs fit grouped, dispersed, link-loss and growth together.
Eighteen of these miss only the decision limit in branch drift.
At 12,563 windows/s the full Borrow Run at the indexed control consumes
834,282,904 ns/s; Side consumes 816,393,192. Holding everything else
fixed gives maximum device times of 29,271 and 30,695 ns respectively.
At each boundary demand is 799,998,477 ns/s and the next ns requires
800,011,040 ns/s. This is a required service price, not a device result.

In separate copies of the plan change only `window.link_gbps`. At
10, 11, 12 and 25 Gbit/s, **0, 5, 12 and 18** designs respectively
fit the five funded scenarios together. At 11 only Side and Scan
survive; at 12 two Run designs join. None rescues the local floor
or clock-only case. The cheapest new distinction is to measure the
actual ordered path including indexed bytes, application, real link
occupancy and voter loss, not to assume a faster transport.

## What research and execution added

The [seven reviewed sources](convergence-sources.json) contribute
mechanisms, boundaries and falsifiers. LogDrive motivates a bounded
hole challenge; DSQL motivates charging cross-cell decisions without
importing snapshot isolation. WriteGuards motivates old-owner writes
after movement. Lakebase and Chronos motivate exercising old cuts
after reclamation and branch changes. WiscKey and RCU separate later
lookup or reclamation from work genuinely eliminated. No note in this
intake matched automation. The index reports that gap explicitly.
Replacing the bundled memory with the 32-entry archive changed the
research receipt, not a single simulated verdict.

On the four scenarios with search headroom, the adaptive nearest-
neighbour policy found **32** surviving design/scenario cells versus
**8** for equal-budget maximin sampling, 96 evaluations each. It
uses only revealed simulation labels within each scenario. The
exhaustive result provides grading and the no-headroom check, not
training on held-out production outcomes. This earns a fresh
holdout comparison, not automatic scheduling or product promotion.

The union of scenario frontiers contained twelve indexed Array8 IDs.
Eight corresponded to the primary-only control, four to testing the
addition of a derived serving path. The [deployment adapter](convergence-deployment.md)
ran three actual local controls on the same D026 history. It did
**not** deploy Array8, a new consensus protocol or a PB-scale fleet.

| Generated local arm | Timely groups / 12 | ACK p99 | Drained useful B/s | Derived frame bytes |
|---|---:|---:|---:|---:|
| Native | 12 | 33.619 ms | 60,416 | 0 |
| Renewable | 1 | 548.733 ms | 44,367 | 443,342 |
| Learned | 1 | 549.209 ms | 44,340 | 500,843 |

All arms reconciled the same 80 positions, 228 versions, 91,077
retained logical bytes and 49 restored exams per arm. Only Native
met the local mixed service screen. Both derived controls moved
47 times and packed 42 times. The compression policy withheld 106
attempts, missed 57,501 B of savings and avoided no wasted attempts.
Keep the deterministic rule. This is a different learner from the
search advisory. Energy remains unknown. See the [verification
record](../verification.md#architecture-convergence--2026-12-19).

### Receipt identity

The [design note](convergence-062.json) binds the reproducible bundled
review, not the nondeterministic local timings. For a new archive,
these commands work in Nushell and Bash:

```sh
target/release/qoredb-goals record-design --archive ARCHIVE --decision docs/research/convergence-062.json --plan docs/research/convergence-plan.json --evidence review.json --json
target/release/qoredb-goals designs --archive ARCHIVE --task qoredb.multi-pb --failure-family whole-architecture-convergence --json
```

| Artifact | SHA-256 |
|---|---|
| Bundled review | `82a6fa2c7be342c19c08c2ae07fa63ec9c05e3cdb71a9d24ae696d8219d1b22c` |
| Review with 32 archived decisions | `09ffff8c8b868edb1fd8a5606a7e1e2ba35403bb91052e25de52d7d4085e0710` |
| Reference executable | `2ce8c67f886e67982201d9e79d85ad12e78fe4a40b0c7b38c92966139e3f4241` |
| Domain evidence | `55976e1f19aa73b7c8bac5772812db66959d843378f392c1295c56b7c266841f` |
| Deployment | `0a6ca4f5502de552d58e1551d3d3b5b3d58d6a71cff67ab4527b5ae16b7bce3c` |
