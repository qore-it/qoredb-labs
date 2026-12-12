# Does predicting the next read beat forwarding it?

**Not enough to justify training on this evidence.** When the pointer
owner could continue the read locally, exact forwarding matched perfect
foresight. With a remote destination, even the best table selected in
hindsight never passed a case that every fixed control failed. Only one
workload shape saved work at both traffic prices. The smaller saving was
**5 ticks over 32 transactions** before paying for prediction.

This is a finite comparison under [frozen assumptions](dependency-protocol.md),
not measured network latency, a trained model or a product qualification.
No private trace, owner data or research holdout was used.

## What information was available?

The transaction reads a pointer and checks that the **selected** range
is empty before publishing two effects and a receipt. The dispatcher
has a public cue `h` and a bit `p`: did the previous completed destination
differ from its cue? It cannot use the next pointer value, the profile,
the position in the trace or a different domain's or branch's history.
The simulator supplies a declared address only in the declared profile.
On the private fork, access to a destination requires the pointer grant,
including for the future-address oracle.

We compared serial client requests, exact forwarding, full permitted
batching, fixed left or right guesses, the cue with client or server
fallback, and two one-bit rules. `Persist` predicts `h XOR p`; `Toggle`
inverts that prediction. Both wait for the **actual** result before
updating the bit. All nine rules have the same launch, placement and
permission constraints as the candidate. Their best result per cell
is also a hindsight choice, not a live strategy selector.

For each `(h,p)` state allow forwarding, guessing left or right, and,
when two initial reads fit, fetching both. The experiment enumerated
every fixed mapping: 81 or 256 per ordinary cell, one effective choice
in declared and private cells. That is **8,104 maps across 64 cells**,
each evaluated at zero and one extra tick per dispatch. This bounds
what *this interface* can buy, not what a longer history, other features,
an adaptive policy or a different protocol could do.

## Why the control matters

For the client, a pointer round trip followed by a destination round
trip is four one-way hops. If the pointer owner can forward the actual
request immediately, the remote path is three hops. The pointer proof
travels back in parallel. With local continuation the path is two hops,
the same as a correct permitted prefetch. A model cannot remove an
external user's decision, claim a private grant early or replace checking
the real predicate.

Every request pays twelve fixed ticks for freshness, validation and
durable publication, plus four per critical-path hop. A pointer and
one target cost 256 logical bytes. A second target pair, including
an unused guess, brings the total to 384 bytes and adds price `b` (1
or 4 ticks). These prices are scenarios, not measured byte costs.
The model assumes P knows the authoritative destination generation;
directory work is not priced as a separate network service.

For a remote range and a one-address prediction with miss probability
`m`, work is `20 + (4 + b)m + C`, where `C` is prediction overhead.
Forwarding costs 24; a legal full batch costs `20 + b`. Thus, at zero
overhead and price 1, a guess has to miss **less than 20%** of the time
just to beat batching, not merely beat a random guess. With only one
slot or price 4 the comparisons differ. For the absolute mean gate the
condition is `(4 + b)m + C ≤ 1.6`, before checking queues.

For each permitted information cell with `n` offers and `l` left and
`r` right destinations, the remote minimum penalty above `20n` is:

```
min(4n, (4 + b) min(l, r), b n)
```

Omit the last term for one slot and use only `4n` without advance
permission. The declared address needs no penalty. The count bound
does not certify peak response; replay the policy in offer order.

## Results

Each cell has 32 offers at 24 ticks apart on one serial lane. Pass
requires every ACK correct, at most **21.6 ticks mean work** (691 total
integer ticks or fewer), and **32 ticks maximum** offer-to-ACK. Report
debt at the next offer as well, not just the drained state.

| Placement | Passing fixed control available | Best table, free | Best table, +1 tick | Permitted future oracle |
|---|---:|---:|---:|---:|
| Near | 32/32 | 32/32 | 32/32 | 32/32 |
| Remote | 23/32 | 23/32 | 16/32 | 28/32 |

The table passed **exactly the same 55 cells** as the fixed controls
when free. The future oracle passed five additional cells. That gap
requires information the model does not possess. On the private fork
even perfect foresight cannot legally launch early.

| Remote shape | Fixed passes out of four (two widths × two prices) | What changed the decision |
|---|---:|---|
| Declared | 4 | A known target is directly schedulable. |
| Predictable | 4 | Inverting the last residual was exact without training. |
| Ambiguous | 1 | Each permitted state contains four left and four right outcomes. Only cheap full batching passed. |
| Changing | 4 | Repeating the last residual missed three phase transitions. |
| Spaced | 4 | Using the cue was sufficient; a table helped only with cheap extra traffic and two slots. |
| Burst | 4 | The sole shape with a zero-cost improvement at both prices. |
| Mixed | 2 | Selective batching lowered work with cheap traffic but did not close the expensive cells. |
| Private | 0 | Exact remote forwarding consumed 24 ticks, leaving no slack. |

**The burst ceiling is small and reproducible by a rule.** With either
width the selected table `LLRL` means “after a disagreement, choose
left; otherwise follow the cue.” The map entries are in `(h,p)` order
`00,01,10,11`. It missed once rather than `Persist`'s twice, moving
8,320 instead of 8,448 logical bytes. This pattern was discovered
*after* inspection; it is not independent evidence of learnability.

| Price | Best fixed work | Best free table | Best +1 table | Strict break-even overhead per offer |
|---:|---:|---:|---:|---:|
| 1 | 650 | 645 | 677 | `< 5/32` tick |
| 4 | 656 | 648 | 680 | `< 8/32` tick |

The tighter average allowance is **0.15625 tick**, less than 4% of one
modeled hop. The uniform extra tick is a sensitivity check, not a lower
bound on real inference cost. Seven individual cells improved when
free; none improved with the charge. Any future challenger must beat
the equivalent small lookup/rule, not just `Persist`.

### Same hit rate, different failures

At price 4, remote, one slot, following the direct cue with server
fallback gave **28/32 hits** in both cases. Both used 8,704 logical
bytes and 672 total ticks.

| Four misses | Longest run | Peak queue wait | Maximum offer-to-ACK | Debt at next offer | Verdict |
|---|---:|---:|---:|---:|---|
| Spaced | 1 | 4 | 28 | 4 | Pass |
| Clustered | 4 | 16 | 40 | 0 | Fail |

Checking only the mean, hit rate or final backlog would miss the
failure. Waiting for a client round trip instead raised the clustered
peak to 56. These are exact maxima of the specified schedules, not
production percentiles.

## What stays outside prediction

The [protocol model](../../crates/engine/tests/dependent_reads/protocol.rs)
discards wrong guesses. A full or uncovered wrong range cannot decide
the transaction. It checks the pointer revision, actual range version,
empty predicate, ownership generation and labelled scope. A stale
owner supplies no value: retry within the byte cap or refuse. A
transient insertion/deletion with an empty endpoint still changes the
predicate revision. The controls also reject misbound replies, stale
policy, cross-scope history and changed intent. An interrupted append
leaves no ACK; a completed append with a lost ACK returns the same
receipt despite a later conflicting state.

The toy journal models one indivisible append. There is no replication
implementation, timing experiment or proof about arbitrary interactive
programs here. Failures are safety controls, not credited as cheap
successful transactions. Multiple concurrent lanes, variable payloads,
directory churn and background contention would require separate evidence.

## Prior art and disposition

[RPC Chains](https://www.usenix.org/conference/nsdi-09/rpc-chains-efficient-client-server-communication-geodistributed-systems)
shows why the control should be allowed to forward from the server.
[Houdini](https://vldb.org/pvldb/vol5/p085_andrewpavlo_vldb2012.pdf)
uses transaction-path models to choose optimizations; predicting a
stored procedure's behavior is not evidence of extra information for
this interface. [Calvin](https://doi.org/10.1145/2213836.2213838)
also makes footprint discovery and rechecking relevant. No performance
number or correctness proof transfers from those systems.

**Pivot to the cost of locality.** Don't train a destination predictor
from these shapes or add features until there is independent permitted
evidence. The near path looks attractive because the model *assumes*
the right data is there. [Locality 005](locality-005.md) subsequently
priced the writes, validation, branch and renewal work that assumption
moves elsewhere. See the [campaign](../campaign.md) for the current question.

## Reproduce

In Nushell from the project root with the development environment active:

```nu
let work = (^mktemp -d /tmp/opencode/qoredb-dependency.XXXXXX | str trim)
cargo test -p qoredb --test dependent_reads --offline --locked -- --nocapture --test-threads=1 o> ($work | path join model.log)
nu tools/dependency-evidence.nu ($work | path join model.log) ($work | path join cells.ndjson)
cargo build -p qoredb-goals --bin qoredb-goals --locked --offline
target/debug/qoredb-goals record-design --archive ($work | path join designs) --plan docs/research/dependency-protocol.md --decision docs/research/dependency-004.json --evidence ($work | path join cells.ndjson)
```

The [verifier](../../tools/dependency-evidence.nu) reconstructs the
inputs, replays reported policies and queues, checks the independent
work bound, and pins the [decision](dependency-004.json) to the plan
and ordered case file. Separate offline enumerations also matched all
64 cells' totals, passing minima and peak tie-breaks. This is a
non-promoting observation.
