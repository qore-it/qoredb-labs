# Architecture discovery 001: decision rules

**Decision:** which whole-system constraint warrants the next experiment?
Compare mechanisms, not products' published throughput. Hold the [nine
goals](../contract.md) fixed. Use the [scale scenarios](../scale-model.md),
not a new storage run. This is a design screen; no promotion, capacity,
novelty, isolation or operational latency claim is admissible.

## A. Can sharing an interval remove an ordered exchange?

Test the [joint-read prediction](../domain-history.md#decision-test-the-shared-cost-not-the-local-ranker).
One client has an empty live range, a single-term ranked answer with the
previous validity test, and a predicate to validate, at different cuts.
Target the same closed transaction prefix after a freshness fence. The
fence gives both sides the identical complete directory of ownership
epochs and participants, including empty coverage. The directory and the
durable ordered log are common costs, not free solutions to publication.

- Use six decisions; replace the original owner after decision three
  with two children, splitting the watched range `[3,5)`. Route physical
  ownership only, never change identity. Give the three consumers all six
  permutations of starting cuts 0, 2, 4, plus a fully current case.
- Use repeated hot writes (including a transient phantom), disjoint
  writes, and a late correction that changes a matching version. Include
  a cross-child atomic transaction. Remove a required child or substitute
  a stale owner. Refuse incomplete coverage; compare successful answers,
  exact scores and intervening touches to an independent full replay.
  The feed keeps all decisions. No endpoint shortcut for a historical
  selector, a missing acknowledgment or a transaction commit.
- Compare **shared** first/last changes per key over adjacent elementary
  intervals split at the requested cuts and owner changes, with **batched**
  independent deltas. Allow the control to share one scan, deduplicate
  records, combine requests per owner and use the same rank reasoning.
  It may exploit last-touch positions for range and conflict checks, and
  select just the suffix required for corpus changes. Neither arm can
  use an earlier term-only shortcut. Both get the same exact fallback.
- Charge construction even on refusal. Report post-fence exchange depth,
  contacts, unique log records touched, preparation, retained and served
  evidence (same logical record unit, covering empty responses), and
  fallback. Independent requests in parallel are one exchange. Show
  adaptive and co-batched fallback where that distinction matters. Identify
  the missing information that forces a serial dependency; don't infer it
  from implementation call count.
- Stop on an incorrect result, a coverage hole, or dependence on every
  cold owner. If the control can match or dominate the shared plan, stop
  claiming an architectural separation. Any saving must survive accounting
  for preparation and exact misses. No timing run on an equivalent design.

## B. Would perfect prediction change the decision?

1. Compare a known footprint and an interactive pointer chase. Count
   which serial stages can overlap with perfect knowledge of **addresses**,
   not answers. Retain the freshness, actual predicate validation,
   durability and real-time fences. Give the control the same batching
   and speculative budget. State when correlated misses erase the saving.
2. For placement, use four normalized units A–D, two fast slots initially
   A/B, immutable backing and A pinned. Before each epoch, choose to stay
   or move one unit into the unpinned slot, at most two moves per trace.
   A slow access costs one extra work unit; charge each move 1 and then 4
   as separate sensitivities. No eviction of the pinned unit or cross-domain
   sharing. Use these fixed, equally long traces:

   | Shape | Requests |
   |---|---|
   | stable | `ABABABABABAB` |
   | phase change | `BBBCCCCCDDDD` |
   | churn | `BCDB CDB CDBCD` (ignore spaces) |
   | isolated bursts | `ABBACCCABBDD` |

   Compare an offline optimum with stay, reactive last-access and a
   two-consecutive-access trigger, evaluated without future knowledge.
   Also give the control the **best fixed slot** with hindsight, charging
   any initial move. Verify the optimum independently by exhaustive
   scheduling. Report each case, not an average. An oracle tie rules
   out training for that case. A positive gap only bounds the combined
   allowance for mistakes, inference and amortized training. Require a
   surviving gap at both prices before collecting a shape-specific
   prediction trace. No synthetic training or opening held-out cases.

## C. What to investigate first

Compare authority, coordination, historical serving, recovery, branch
and placement mechanisms against the strongest compatible controls.
For growth, vary retained volume separately from decision rate, skew,
version size, branch divergence and verification age. Include failure
and isolation costs. Distinguish mathematical necessities from assumptions
about deployment and specific systems.

Rank by (1) whether success removes a demonstrated constraint across goals,
(2) feasibility under failures and explicit headroom, and (3) the cost of
the smallest discriminating check. No weighted trade of correctness for
performance. Record the strongest control, lost assumption, evidence and
what would reopen each stopped mechanism. Select one next question;
do not start a local tuning or training program.
