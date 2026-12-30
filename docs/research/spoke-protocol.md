# Which overlapping replicas minimize replacement work?

R3 with R2. Labs `c66e4420`. [Slot](slot-protocol.md) moves exact
negatives out of the immutable outcome plane. A rare retry can
afford a different failure exposure from a mandatory fresh check.
Neither [Triad's storage bound](triad.md) nor [Folio's separate
directions](folio-service.md) resolve the resulting repair trade.
Use the [fractional repetition and Pentagon controls](triad-protocol.md)
and [Repair 018](repair-018.md). This is not a new coding primitive,
a rerun of [D050](../architecture.md#d050--separate-value-access-from-the-verification-unit)
or a claim that grouped requests are common.

Take `k` independent sectors, one on each edge of a **simple**
graph. Both endpoints store the exact sector. One vertex outside
the graph holds XOR of the `k` sectors. No hidden helpers, repeated
edges, alternate source, hot copy or free transformed reads. Rotate
roles over 16 hypothetical independent sites. One site is lost; a
second cannot serve. Restore the first, not the second. Distinguish
individual point reads, repair input reads (reuse identical reads
within a repair), restored sectors, verification and busiest link.

* Compare a common-center star to a triangle and other graphs.
  Rebuilding a failed vertex already requires its incident surviving
  edges. How many can help recover the lost edge? Derive the optimum
  in this family for fixed `k` from the degree sequence and count
  intersecting edge pairs. Prove a lower bound, check an attainable
  reconstruction without reading the missing sites, and identify
  the equality cases. Independently exhaust small graphs and raw
  access alternatives, including a lost parity holder.
* Construct balanced finite rotations for stars `k=2..14` (e.g.
  pair-transitive permutations) and a triangle. Verify measured
  packet counts over every ordered loss pair, exact output bytes
  including parity, and the maximum directed helper load. Include
  missing/corrupted input and a failure outside the contract.
  Include a wider complete-graph alternative or bound explaining
  where the star argument stops. Charge padding, rotation size and
  the cost of reading a single unavailable answer. No extrapolation
  from a single failure or average link.
* The integration uses 512 B symbols, `2+1/k` stored bytes per
  source byte, the **worst** pair's actual read and repair factors,
  coded growth plus readback, monthly audit, one replacement per
  week with readback, and the [same workload](slot-protocol.md).
  Separate the cost of extra reads on retries from that of 180,100
  mandatory fresh checks/s. Equal placement freedom for the control.

Prediction: maximizing edge intersection can save repair inputs
without changing storage; a wider group can lose once degraded
retries are charged. Stop on insufficient custody, unbalanced
prices, no advantage at equal obligations or unfunded maintenance.
Emit one compact `QOREDB_SPOKE` JSON report with schema, exact
protocol SHA-256, `synthetic:true`, `hardware_timing`,
`qualification_evidence`, `promotion`, `deployment_authorized` false.
No physical protection, authorization or promotion claim.
