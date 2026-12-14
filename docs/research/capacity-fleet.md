# Capacity 027 — deployment and cost sensitivity

Freeze before the capacity run. Treat storage and compute as
**necessary resources**, not sufficient conditions. Use an explicit
price sheet before calculating costs. Vary prices independently of
the local test, do not tune them to make a measured point pass.

Use one domain at 2, 10 and 50 decimal PB retained, net incoming
100 MB/s for a 365-day year, 20% unused service and space, a 30-day
pass over all protected live bytes and seven days to replace a whole
lost site. Charge concurrent ingest, auditing, repair and 200 MB/s
useful point reads at 4 KiB. Keep compute, network, memory, allocation,
request volume and growth visible even if only some have prices.
Round up quantities consumed; compare requested versus available
capacity on the limiting node or link, not just fleet aggregates.

Keep three different byte assumptions:

1. A raw three-copy lower sensitivity without indexes or retry costs.
2. Three replicas with the ledger and serving bytes of the growing
   Native runs. Derive a *range* of frame amplification from matched
   final histories at both depths. Price the low and high cases.
   Do not count retired copies or observed local page padding twice.
   Hold this small sample's ratios only for a stress projection.
3. An eight-domain cold alternative with the prior 5-of-8 data
   expansion, the last day hot in three copies, and a separate
   explicitly priced index/decision assumption. No credit for
   erasure coding unless the assumed failure domains are available.
   Do not apply the Shift-family compression to new bodies.

Include backup and overlapping replacement space. Model a full
read/write for restore independently from the background repair.
Carry a lower bound on new useful positions/s and the corresponding
single-lane budget for 1,888 B per committed decision and for 1,000 B.
Compare with observed voter work and foreground occupancy; count
ideal independent lanes only as a planning bound, **not** a proposed
partition of one authority. Account for RAM separately from disk;
show at least one resident-metadata estimate based on event count
and the effect of a different per-version cost. Report alternative
layout price differences and a free-choice ceiling before proposing
ML. Unknown pricing, regional availability, failure independence,
metered power, energy and transfer are not free resources.
