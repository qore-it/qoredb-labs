# Origin 015 — is the limit the log, or what can disappear together?

**The same nine witnesses gave two different answers.** With any
one witness missing, the model permits a 32-position prefix while
leaving at most eight positions for takeover to resolve. With one
of three zones of three missing, it permits only eight. More writers
inside the same failure zones do not fix this particular constraint.

That is a bound on **information**, not a throughput result. Neither
placement qualified. The experiment found a useful new planning rule,
not a winning engine. The strongest pipelined log can use it too.

[Original protocol](origin-protocol.md) · [input](origin-plan.json)
· [separately frozen pipeline extension](origin-depth-protocol.md)
· [solver and proof](release-space.md) · [decision](origin-015.json)

## Start from different architectures

[Closure 014](closure-014.md) measured at least 1,380 µs of exclusive
voter service per position in acceptance alone. That particular
blocking implementation was too expensive for the illustrative 8 µs
budget. It **did not** show that a replicated order must cost that much.
In particular, a durable operation can overlap other work. This test
removed the old implementation and even granted free staging in the
first upper bound.

| Starting point | Best allowance | Distinguishing test |
|---|---|---|
| Pipelined log of outcomes | Overlap independent writes and execution; prebuild every root; allow arbitrary quorum rules. | What survives if a whole group of witnesses goes silent? What actually needs a prior durable completion? |
| Partitioned authoritative state | A lane may validate and install without a global writer. Merge for the stable domain stream. | A then B and B then A, with disjoint keys and nonoverlapping calls, produce identical local logs. No merger seeing only those logs can recover both real-time orders. |
| Protected programs or transcripts | Deterministically replay a validated order, not every execution step. | The same witnessed empty range leads a caller to choose 31 or 32. Omitting the choice loses the answer. Keeping it still does not install the serving state. |
| Preinstalled candidate history | Keep every intermediate root, including its retry, policy, temporal and delivery indexes, before the irreversible decision. | Can the uncertainty under loss be smaller than the prepared history? Can the voter safely activate a root without replaying its predecessors? |

A second lane control had a hidden first readiness bit and 14 later
positive bits. With contiguous publication the same observations
allowed either zero or 15 positions. One missing bit is **not** one
missing position. This refutes those particular lane representations,
not all partial orders. A guarded clock, shared witness, dependency
proof or gap-closure operation changes the evidence and must be priced.

### Research that changed the comparison

Targeted review, 2026-12-13. These are sources for assumptions, not
proofs of the hybrid or a claim of novelty.

- [FLEET, PVLDB 2025 §§4.2–4.3](https://www.vldb.org/pvldb/vol18/p1522-fan.pdf)
  permits scattered, out-of-order persistence. Give the control that
  freedom. A hole-free published prefix and finding it after log loss
  remain separate obligations.
- [Minerva, March 2026 preprint §§3.3–3.4, 5.9](https://arxiv.org/html/2602.21566v2)
  makes a consistent cut over multiple logs a serious alternative.
  Challenge a missing earlier batch and a caller's data-dependent
  choice instead of testing only one-shot programs.
- [Mako, OSDI 2025](https://www.usenix.org/conference/osdi25/presentation/shen-weihai)
  separates speculative execution and replication. Allow revocable
  work; do not confuse it with a durable receipt or a consumable event.
  [FuzzyLog](https://www.usenix.org/conference/osdi18/presentation/lockerman)
  motivates keeping physical partial order separate from both strict
  transaction semantics and the requested stable domain order.
- [Unaligned stream checkpoints](https://cwiki.apache.org/confluence/display/FLINK/FLIP-76:+Unaligned+Checkpoints)
  suggest capturing in-flight work instead of waiting for it.
  Persisting unresolved work is not the same as making its result
  directly selectable. [DURINN](https://www.usenix.org/conference/osdi22/presentation/fu)
  motivates testing visibility independently of persistence.
- The [trading transform](https://arxiv.org/abs/2101.07621) literature
  gives a way to challenge **all** fixed scalar weights, not just equal
  votes. [Conflict prediction](https://arxiv.org/html/2409.01675v1)
  motivates charging model and scheduling costs. First ask whether even
  a free selection can improve on the deterministic rule.

## Before publication is not the same as unresolved

Assume a fenced proposer and a protected parent cut. Assemble a
candidate from already invoked transactions, with their external
choices, exact reads and policy. Validate in order. Preinstall a
complete directly addressable root at each position on enough
independent stores to survive the fault. **Nothing is public yet**;
unused suffixes can be abandoned. If installing this state already
forces the outcomes, that earlier operation is the decision and the
analysis must start there instead.

Every witness can make one durable endorsement of the same generation,
manifest, parent and release rule. No mark waits for another in the
wave. A rule assigns a consecutive irreversible prefix to each possible
set of marks. Majority eligibility is necessary, not sufficient for
the whole candidate. An ACK also needs matching applied evidence on
a majority. Reads require current authority, not a raw prepared root.

For visible positives `V` and missing set `L`, the guaranteed prefix
is `R(V)` and the largest possibly chosen one is `R(V ∪ L)`. The
difference must fit eight **positions across the domain**. The
[framework](release-space.md#exact-finite-solution) finds the largest
possible release for every set. Each deletion of an allowed loss can
reduce it by at most eight. Count the fewest such deletions to reach
a subquorum and multiply by eight. This is exact for the finite model.
It is **not** permission to rename an unresolved 32-position batch
as a single vote.

| Marks | Declared loss | Quorum | All respond | Guaranteed | Best count-only guarantee |
|---:|---|---:|---:|---:|---:|
| 3 | Any one | 2 | 16 | 8 | 8 |
| 5 | Any one | 3 | 24 | 16 | 16 |
| 5 | Any two | 3 | 16 | 8 | 8 |
| 9 | Any one | 5 | 40 | 32 | 32 |
| 9 | One of three zones | 5 | 16 | 8 | 8 |
| 9 | Any pair of the first three, or one other | 5 | 32 | 24 | 16 |
| 11 | Seven overlapping triples or one other | 6 | 24 | 16 | 8 |
| 11 | Any one | 6 | 48 | 40 | 40 |

For example, nine isolated witnesses need five marks for the first
eight positions and one more for each additional eight. With eight
marks and one unknown, 32 are certain and eight are ambiguous. With
one zone missing, six marks may remain. Deleting a different zone
leaves only three: a subquorum. So those six can establish at most
eight. This compares two separately possible losses, **not** an
assumption that two zones fail simultaneously.

These guarantees require seeing every nonmissing witness. Nine with
one absent requires eight fenced replies on recovery, not merely five.
Do not deploy that table if arbitrary majority recovery is required.
Likewise, a surviving set of witnesses is not proof that the required
payload and every index root survived.

### An unexpected separation

In the synthetic eleven-mark overlap case, omit witnesses `{0,3,4}`
or `{0,1,2}`. Each remaining set must release at least 16 to attain
the guarantee. Omitting `{0,1,3}` or `{0,2,4}` instead bounds release
at eight. The latter are possible **arrival states**, not additional
allowed failure sets. Both pairs have identical total incidence for
each witness. No scalar weighting can put both high sets above a
threshold and both low sets below it. A small monotone table can.
This is a separation from a weighted threshold, **not** from an
ordinary log with arbitrary quorum predicates.

## Attack the takeover, not just the table

After fencing, install the certified lower root directly. Preserve
its evidence and propose the upper cut in a fresh recovery ballot,
adopting the possibly chosen tail. A terminal response cannot escape
until that result has a quorum and has been applied. If a previous
recovery ballot is visible, adopt the highest one **with its original
lower-bound evidence**. Older, unseen ballots cannot have had a quorum
if no acceptance intersects the new cover. Reject inconsistent terms,
stale marks, duplicate identities, missing roots and mixed lineage.

**Counterexample to retaining only the selected number:** in the
three-witness layout, the first election sees positives 1 and 2 with
witness 0 missing. It can prove eight and propose 16. A second election
sees only positive 2, with 1 missing and 0 checked negative. Its own
guaranteed floor is zero. Reacquiring just the accepted target 16 can
leave **16** positions to resolve. Retain the earlier proof of eight
and the charge is eight. Without that proof the budget broke in every
full-width layout and five of eight reduced-width layouts.

The [recovery model](../../crates/goals/src/bin/origin-recovery.rs)
checked 3,966,720 combinations of final mark set and two missing sets
at each of two widths. An earlier unseen mark may arrive after the
first fence only on a missing witness. First-ballot acceptance subsets
were grouped by whether the next cover intersects them: all acceptors
stored the same proposal. This represents 2,527,975,040 ballot
combinations per width, **not** billions of executed elections. The
model also changes the highest accepted term and exercises 12 refusal
paths per layout. A successor wave needs the full predecessor proof
on every mark. Without the link, losing the same set across two
independent waves can leave a 24–56 position gap.

The [history exercise](../../crates/goals/src/bin/origin-histories.rs)
materialized all 49 cuts of a 48-position candidate in memory and
compared each to separate scalar replay. Two writers saw `[10,12)`
empty and wrote different keys in it. Only the first committed.
The conflict and a read-only decision retained exact receipts without
emitting writes. Checks included a two-key transaction, effective-time
ties, a late correction, stale policy, redaction of an old cut and
feed, retry of all 48 intents, a private fork from position two,
and replacing a never-published suffix with different work.
Of 49,668 distinct survivor readings, **8,622** needed more than
eight positions from the base with only inputs and no installed
state. The ready-cut abstraction stayed within eight throughout.
This does not establish crash-atomic multi-index installation or the
cost of retaining those roots. Missing state refused rather than
serving an older answer. The earlier engine tests are not evidence
that this new architecture implements ranked search or online moves.

## What if the log is fully pipelined?

This [separate extension](origin-depth-protocol.md) was frozen **after**
the one-wave result. Allow any number of in-flight operations. While
zone C has no new evidence, require progress on A and B. Either active
zone can then disappear with C returning at its old state. Everybody
can lose volatile memory. No other source of authority survives.
All downward-closed sets of durable events must be possible crash
cuts. This last assumption matters: an atomic operation spanning
zones could exclude some cuts.

Assign an event height one initially. A same-zone predecessor passes
on its height. A prerequisite in the other zone contributes its
height plus one. Take the maximum. Only count a dependency when the
second event **cannot be durable** unless the first was already
durable. Let `a,b` be the greatest heights in A and B (zero if empty).

The search led to a tighter result than the initial conjecture. **The
exact information ceiling is `8 × min(a,b)`**, not the number of
writers, operations, machines, bytes or network round trips.

1. Keep the zone with smaller maximum `h` and just its required causal
   past in the other zone. That survivor cannot tell the cuts apart.
   Every retained event in the other zone has height at most `h−1`,
   because it precedes a crossing. Repeat until one zone alone remains.
   The latter releases zero. At most `h` steps of eight are possible.
2. Conversely the two maxima differ by at most one: an alternating
   path of height `h` has an opposite-zone predecessor of height at
   least `h−1` when `h>1`. Keeping a survivor fixed thus allows the
   minimum to vary by at most one. The minimum is monotone and zero
   on single-zone cuts. It attains the ceiling in this model.

The [cut graph](../../crates/goals/src/release_space/causal.rs) used
shortest paths to a single-zone history, not that formula. All
6,128,508 cuts across 310,404 topologically indexed two-coloured
orders through six events agreed. The [independent test](../../crates/goals/tests/origin.rs)
generated raw edge sets, deduplicated their transitive closures and
walked opposite-colour ancestors backwards. Sixteen independent
events gave only one step over 65,536 cuts. Paired dependent layers
attained the bound from one to eight steps. The linear-time `Depth`
calculation is a planner, **not** a commit implementation.

## What would have to be true?

The [price model](../../tools/origin-price.nu) uses 100 MB/s, 20%
reserve and initially 1,000 useful bytes per position. These are
planning assumptions, not owner requirements. A serial 200 µs cycle
needs 25 positions. This is not a 200 µs response target.

| Cycle µs | Positions required | Layouts not ruled out after loss | At half useful bytes |
|---:|---:|---:|---:|
| 32 | 4 | 8/8 | 8/8 |
| 64 | 8 | 8/8 | 5/8 |
| 128 | 16 | 5/8 | 2/8 |
| 200 | 25 | 2/8 | 0/8 |
| 256 | 32 | 2/8 | 0/8 |
| 500 | 63 | 0/8 | 0/8 |
| 5,521 | 691 | 0/8 | 0/8 |

The last row rounds up Closure's best acceptance-only group occupation
(88,327 µs over 16 groups). It is **not** a bound on another device.
With one zone silent, the causal result requires one more layer every
64 µs on average, or 32 µs at half useful bytes. If each new layer
really requires 200 µs, that profile cannot sustain the illustrative
load. If most of a wait is on independent work, do not charge it as
that dependency. The ceiling is attainable only as information;
physical feasibility can be worse.

**Where the cost moved:** the two layouts left at 200 µs require
nine or eleven witnesses with only one missing. They allow 56 and
120 µs respectively for **all** additional serial work. A second
serial 200 µs step rules both out. With three ready copies and even
just 64 B metadata and one 8 B root offset per position, foreground
staging alone writes 321.6 MB/s. If serialized into the leftover
time, it needs 1.84 or 1.07 GB/s respectively, before validation,
sync, formation, authorization, abandoned candidates or indexing.
At full waves all-witness fan-out is 28,125 or 27,500 marks/s.

For growth, model those three histories plus one repair copy and
retain 64 B per witness per wave. Add verification every 30 days,
moving 0.1% of one copy daily, 200 MB/s of reads, one subscriber
catching up 30 days in ten while growing, and one 450 GB repair
in 900 s. Across the eight placements the optimistic read totals
are 4.48–4.52 GB/s at 2 PB and 17.86–18.07 GB/s at 10 PB. Fixed
10 GB/s with reserve fails at 10 PB; provisioning 5 GB/s per
logical PB passes this floor only. These prices exclude the actual
indexes, retained forks, write contention, transfers of replacement
roots, training, compute and energy. Wider cross-zone redundancy
may require additional copies of the data, not just more witnesses.

**No release predictor.** For the same facts and fault family, the
deterministic table attains the pointwise maximum even against free
selection with future information. The two eight-position gains over
count-only rules disappear against that table. This says nothing
about learning placement, workload correlations or staging policy
under a separate authorized experiment.

**Decision: pivot.** Do not build a nine-witness engine on a
single-loss assumption, or tune the old voter. Separate the
experimental eight-position limit from the product requirement for
bounded recovery. Keep the limit in force. The next useful comparison
must measure the actual irreversible dependency and the cost of
directly usable state, or show an authority primitive that changes
the possible cuts without concealing its own recovery.

## Reproduce

From the project environment:

```nu
let w = (^mktemp -d /tmp/opencode/qoredb-origin.XXXXXX | str trim)
let p = 'docs/research/origin-plan.json'
let out = ($w | path join release-space.out)
cargo test --locked --offline -p qoredb-goals --test release_space --test origin
cargo build --locked --offline --release -p qoredb-goals --bins
target/release/qoredb-goals release-space --plan $p --json o> $out
nu tools/origin-check.nu $p $out
nu tools/origin-check.nu --controls $p
target/release/origin-histories $out o> ($w | path join histories.out)
target/release/origin-recovery $p o> ($w | path join recovery.out)
target/release/origin-depth o> ($w | path join online.out)
nu tools/origin-price.nu $p $out $env.CLOSURE_014_CASES o> ($w | path join price.out)
nu tools/origin-evidence.nu $w ($w | path join packet.json) --recorded
```

`CLOSURE_014_CASES` names the prior digest-bound release `cases.ndjson`,
also archived as `previous/cases.ndjson`. The finite calculations do
not use a live cluster or a sealed research holdout. The independent
checker rejected 32 alterations and accepted three valid controls;
18 additional altered study packets and an existing destination were
refused. No result here is multi-PB qualification.
