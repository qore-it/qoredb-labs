# Can an online policy force each page to fill?

Post-screen diagnostic for [Shoal](shoal-protocol.md), not a holdout.
At 2 PB one ideal copy with free buffering and direct reads was not
excluded by cyclic waiting area: 18.45 billion first outputs against
19.43 billion allowed. Even [the stronger static schedule](keyspace.md)
does not tell us what a causal policy can guarantee. As in
[Freeze](freeze.md), do not confuse a failed online policy with an
offline lower bound.

Keep the single-shard, first-output problem. The front has at most `H`
entries **after** handling each arrival. A request names one of `M`
occupied shards or offers `d` distinct permitted destinations. For
multiple choices compare choosing once at arrival to choosing only
on flush. No movement between homes after that first placement is
credited. At the final cut allow `H` withheld. No advance observations
of future arrivals. The next input may depend on the current front;
this is a worst-case guarantee, not independent random demand.

* Establish the exact minimax first-output count in the one-choice
  game using least-occupied arrivals and a fullest-shard rule. For
  multiple choices bound both sides, including the difference between
  a causal choice and deferred assignment. Check a true adversarial
  max/min dynamic program on small states, including partial and
  proactive flushes. Exhibit an information or assignment constraint
  that changes the decision, not a result for one scheduling heuristic.
* Use the same one-week rate screen. Keep the 128-bit ID universe:
  justify sufficient distinct public inputs for any large-scale
  claim. For flexible placement test also a predeclared family of
  small neighborhoods rather than assuming all combinations exist.
  Compare free choice information, an explicit fixed-width choice
  per member and probing more than one candidate. Include buffer
  pressure, one and four resident copies, adverse reads and the extra
  temporal workload. Disclose whether costs are thresholds, bounds
  or achievable on a real system. No uncharged private predictor.

Prediction: feedback can defeat the narrow optimistic margin.
Multiple placement choices may help scheduling, but a lookup still
needs to find the chosen copy. Stop if they merely shift the missing
budget. No claim about an oblivious arrival trace, secret placements,
real hardware or qualification. Bind results and `causal_protocol_sha256`
in `QOREDB_SHOAL_PRICE`, with a separate report.
