# Prefix 020 — a private version is not a client's next input

**Execution and external release have different constraints.** With
known server operations, preparing one disposable successor raised
the modeled 32 µs timing result from 87 to **142 of 192** calendars.
Requiring each next hot input to follow a client reply and a 16 µs
turn left **100**. This is not a feature that converts interactive
work to server programs. The two workloads supply different facts.

The strongest modeled server path covered all 48 State calendars
only after moving the large bodies onto eight parallel data paths
per owner. The actual local dispatch and verification test missed
the required time **in every measured frame**. No new durability
mechanism or production throughput is demonstrated.

[Protocol](prefix-protocol.md) · [inputs](prefix-plan.json) ·
[solver](prefix-space.md) · [striped follow-up](prefix-stripes.md) ·
[tie test](prefix-tie.md) · [recovery](../../crates/goals/src/bin/prefix-history.rs)
· [decision](prefix-020.json)

## Keep positions and choices intact

Use the exact [Mix 017](mix-017.md) offers, staging, serial prices,
arrival reservations, pending bytes and deadline commitments. Each
10 ms frame still has 1 MB of useful payload, 209, 1,005 or 1,801
separately positioned outcomes, a 1 MB pending budget, 20% reserve,
1 ms small and 8 ms bulk reply limits clipped to frame end, and an
8 µs post-close first read. The four arms are body-indirected FIFO
Journal, Sliced transfer, inline State and separately staged bulk
Split. The 256 additional calendars are the earlier Mix transfer
set, not unseen production traffic.

The small lane may contain a hot update in each quartet. It sees
the exact earlier value. No failed insertion contributes a write.
The fifth request in a joint case must wait for the first bulk
position to be final **even for server-owned commands**. All jobs
including read-only and conflict outcomes consume positions. A
publication step covers the decision and matching applied state
at both live owners. Keep the eight-position experimental limit.

In Pipeline a second worker prepares one private successor while
the publisher closes the preceding wave. The successor has **no
votes and no visible effects**. Losing its parent invalidates that
work. This doesn't permit a second uncertain publication. It does
require separately available preparation and publication capacity.
The ordered log and prepared-state approach get identical permission
to do this. At equal readiness and prices the timing model cannot
distinguish them.

## What the calendars admit

Times are assumed fixed service per wave **before** reserve. The
counts are exact for the finite model, not measured transactions/s
or probabilities. A zero-price miss is still a miss.

| Contract | Impossible even at zero | 8 µs | 16 µs | 32 µs | 64 µs | Transfer at 32 µs, of 256 |
|---|---:|---:|---:|---:|---:|---:|
| Solo: one decision, allow preparation overlap | 20 | 56 | 56 | 38 | 0 | 0 |
| Cut: original Mix, at most one hot member | 20 | 138 | 132 | 87 | 56 | 114 |
| Fold: allow known dependent updates in the group | 20 | 160 | 136 | 105 | 56 | 142 |
| Stream: prepare as ready, no publication overlap | 20 | 161 | 136 | 105 | 56 | 142 |
| Pipeline: known commands, one private successor | 20 | 167 | 166 | **142** | 56 | **200** |
| Public: hot predecessor must be final | 20 | 148 | 138 | 100 | 56 | 126 |
| Client: also wait for its 8 µs reply | 28 | 138 | 116 | 100 | 56 | 124 |
| Turn: add 16 µs per external choice | 58 | 114 | 114 | 100 | 54 | 124 |
| Mixed: every fourth hot edge needs the full turn | 29 | 146 | 138 | 122 | 56 | 156 |
| Free preparation, still pay readiness and finality | 16 | 174 | 172 | 152 | 56 | 202 |

On the 87 matching Cut and Pipeline fits, worker service remained
**66.811 ms summed**. The Pipeline witnesses hid 28.913 ms under
publication. Their summed publisher occupation was 246.000 ms versus
433.120 ms on Cut. These are example schedules minimizing finish
time, not a second optimization for least occupation. Across all
142 Pipeline successes, 70 shared a wave between hot operations.
There was no waiver of the 8 µs hot lookup charge. Reservations
for external choices still consume the original pending budget;
their input may not yet exist and their deadlines are not moved.

Even with advance knowledge, Pipeline covers only **44 of 48**
distinct original workload profiles if allowed to pick the best
of all four arms per profile. The uncovered four all have 180
simultaneous small arrivals, with the fifth dependent on bulk.
State was the only arm with any nonnegative solution on every
profile. In contrast, Free eliminates worker cost but still misses
40 of 192 individual calendars because staging, gates and the
required number of steps remain.

Zero-timer causal deadline-first packing covered 132/142 feasible
Pipeline cases and 92/100 Turn cases. A fixed 32 µs wait gave 130
and 90. On the transfer set the same pairs were 184/200 for both
Pipeline timers, and 112 vs 94 of 124 for Turn. Don't confuse the
offline bound with a deployable rule.

### Keep the same storage case

The [joint check](../../crates/goals/src/bin/prefix-joint.rs) joins
each result to its own [Topology 019](topology-019.md) calendar,
not the cheapest arrangement from a different row. Uniform page
demand, uncompressed payload, no audit overlap:

| PB | Layout and residual repair link | Storage fits | Cut | Pipeline | Pipeline causal, no timer | Turn |
|---|---|---:|---:|---:|---:|---:|
| 2 | Array8, full | 176 | 87 | 133 | 123 | 100 |
| 2 | Array8, quarter | 168 | 87 | 128 | 118 | 95 |
| 2 | Triple8, full | 100 | 73 | 82 | 78 | 74 |
| 2 | Pair4, full | 0 | 0 | 0 | 0 | 0 |
| 10 | Array8, full | 192 | 87 | 142 | 132 | 100 |
| 10 | Triple8, full | 192 | 87 | 142 | 132 | 100 |

The modeled improvement exposes another cost: at 2 PB with Array8
and a throttled helper, separate reads of a full guard page leave
106 Pipeline fits. Using the measured synthetic Blend packet
fraction instead of raw leaves 142 at the ordinary guard price.
There is no permission to assume that fraction or eight independent
sites for a real domain.

## A sharp separation on the same burst

State calendar 190 has private inserts, a hot key and the joint
bulk prerequisite. The maximum price is 3,705 ns for Cut, 7,250
for Fold, **28,892** for Pipeline, 6,192 for Public and **21**
for Client. Turn and Mixed fail even at zero. One external edge
per quartet of hot updates is not a small slowdown when it sits
on the critical chain.

For Turn, even 44 external waits of 24 µs exceed the first
992 µs close deadline before doing any work. For Client at the
32 µs probe, the chain of 45 hot updates alone requires at least
`45 × (11,450 + 40,000) + 44 × 8,000 = 2,666,250 ns`.
This is a conditional conflict between the offered calendar and
causality, not a universal client latency limit. A real workload
must distinguish independent sessions, server-owned conditions
and actual client turns. A prediction cannot make an absent
client choice authoritative.

### Why the second burst matters

Now return to **known commands**, with the same 32 µs step.
At least 176 positions follow the bulk close; they require at
least 22 more waves. Including the bulk wave leaves at most
72 µs to prepare the bulk alone. A stronger one-burst argument
in the [first follow-up](prefix-stripes.md) bounds its pre-reserve
cost by 25,600 ns. The exact search gave **13,896 ns**.

The next 180 small requests arrive only 900 µs later. To close
360 small decisions and their prerequisite by 1,892 µs, if bulk
work exceeds 12 µs after reserve only 46 waves can fit. The bulk
must be in wave one, and the first eight small jobs must all be
done through wave two. The second quartet costs 14,630 ns and
cannot start before the bulk closes. The [two-deadline proof](prefix-tie.md)
bounds after-reserve bulk work by 17,370 ns. The schedule attains
it: bulk alone closes at 57,370 ns, eight small jobs finish
preparation at 72,000 ns, their wave closes at 112,000 ns, and
wave 24 closes at exactly 992,000 ns.

## Move the work, then charge it

Only on the 48 State calendars and their 64 transfer counterparts,
split the 100,000 B body over `k` independent 1 GB/s paths at each
owner. Pay for the slowest stripe, 160 B of metadata and, for
multiple stripes, `64k` B of temporary checked receipts, including
pending pressure and read/write traffic. No splitting the decision.
Keep the step price. Both the log and the state publisher could use
these paths. This is **additional infrastructure**.

| Paths per owner | Bulk worker ns | Pipeline | Turn | Mixed | Greedy | Lead | Fill | Transfer Fill, of 64 |
|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| 1 | 100,160 | 40 | 28 | 36 | 30 | 32 | 32 | 50 |
| 2 | 50,288 | 42 | 30 | 38 | 42 | 40 | 40 | 62 |
| 4 | 25,416 | 44 | 30 | 38 | 44 | 44 | 44 | 64 |
| 8 | 13,172 | 48 | 32 | 40 | 46 | 44 | **48** | **64** |

Lead sends the first immediately available bulk alone, then
flushes a partial group if the publisher frees at the same instant
as the next head. It regressed on two eight-path cases. Fill,
tested separately after that result, lets the tied job in first.
It reached 48/48 and 64/64 at eight paths. It also lost two
primary cases at two paths and two transfer cases at one path
relative to Greedy. **Neither is a universal replacement.**
On the nine-bulk control, Greedy finished at 81,600 ns, Lead and
Fill at 80,200; all met 82,000. These are not new blind holdouts.

The eight-path Fill witness in 190 uses 226 waves and hides
6,568,870 ns of 6,599,965 worker ns. Peak pending is 267,352 B.
There is only **905 ns** of slack on the first deadline. Delay
bulk readiness by 1,000 ns and the offline result falls to 47/48;
Fill falls to 46/48. And the original raw 2 PB Array8 resource
screen leaves only 44/48 at full speed, 40/48 with the slower
helper. Synthetic Blend fits all 48 in that resource model, not
all client turns.

### Measured prerequisite, not a storage benchmark

The local [receipt test](../../crates/goals/src/bin/prefix-gate.rs)
used 16 persistent workers, eight per simulated owner, on one
Threadripper 7980X. Each checked its slice of a distinct owner
copy. The coordinator dispatched and verified all owner- and
position-bound receipts against trusted expected commitments.
Issuer generation was timed separately. One warmup then 31
measurements per width, rotating order. No network, durable
write, index construction or billing measurement.

| Paths | Dispatch to verification µs, min / median / max | Median longest worker µs | Median summed worker µs | Median issuer µs |
|---:|---:|---:|---:|---:|
| 1 | 50.919 / 51.670 / 55.456 | 42.506 | 84.972 | 42.657 |
| 2 | 29.937 / 30.457 / 50.749 | 21.644 | 85.923 | 42.847 |
| 4 | 22.044 / 24.949 / 52.922 | 11.197 | 87.957 | 43.377 |
| 8 | 27.974 / 29.967 / 54.815 | 5.979 | 91.844 | 44.249 |

Even allowing perfect overlap of dispatch with the modeled byte
cost, only 22/31 at four paths and zero elsewhere met 25.600 µs.
**Zero of 124** met the binding 13.896 µs. Adding costs instead
of overlapping them gave zero at both limits. The fastest issuer
time alone exceeded 42 µs. The eight-path longest worker fit the
tighter bound in 30/31 samples, not all. Faster hashing alone is
not evidence of timely completion for the group. A trusted local
digest is neither authentication on an untrusted network nor
independent evidence of persistence.

## Two takeovers on actual files

The [physical trial](../../crates/goals/src/bin/prefix-history.rs)
crosses Solo, Log and Image, three input histories and five stops.
The server program knows `+7` in advance. Left and Right expose the
same read at position four after matching protection and installation,
then supply `+7` or `+13`. Their inputs and full on-disk manifests
before that acknowledgment match for every layout and stop. The
resulting hot values are 17 and 23. Program and Left agree on all
eight logical entries despite different submitted identities.

The grouped program commits positions 1–6 as one wave; a grouped
client commits 1–4 then 5–6. The second empty-range writer aborts,
the first updates two keys, a read-only result has its own position,
the child retains the digest of cut four, and withdrawal blocks an
old insert receipt without blocking an unrelated hot retry. This
checks an earlier pin, **not** general branch or erasure support.

Kill the writer after preparation, one vote, two votes, installation,
or an outgoing reply of uncertain delivery. Of three trusted voters
two suffice. Remove voter 1. A vote on 0 alone and a former majority
on 0 and 1 now expose identical surviving votes on 0 and 2. In all
nine paired comparisons, recovery protects the one possible proposal
on a distinct survivor before making it readable. Neither serving the
single vote nor discarding it is safe. The first coordinator then
goes away, along with the original submission, client files and
provisional material. Remove voter 0. The successor checks the
repaired voter set and returns the same answer without client input.

**All 45 histories** survived the kill and both takeovers with
matching order, current policy, exact retry and an independent
installed-record scan. An earlier harness exposed the continuation
label in its case file and could discard a lone vote. It was
rejected before the recorded run. The corrected trial uses an
exclusive local writer, one unresolved successor and no delayed
old writers. Conflicting or duplicated generations fail closed.
This is not a consensus proof, partition test or power-loss test.

| Layout, 15 cases each | Voter + install bytes | Repair bytes | Counted syncs | Positions replayed across both takeovers |
|---|---:|---:|---:|---:|
| Solo | 301,501 | 121,731 | 1,383 | 192 |
| Log | 170,981 | 70,766 | 513 | 200 |
| Image | 490,503 | 189,363 | 553 | 200 |

These are scoped file operations, including the publication journal
in sync counts, not all OS traffic. Image retains more state but
still replays for validation. At most eight positions were replayed
per takeover. The trial discarded 9,150 B of private candidates and
18 executed private positions; empty client placeholders count
bytes, not executed operations. Candidate agreement with the later
decision was checked after reconstruction; it was not credited
as an avoided replay.

## Primary work and reuse

Targeted primary reading, 2026-12-13. No paper's performance or
workload distribution transfers. [RCC](https://arxiv.org/abs/2607.19697),
§§IV–V, and [TXSQL](https://arxiv.org/abs/2504.06854), §4, motivate
private ordered updates with explicit consequences of abort.
[Mako](https://www.usenix.org/conference/osdi25/presentation/shen-weihai)
and [SpecLog](https://www.usenix.org/conference/osdi25/presentation/bhat)
separate internal visibility from external confirmation.
[Abadi et al.](https://www.cs.umd.edu/~abadi/papers/database-workloads.pdf),
§5, motivate preserving calls that cannot be converted to server
programs. [Autonomous Commit](https://dl.acm.org/doi/10.1145/3725328)
motivates testing a fast single-decision control rather than
presuming grouping always wins.

[Proof-of-Execution](https://dl.acm.org/doi/full/10.1145/3774322),
example 4.20, and [libDSE](https://www.usenix.org/system/files/osdi26-li-tianyu.pdf)
motivate checking surviving evidence across a second takeover.
Their failure models are not this experiment's. Keep the earlier
[interactive](interactive-012.md), [closure](closure-014.md) and
[release](origin-015.md) counterexamples, including replies whose
delivery cannot be inferred from the surviving data.

## Reproduce

In the project environment, `PRIOR` is the extracted Topology 019
archive, `GATE` the measured `gate.out` from Prefix 020. Record
a new CPU run only as a separate observation. Do **not** substitute
new elapsed times in a recorded replay.

```nu
let d = (^mktemp -d /tmp/opencode/qoredb-prefix.XXXXXX | str trim)
let mix = $d | path join mix.json
let topo = $d | path join topology.json
let ledger = $d | path join ledger.ndjson
let proofs = $d | path join proofs
let timing = $d | path join timing.out
let stripes = $d | path join stripes.out
let more = $d | path join stripe-proofs
let audited = $d | path join stripe-audit.out
let tie = $d | path join tie.out
let ties = $d | path join tie-proofs
cp ($env.PRIOR | path join mix.json) $mix
cp ($env.PRIOR | path join verified packet.json) $topo
cp ($env.PRIOR | path join ledger.ndjson) $ledger
cargo build --locked --offline --release -p qoredb-goals --bins
target/release/prefix-study $mix $proofs o> $timing
target/release/prefix-audit $mix $timing $proofs o> ($d | path join reverse.out)
target/release/prefix-joint $mix $timing $topo $ledger o> ($d | path join joint.out)
target/release/prefix-stripes $mix $proofs $more o> $stripes
target/release/prefix-audit stripes $mix $timing $proofs $ledger $stripes $more o> $audited
target/release/prefix-stripes tie $mix $proofs $ties o> $tie
target/release/prefix-audit tie $mix $proofs $audited $tie $ties o> ($d | path join tie-audit.out)
target/release/prefix-history ($d | path join cases) o> ($d | path join durable.out)
cp $env.GATE ($d | path join gate.out)
target/release/prefix-gate verify ($d | path join gate.out) o> ($d | path join gate-verify.out)
nu tools/prefix-evidence.nu $d ($d | path join verified) --recorded
nu tools/prefix-controls.nu $d ($d | path join negatives)
```

For a new CPU measurement use `target/release/prefix-gate` redirected
to a fresh `gate.out` and omit `--recorded`. The verifier recomputes
the commitments and checks sample order and counters, not elapsed-time
truth. The clock audit checked 4,480 boundaries with 8,293 reverse
feasibility tests and 1,792 causal schedules. Independent negative
controls rejected 17 altered scheduling proofs, nine gate changes,
seven history changes and five input, tie or no-clobber controls.
The [joint product profile](../baseline-multipb.md) is still open.
