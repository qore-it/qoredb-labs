# Domain 026 — integrated authority, serving and recovery

**Keep the native path.** We ran transactions, forks, temporal
and ranked queries, a lagging subscriber, online replacement, policy
changes and verified restore on the **same history**. The native
path met 36 of 36 local group deadlines across three generated runs.
Adding a separately materialized read path met 3 of 36, with or
without the learned compression policy. All paths returned the same
logical answers. The separation works for recovery; **paying twice
for serving on the request loop does not work at this offer**.

[Use the reference](../reference.md) · [plan](domain-plan.json) ·
[protocol](domain-protocol.md) · [repeat contract](domain-repeat.md) ·
[decision](domain-026.json)

## What is actually connected?

This is not an estimate obtained by combining the fastest earlier
studies. Each deployment uses the same local [Complete voters](../../crates/engine/src/quorum.rs),
[ordered transaction validator](interactive-012.md), [grouped publication](serving-013.md)
and authenticated branch view. A current quorum is required even
if every projected byte is present. Only the durable voter path can
decide a write. Neither a mirror nor a learner can issue an ACK.

Each run starts with a closed, verified genesis. Restore it into
three **isolated**, serially exercised configurations. They share
the domain ID, initial head, client intents, slot assignments,
grants and expected history. They are not members of one another's
quorums. Subsequent runs get fresh domains.

| Arm | How reads are served | What must be maintained |
|---|---|---|
| Native | Existing replica point, history, range and indexed latest-text views | Complete commands, retry records, per-voter projections, branch policy and log transfer |
| Renewable | An additional durable, branch-scoped two-unit store built from the authorized feed | All Native work **plus** subscription, duplicate frames, coverage index, packing, relocation, audit, ranking and reauthorization |
| Learned | Same additional store and checks | The existing fitted physical policy decides compression attempts; exact measurements and the deterministic savings guard still apply |

Native is the strong control, not an unindexed scan. Renewable
does **not** remove Native work from the transaction path. The
secondary serves the measured mixed reads; the native path also
remains available for checking, transactions and source replay.
We test actual transfer of the [storage policy](../storage-policy.md),
not a learned authority or an optimizer trained on these runs.

## The history and the breaks

The [workload](../../crates/reference/src/script.rs) records 80
ordered decisions, 67 update transactions and 228 versions including
two deletion facts. The other slots include two forks, five policy
changes, two read-only decisions, two conflicts and two uniqueness
refusals. There are **91,090** newly written payload bytes, **13**
excluded under the final erasure policy and **91,077** retained
logical bytes. Do not count replica, index or inherited bytes.

1. Fork two private branches at an old parent cut. Hold result
   pages and a partially acknowledged subscription. A refused
   consumer callback does not advance its position.
2. At slot 9 kill the publisher process after durable acceptance;
   at 10 kill it after application before the response. Re-elect,
   check that the decision already exists, then retry the same
   request. A changed intent must fail. The second late event ties
   the first on event time and wins on recorded order.
3. Certify two groups including a data-dependent second read,
   two-owner writes, an empty effective-range insert race, an
   existing key, a same-cohort uniqueness collision and read-only
   clients. Compare all intermediate positions and replay all eight
   original client transcripts again after promotion and restore.
4. Delete and restore privately and on the parent. Insert a
   nonmatching document: it changes the score of an existing hit
   without changing that version. An index of matching rows alone
   is not enough.
5. At 24, the root mirror reaches 12 deliveries. Capture a bounded
   authorized prefix; build a second format in a worker. The next
   four decisions advance the authority before activation. Catch up
   at 28, compare against complete replay and resume the old page
   against the new representation. The mirror translates source
   positions to local cuts, including positions skipped by the branch.
6. Remove voter 0's whole directory. Admit the mixed stream while a
   worker installs up to four decisions per window from the surviving
   pair and audit lanes walk both voter ledgers. Missing the second
   voter stops reads. The nonvoting learner's maximum observed backlog
   was 28; that is not the eight-position uncertain-decision bound.
   All 72 positions were installed before promotion. Group service
   and copying overlapped in 2–3 groups per arm.
7. Require the replacement to vote with a donor offline. Write to
   the fork. Resume the old range and ranking, finish the four
   historical deliveries and follow to **44** further parent
   transactions, without exposing private changes. Rejoin the donor
   under a new term and reject writes and reads on the old session.
8. Deny a key, withdraw a branch, regrant and logically erase.
   The private split begun at 73 cannot be promoted under the
   revised policy. Rebuild from authorized replay. Recheck old
   pins under current policy, not a backup's authorization.
9. Seal the closed generation-two quorum. Verify and restore 12
   stores (ledger, view and both owners per member), elect only in
   isolation and rebuild projections. In verification, remove one
   unit on **each of the three saved branches** in disposable copies
   of both renewable arms. Require missing coverage, a forged
   repair request and the old generation to be refused. Regenerate
   from the authority and recheck cuts 8 and 80.

In each arm the [prior input-stream oracle](../../crates/engine/tests/branches/oracle.rs)
checked actual decisions, versions, predecessors, contents, ordering
and scores. A [second implementation](../../tools/domain-oracle.nu)
reconstructed all 26 intermediate and 49 final-policy examinations
per arm from intents, including exact ranked results and feed
boundaries: **675** reconciled examinations. All nine executions
shared the normalized intent and answer digest
`ab399cd78e0386c358dd8f0fe35124dad9c52ea85f146fced89d748095464127`.
The domain-specific heads are compared within each run, never
silently normalized during service or restore.

## Where the time went

Offer 12 groups of four transactions every 125 ms, independently
of earlier ACKs. Each group adds 7,552 bytes. Measure from **scheduled
arrival**, not from admission to the writer. The 40 ms group deadline
and 1.5 s drain are local falsifiers, not production SLOs. With only
12 samples per arm, nearest-rank p99 is the maximum. The first
trial was followed by two repeats after strengthening projection
verification; retain all results.

| Trial | Arm | Timely / 12 | p99 ms | Refresh s | Reads s | Drain s | Useful B/s through drain |
|---|---|---:|---:|---:|---:|---:|---:|
| 1 | Native | 12 | 32.27 | 0 | 0.142 | 1.444 | 60,416 |
| 1 | Renewable | 1 | 573.34 | 1.336 | 0.417 | 2.071 | 43,752 |
| 1 | Learned | 1 | 571.17 | 1.327 | 0.419 | 2.067 | 43,836 |
| 2 | Native | 12 | 32.64 | 0 | 0.137 | 1.447 | 60,416 |
| 2 | Renewable | 1 | 594.38 | 1.332 | 0.427 | 2.091 | 43,336 |
| 2 | Learned | 1 | 606.15 | 1.345 | 0.432 | 2.106 | 43,022 |
| 3 | Native | 12 | 31.74 | 0 | 0.141 | 1.445 | 60,416 |
| 3 | Renewable | 1 | 593.03 | 1.336 | 0.425 | 2.091 | 43,348 |
| 3 | Learned | 1 | 601.90 | 1.343 | 0.433 | 2.098 | 43,191 |

The maximum **start-to-ACK** was below 35 ms in every arm. That
number hides a queue. After each ACK the request loop refreshes
the projection and checks current results before starting the next
group. With the extra projection, measured refresh plus reads alone
took **1.746–1.776 s**. Even deleting every foreground write from
that serial schedule while keeping the measured intervals fixed
would not fit 1.5 s. This is not a lower bound for an asynchronous
design. Nor is 60,416 B/s a saturation measurement: that was the
entire offer, about 0.0604% of the 100 MB/s planning scenario.

All arms charged for reads, audit, transfer and a membership switch.
The 12-store primary backups were 6,451,200 formatted bytes each.
Across all arms the measured promotion barrier took 12.8–20.9 ms;
recovery at acceptance took 56–65 ms, versus 29–33 ms after
application. Backup verification opens private restored copies,
not the evidence. Store bytes, allocated blocks, modeled local
message bytes, process I/O and cost labels are separate counters;
do not add them as though they describe disjoint devices.

## Transfer of the learned policy

On the initial independent calibration split, 68 attempts versus
105 realized the same 322,895 B of savings. On actual derived frames
all 386 eligible rule attempts per run were worthwhile. The model
made **525** inferences across three deployments, withholding **307**
useful attempts, saving **zero** wasted attempts. Missed savings
were 57,089, 56,648 and 54,112 B respectively, **167,849 B** total.
This is the measured counterfactual on the exact frames, not a
monetary or device-write estimate. The program also times inference
and labels, rejects malformed artifacts and switches back to the
rule before policy-rebuild work. Rollback is an exercised control,
not a demonstrated automatic drift detector.

Do not tune this model on the failed workload. For these frames
there was no opportunity to skip a wasted attempt. Keep the rule
and test for useful headroom again on genuinely different,
independently permitted inputs.

## Joint gate, not nine separate success claims

| Goal | Observed on this history | Still unestablished |
|---|---|---|
| G01 | Automatic split, verified catch-up, packing and relocation; 47 moves and 42 packs per renewable arm | Bounded retirement and administration under indefinite growth |
| G02 | Exact arrivals, durable outcomes, queue and service tails, concurrent work | Sustained representative load and approved operating limits |
| G03 | Ordered check, dynamic reads, phantoms, uniqueness, read-only and durable retry outcomes | General serializability verification and cross-site publication |
| G04 | Two writable siblings and parent, older cuts and private deletion | General branch graphs, safe physical reclamation and independent tenants |
| G05 | Current, effective, historical, unknown and withheld answers through physical changes | Large cold histories under the intended failure profile |
| G06 | Bounded response pages and continuation across replacement | Bounded total work for arbitrary skewed ranges |
| G07 | Independent exact scores after selection, including changed corpus statistics | Large-corpus ranking cost; the mirror scans and sorts |
| G08 | A lagging consumer, backpressure, position gaps and follow after promotion | Long-lived independent consumer fleets and uptake limits |
| G09 | Real model actions, rule, rollback, copies, counters and measured policy loss | Safe autonomous advantages, energy and complete fleet economics |

`qoredb-goals assess --screen` refuted all nine arm reports as
synthetic. This is deliberate: the reference produces no fabricated
holdout, external inventory or 49-check qualification record. One
host, cooperating owners, sync assumptions, a single replacement,
small IDs, finite workload, fixed arm order, local files and process
loss do not establish independent storage failure or power-loss
safety. Logical redaction is **not** destruction of old bytes.
The full [multi-PB qualification](../baseline-multipb.md) remains open.

## Decision and verification

Keep the [integrated reference](../../crates/reference) and all the
failure checks. Do not make the additional copy the default. Test
whether a derived path can **replace** work or catch up on a separately
bounded lane with an explicit current-read fallback. First measure
its steady and burst debt, including verification and revocation.
Stop if the fallback simply hides unserved demand, or if the new
dependency remains on the critical path. Keep competing authority
architectures in the [comparison](architecture-frontier.md).

The [replay](../../tools/domain-replay.nu) accepts the extracted
evidence directory, a fresh destination and optional `--bins`.
It repeats 39 negative controls, restores all nine subjects,
recomputes the [service bills](../../tools/domain-bills.nu) and
checks the [joint evidence](../../tools/domain-evidence.nu) against
the decision. It does not pretend to reproduce a measured duration
by running a synthetic clock. See the [operator guide](../reference.md)
to generate a new observation instead.

Evidence SHA-256 `928551727cf53de706d35513dea65649caf917b66c6ed936d432f03ce81390be`.
Observation 27:
`observation-d3d7dac8ac5c6c7a4a02b6a204fa24c5e1cf4b8de1af8bae0be3262a50e1dd16`.
