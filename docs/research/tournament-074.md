# D074 · Can program search change where transactions are decided?

**Keep the constructive search as the baseline. Do not select a
database architecture yet.** The generator found 26 programs that
met bounded semantic and conditional price requirements, including
14 distinct dependency structures outside the four controls. These
are executable **models**, not 26 production databases. Nothing
here closes D073's measured clock gap.

[Frozen plan](tournament-plan.json) · [Protocol](tournament-protocol.md) ·
[Primary sources](tournament-sources.md) · [Replay](tournament-replay.md) ·
[Decision](tournament-074.json) · [Verification](../verification.md#protocol-discovery-tournament--2026-12-20)

## What was generated

The [compiler](../../crates/goals/src/tournament/grammar.rs) combines
two independent sources of validation facts, a remedy for each missing
or stale source, key placement, serving layout, message scheduling and
the object protected by agreement. The [interpreter](../../crates/goals/src/tournament/protocol.rs)
can validate **before** accepting outcomes, replay **after** accepting
closed inputs, or prepare effects at both owners and bind them to a
common close. A generated owner machine can supply facts before the
final order in any of these arrangements. The choice changes what must
survive a crash. No program gets to supply its own expected answers.

There were 22,500 raw expressions, 13,214 after eliminating dead
instructions and 1,155 structural signatures after dropping layout
and partition labels and canonicalizing actor exchange. This last
count is a grouping rule, not a proof of semantic equivalence or
novelty. The search **did not execute every expression**.

## Which proposal methods helped?

Each method got three seeds, 32 development calls and 16 frozen
proposals per seed. The challenge graphs were not evaluated until
all 12 proposal streams had been frozen. The graphs are public and
synthetic, not a blind external holdout. Programs were checked on
both sets. Repeated proposals across seeds or methods get no extra
credit in the distinct counts.

| Proposer | Exact slots / 48 | Funded slots / 48 | Distinct funded codes | Structures outside controls | Exclusive structures | Proposal work |
|---|---:|---:|---:|---:|---:|---:|
| Enumerative walk | 13 | 2 | 2 | 2 | 0 | 23,360 |
| Constructive heuristic | 48 | 18 | 16 | 10 | 7 | 39,168 |
| Evolutionary search | 28 | 4 | 4 | 2 | 1 | 85,632 |
| Neural generator | 25 | 6 | 6 | 4 | 2 | 1,327,512 |

The heuristic builds in a journal or checked shadow rather than
hoping a lost primary will answer a retry. Evolution crosses elite
programs and repairs failed lanes. Eight viable development structures
missed by the enumerative training prefixes established search
headroom before neural training. They were not given to the network.

The [357-parameter network](../../crates/goals/src/tournament/neural.rs)
generated an instruction at a time, conditioned on the earlier
instructions and token position. Each seed trained for 32 bounded
reward updates through both layers. It alone found two signatures:
two early machine symbols backed by journals, and transcript replay
with one voter lookup and one shadowed early state. Neither was a
measured performance win. The work column counts estimated operations
and parameter visits under the same ceiling, not energy, dollars or
time. The network cost substantially more and found fewer structures
than the heuristic. Do not promote it or tune it on these examples.

## Where the proposals failed

After deduplication there were **182** frozen proposals, **105**
passing development, **104** passing both semantic suites, and **26**
also fitting the common price. The 14 new structures are a subset
of those 26 after removing control signatures and duplicates.

| Protected object | Distinct proposals | Exact and available | Also funded |
|---|---:|---:|---:|
| Ordered outcomes | 83 | 49 | 21 |
| Ordered transcripts | 47 | 25 | 5 |
| Prepared participant effects and a common decision | 52 | 30 | 0 |

One neural proposal passed every development case but lost information
on `mixed`. It protected inputs with one machine symbol and one
owner-local verdict sequence. Give the left owner keys 0 and 2, and
the right owner 1 and 3. Execute requests in order `1,2,0,3`.
State `1` denotes a value visible at time 5; `2` denotes one visible
only later. Decisions below are in serial order.

| State of keys 0–3 | Right owner's verdicts | Required global verdicts |
|---|---|---|
| `1,0,0,0` | read-only, commit, conflict, commit | conflict, conflict, **commit**, conflict |
| `1,2,0,0` | read-only, commit, conflict, commit | conflict, conflict, **conflict**, conflict |

The left input is unchanged. In both cases a purely local execution
lets request 2 write key 1. Globally it fails on key 0. The earlier
presence of key 1 therefore matters to request 0 after all. No
merger can infer the missing distinction. This is particularly
dangerous for an input-first system: finding ambiguity **after**
protecting the program is too late. The evaluator rejects the program.

## Why the price result does not decide the architecture

The original screen reused the [D073 price](address-protocol.md),
including all seven cold calendars, and charged extra wire, byte
visits, owner exchanges, durable stages and recovery. A joined body
and vote request can save one write turn, never a caller dependency.
The strongest outcome control already has this saving and no
surcharge. **It wins this comparison by construction.** Independent
arithmetic confirmed this across all 534 attainable cost vectors,
not just the 294 priced in the run. A better search algorithm cannot
change that result.

| Named conditional control | Common menu fits | Best spare ns per decision |
|---|---:|---:|
| Joined outcome, voter-local state | 4 | 1,568 |
| Joined input, deterministic application | 1 | 491 |
| Prepared effects, shared close | 0 | −6,295 |
| Early symbols, checked shadows | 2 | 1,166 |

The best new signature observed had 1,365 ns spare. A positive number
is conditional on the hypothetical service menu, installed templates,
bounded four-key state, protected predecessor and shared resource
assumptions. It is not an observed duration. No new protocol was
deployed or timed on a remote quorum.

## Separate intervention: take away the current state provider

After finding the pricing bias, freeze the shortlist and
[change one resource assumption](tournament-intervention.md) without
training or reranking. Remove both primary and private observations,
including the control's local lookup. Keep the identity of the
protected parent, not its values. Only scheduled backup work can
reconstruct the parent. Require an exact match before adjudication
and application. This is a **post hoc sensitivity**, not holdout
performance.

**11 of 26** generated programs could still decide all 11,664 cases
each. The best of those combined an early symbol with an early state
and checked shadows, with 1,100 ns spare. Giving ordinary outcomes
two checked shadows instead left **1,294 ns**. Two replay journals
left 439 ns. Removing the backup together with the primary stopped
every program, including every control.

If a primary stall adds P ns per decision and an independent backup
adds Q, charged to both time and CPU, the simpler shadow control ties
the direct control when `P − Q = 274 ns` and first beats it at
**275 ns**. The best generated replacement needs **469 ns**. The
shadow still needs Q ≤ 1,294 ns. None of those service assumptions
has been measured. The important distinction is independent recovery
service, not whether a producer is called a machine or a replica.

The [campaign](../campaign.md) now requires a symmetric accounting of
what each design removes as well as what it adds. No product decision
from this menu, no smaller ACK contract, and no claim of having solved
the 49 mandatory checks.
