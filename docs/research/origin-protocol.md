# Origin 015 — can many final positions leave only a small uncertain cut?

Freeze before implementing. This is an architecture search and a
counterexample experiment, not an engine benchmark. Keep [the nine
goals](../contract.md) and [joint qualification](../baseline-multipb.md)
unchanged. One domain; strict interactive reads, ordered irrevocable
outcomes (including aborts), stable feed positions, current policy and
branch pins. Generated histories only. Reuse the verified [Closure
014](closure-014.md) trace. Do not turn its lock occupation into a
network or device latency estimate.

## Alternatives, not tuning

1. Strong pipelined replicated log. Overlap all unexposed work, including
   serving construction. Give this control every representation and
   threshold rule available to the challenger. Distinguish exclusive
   service, work in flight, ambiguity and missing application.
2. Independent state or log lanes with a deterministic merge. A missing
   earlier lane can pin later publications. Test opposite real-time
   orders with the same two streams, and loss of the first readiness
   fact with later ones complete. Do not assume a joint current read
   or an ordered feed can cross a hole.
3. Protected deterministic inputs. Include the interactive observations,
   intent, interpreter and policy. They can force an answer but do
   not automatically install it. Charge every missing position needed
   before service. An immutable transcript that omits an external
   choice is a negative control.
4. Stage individually addressable **ready cuts** before committing any
   part of one proposed history. Include every index, outcome, branch,
   policy and delivery needed at every intermediate cut. Allow arbitrary
   independent grants to release a prefix. Ask whether the allowed
   *shape* of missing evidence matters, not just how much is missing.
   An ordinary replicated log gets this optimization too.

## Narrow question

One fenced proposer, a fixed validated manifest extending one protected
parent, honest actors, persistent non-rollback marks on distinct named
witnesses. A mark is an indivisible endorsement of the **same** manifest
and release rule in this generation. All orders and subsets of durable
marks are possible; there is no causal wait between these marks. Stage
alone never chooses any outcome. No competing histories in one ballot,
trusted clocks or client-held facts. Make rival epochs, stale responses,
substitution and absent prepared state explicit refusal tests.

For a set S of present marks, find the pointwise greatest monotone
number R(S) of irrevocable consecutive positions. R must be zero below
the quorum. The operator supplies a family of maximal possible missing
sets, **not** a sum of independent single failures. Include their
subsets. A takeover requires fresh promises covering the complement
of one allowed loss. The answers in any two indistinguishable histories
must differ by at most eight **logical positions** in the whole domain.
Count the entire interval, not bits, root pointers, lanes or manifests.
Also bound application and catch-up: a missing prepared root cannot
be repaired by declaring a large replay one step.

Hypothesis: distance to a subquorum by deleting allowed missing sets
bounds release. Construct the best table, give a shortest deletion
witness, and check it against an independent method. Compare a single
threshold batch, the strongest monotone count-only staircase, an
arbitrary quorum family and, where possible, exclude even weighted
thresholds by an equal-incidence trade. Do not claim novelty for an
equivalent threshold representation. No stochastic failure assumptions.

The [input](origin-plan.json) uses bit i for witness i, eight layouts:
three, five, nine and eleven with any single loss, five with any pair,
nine with one of three zones, and two adversarial overlapping loss
families. The eleven-mark synthetic topology uses seven intersecting
triples on the first seven witnesses and four singletons. It is a
separation probe, not a proposed deployment.

Input SHA-256: `e464317afe3463c2100f84aa8580974bdffb286fd9f35bcb20b8172686548ae9`.

## Exposure, decode and counterexamples

A leader may expose only a rechecked, learned and applied prefix on
a majority. A mark, prepared value or speculative read alone cannot
serve. After fencing, reconstruct the guaranteed lower cut and the
possible upper cut **from survivors only**. Adopt through the upper
cut using fresh quorum agreement before service, and fence the rest.
Charge this agreement; never interpret silence as an abort. If a
takeover ballot is itself interrupted, require the highest surviving
accepted recovery proposal with its original lower-bound evidence.
Challenge an orphaned acceptance, a chosen recovery value, different
survivors on the next election, and delayed old marks. Fail closed
outside the declared cover. Require the predecessor proof on overlapping
wave boundaries; never add a second independent eight-position window.

On tiny histories check a two-key predicate conflict, exact retries,
lost replies, intermediate fork, late event, policy erasure, subscriber
payload and durable prefix selection against scalar replay. Check the
distinction between complete state, input-only replay and unavailable
state. A pure abstract cut table is not an implemented distributed
protocol. Preserve counterexamples even if the table looks attractive.

## Planning and stop rules

- Optimistic 100 MB/s, 1,000 useful bytes per position, 20% reserve.
  A shared worker has 8 µs/position. Compare 32, 64, 128, 200, 256,
  500 µs non-overlappable release cycles and the prior smallest
  acceptance-only group occupation, rounded up to whole µs, as a
  sensitivity, not a latency claim. Primary hypothetical gate: 200 µs.
  Require full progress with **any** one declared missing set, not
  just when every marker is fast. Report healthy and degraded widths.
  Repeat the screen charging only half the positions as useful.
- Give an oracle free selection of the safest release map for every
  observation. If the same deterministic map attains that upper bound
  everywhere, do not train a predictor for this decision. Never assign
  safety to a model. Do not infer anything about other learning tasks.
- Charge pre-staging, closing an ordered predecessor, live authorization,
  retaining complete ready state through the loss, fan-out, repair,
  and audit at 2 and 10 PB. A zero-cost necessary bound is not a
  throughput prediction. No timing win without measurements.
- Reject a wrong answer, lost acknowledged result, widened recovery,
  unpriced prerequisite or reliance on a favorable fault. If no scheme
  crosses in the original failure profile, identify exactly which
  primitive, placement or assumption would have to change. No tuning
  or promotion on this result.
