# Origin 015 extension — does a pipeline evade the one-wave result?

This is a **new conjecture after** the one-wave calculation, frozen
separately before implementation. It does not change the original test.
The [original plan](origin-protocol.md) SHA-256 is
`54e1ec5044aaf5c6c136218154533dbc5941ce5b59e68c663e8ae2abc65b1cbe`.
Raw one-wave output SHA-256:
`420583766b87915ce89262805dbddafa6d0dc23818986101754e785e49bf9e5b`.

The nine-singleton vs nine-in-three-zones separation could just be a
bad choice of synchronous wave boundary. Remove it. Model any finite
partial order of irreversible events in A and B, while C has received
no new evidence. This is the progress obligation while C is slow.
For takeover, either A or B can be lost and C can return with the
same prior state. Never require two failures together. No surviving
client, process memory or durable fact outside these three zones.

Any downward-closed subset is a possible crash cut. Knowing the
survivor's exact event set includes its causal predecessors. Events
in the other zone not required by that set might not have happened.
Two cuts with the same survivor must differ by at most eight irrevocable
logical positions. Count all positions needing resolution, not just
the number of proof words. A cut with only one zone contributing since
the base releases zero new positions. Do not assume any upper limit
on prebuilt state, concurrent local work or the number of pipelines.

**Conjecture.** If the longest chain touches d alternating zones
(compress adjacent events of the same zone), no such protocol can
release more than `8d` from this base. Repeatedly keep all facts of
one survivor and just their causal past. Alternate survivors. Any
remaining fact of the last erased zone would need a longer alternating
chain. Try to break this with arbitrary dependencies and no wave
barrier, and look for tight examples. A bound on causal depth is not
a bound on elapsed time without a minimum time per dependent step.

Enumerate all labelled acyclic partial orders with 1–6 irreversible
events up to a supplied topological order and **every** two-colouring
using both zones. Deduplicate transitive edges. For each, enumerate
the ideals and solve the indistinguishability graph independently of
the alternating deletion argument. Require the maximum to be feasible
on every edge, zero on single-zone cuts and monotone under inclusion.
Check tight examples through eight layers and a burst of at least
eight independent parallel events. Report any counterexample, including
honest schedule limits. No reward for breaking constraints.

Apply the earlier 100 MB/s and 20% reserve sensitivity, including half
useful decisions. Distinguish response latency from actual dependencies
on irreversible evidence. Charge a mandatory extra serial step as a
sensitivity. Explicitly name the assumptions an architecture could
break. Do not treat this as a universal DBMS impossibility claim.
