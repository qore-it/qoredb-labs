# Can more storage domains rescue a full directory at every home?

Post-screen diagnostic, not a new qualification or holdout. The
[four-zone floor](triad-floor-protocol.md) failed. An exploratory
estimate giving away **all** cold repairs suggested that even unlimited
fan-out leaves less than one 48 B locator per update on the most
decision-heavy private [Mix](mix-017.md) frame at 2 PB. Check that
conclusion with integer arithmetic. A new topology must change an
absolute constraint, not improve a relative score.

Keep the same joint loss and workload. Instead of four fixed cold
zones, allow `n ≥ 4` independent ones, with one lost and another
unavailable. Any `n−2` must reconstruct the data. Preserve immediate
one-site reads after a single cold loss; also give that requirement
away separately. Compare [D018](repair-018.md) and
[D019](topology-019.md), not eight endpoints under four common faults.
This is not D019's charged setup: here all old metadata still has
four complete serving copies and **both** replacements pay readback.

* For independent equal packets and fixed placement, bound total cold
  information using the items at exactly two direct sites. For each
  unavailable pair, all such items housed on that pair must come
  from the survivors' information beyond their locally decodable
  items. Sum over all pairs. Test the storage bound with a complete
  graph on `n−1` data vertices, one value per edge, both endpoints
  storing the value and the other zone storing parity. Rotate parity.
  Check direct access, two erasures and balance at 4, 8 and 16. This
  does not establish a repair rate.
* Charge growth and audit at the storage lower bound. Require only a
  single source read, target write and readback per byte of the largest
  lost zone. Ignore amplification, access traffic beyond the original
  stream, urgency, links and padding. In the infinite limit give away
  even this cold replacement. Keep full serving repair, including
  metadata, with no spare. No deduction for audit overlap.
* For both scales on the 1,800+1 private frame, find the largest
  **total** metadata bytes per useful MB affordable with all metadata
  maintained at every home. Include effects on live traffic, relocation,
  growth, audit and replacement. Check the next byte, then test the
  unextended price and adding 48 B per committed update. Identify the
  first domain count not excluded, if any. A non-exclusion buys
  neither permission nor a physical configuration.

Stop if even unlimited cold sites cannot cover the paid directory.
Do not schedule a better packet layout. Moving historical selection
or retry coverage out of the serving replicas then has to pay for
that information elsewhere. A missing update is not a smaller index.
