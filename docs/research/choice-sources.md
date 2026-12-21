# D076 · Primary sources and transfer limits

Reviewed 2026-12-21. These are mechanisms to test, **not** evidence
for QoreDB's power-loss, latency or failure-domain assumptions.

* Park and Ousterhout, [CURP](https://www.usenix.org/system/files/nsdi19-park.pdf),
  §§3.1–3.3, 3.5 and 4.6–4.7. Separate durability from ordering.
  Count the backup synchronization when the required witnesses do
  not all accept. A request-dependent commutativity test does not
  determine a caller's unsubmitted value or permit our ACK before
  majority application.
* [Accord whitepaper](https://cwiki.apache.org/confluence/download/attachments/188744725/Accord.pdf),
  §§2.1–2.2, Table 2 and Appendix B. Distinguish a smaller eligible
  electorate from a missing response. At three replicas and one
  failure the full electorate needs three fast votes under that
  rule. A changed epoch and catch-up are not free. A recovered
  transaction timestamp alone cannot supply missing payload bytes.
* Ngo et al., [Copilots](https://www.usenix.org/system/files/osdi20-ngo.pdf),
  §§3–4. Duplicate command delivery and the choice of a dependency
  are separate. Give the joined log the same opportunities for
  staging. Charge both copies and require exact retry identity after
  the merged order is recovered. Do not transfer dual-log quorum rules.
* Tang et al., [Jetpack](https://www.usenix.org/system/files/osdi26-tang.pdf),
  §§3.2–3.3, 4.1 and Appendix B. Challenge fast-first completion
  before original execution, including loss during recovery. A
  three-of-three fast path cannot be priced as a two-responder
  path. Private promises do not replace durable acceptance.

[Origin 015](origin-015.md) bounds unresolved prefix depth.
[Splice 022](splice-022.md) treats genuinely new bytes separately
from a shared base. Here the observation available to recovery varies
with the **intersection** of completed fragment writes and later
survivors. The question is how much a single vote must add without
knowing the next failure, including the cost of making the earlier
fragment writes durable.
