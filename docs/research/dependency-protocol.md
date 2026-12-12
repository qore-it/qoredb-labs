# Dependency 004: frozen address-prediction screen

**Decision:** is there a reason to collect prediction evidence or train
a model for a dependent read, once the best simple controller can forward
the actual destination from the pointer owner? Keep [all nine goals](../contract.md)
and [the previous ceiling](architecture-discovery-001.md#what-is-worth-learning).
Use a finite information and cost model. No training, operator data,
performance qualification or opening a research holdout.

## Transaction and communication

After a common post-invocation fence, a coordinator reads a pointer
at P. Its value selects one of two ranges L/R. The transaction may
publish only after observing the selected range empty and revalidating
the pointer, predicate and scope. Check the actual read set, **not** the
prediction. Publish the two effects and retry receipt together before
ACK. Other outcomes must not publish. Preserve domain, branch, cut,
policy and ownership generation. The forecaster receives no payloads.

Model one-way paths in hops. Coordinator to/from each owner costs one.
P can forward to the actual destination in one hop (remote) or locally
at zero additional network depth (near). The pointer proof returns
independently. A coordinator-only continuation can issue the actual
read only on receipt of that proof. A server continuation can forward
as soon as P knows a guessed address is wrong. No forwarding of a
future external user decision.

Each request and reply is one normalized 64-byte message, including
the forwarded request. Count logical traffic even when local. At most
384 bytes total for the reads: one pointer pair and at most two target
pairs, including errors, unused guesses and retries. Compare launch
caps of one and two **target** reads with the pointer, subject to prior
permission. A wrong guess cannot authorize a read. A private fork may
require a grant obtained only from P: no speculative target access
there, even with perfect address information.

## Information available before dispatch

Use one serial lane per profile, 32 offers. The dispatch interface has
one public cue bit `h = floor(i/4) mod 2` for zero-based offer `i`, and
one same-scope bit `p` saying whether the last completed destination
disagreed with its cue (initially zero). It also knows topology, limits,
prior permission and any *explicitly* declared destination. No ordinal,
shape name, future schedule, private branch value or current pointer
answer enters the policy. This is a bound on that interface, not on
longer histories. The generator sets `destination = h XOR r`:

| Profile | Residual `r` |
|---|---|
| declared | zero, with destination supplied in advance |
| predictable | repeat `10` |
| ambiguous | repeat `0110`, balanced even conditional on `(h,p)` |
| changing | repeat eight zeros then eight ones |
| spaced | one at 7, 15, 23, 31 only |
| burst | one at 12–15 only |
| mixed | zero for cue 0; repeat `0110` within each cue-1 block |
| private | same as ambiguous, no advance target permission |

Observe the last **actual** result regardless of the policy. Do not
update from a guess, rejected work, another organisation or another
branch. Timed profiles use successful, conflict-free transactions.
Separately test the failure cases below without crediting refusal.

## Controls and upper bounds

Compare serial client lookup, exact server forwarding, full legal
batching, blind L and R, direct cue, and the two bounded one-bit
predictors (repeat or invert the last residual). Give every speculative
policy server-side fallback; additionally test cue with client-only
fallback. Batch only when both targets fit, otherwise forward. All
policies may use a declared destination. Include a future-address
oracle for comparison only; it does not bypass permissions or checks.

Enumerate **all** fixed maps from the four `(h,p)` states to legal
actions (forward, one L, one R, both when allowed). Score in trace
order, including queues. The best table is selected in hindsight, not
a trained or tested predictor. Independently calculate the minimum
total work by selecting the cheapest legal action per information cell.
Include deterministic controls in the comparison; a table that wins
only because a simple rule was left out is not a discovery.

## Absolute screen and stopping rule

Use integer ticks, four per hop. Fixed modeled cost is four ticks each
for fencing, validation and durable publication, **in addition** to
read depth. Charge one, then four ticks per extra request/reply pair
as separate traffic sensitivities. The prices represent extra shared
work, not measured network latency. Baseline and oracle first pay zero
inference cost. No free wrong-path traffic.

At 24 ticks between offers serialize service within the lane. Require
all 32 correct ACKs, mean work at most 90% of the offer period and
maximum offer-to-ACK at most 32 ticks. Report bytes, misses and runs,
total work, maximum queue wait, maximum response and outstanding debt
at the next offer after the window. Keep spaced and clustered misses
separate. Include the absolute residual budget for prediction cost;
test a uniform one-tick charge including amortized training.

Stop on any unpermitted access, stale result, missed conflict or
premature ACK. Exercise a stale owner, private fork, foreign/mismatched
proofs, pointer change, intervening phantom, missing coverage, lost ACK,
conflicting retry and a budget-exhausted fallback. Check a wrongly
predicted busy range cannot reject a real empty one or vice versa.

For each profile, placement and launch budget compare the **lowest-work
passing** fixed control (break ties by lower peak) to the best passing
table; also show the unfiltered work lower bound. A table opportunity
requires a strict work saving or turning a failed screen into a pass,
at **both** prices, without losing a guarantee. Distinguish a zero-cost
possibility from one surviving the extra tick. If no margin survives,
do not tune a predictor. Even a surviving margin admits only a test
of permitted causal signals against equally informed deterministic
rules on independent workloads. Synthetic results never authorize
training or a production claim.
