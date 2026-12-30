# Does an expensive address ever belong to a fresh request?

Post-screen falsifier within [run labels](run-labels-protocol.md).
The free-name assignment bound constrains the **member** list. It
alone does not imply that fresh misses consume the same number of
probes. Change that relaxation explicitly before drawing a conclusion
about the [service screen](folio-service.md).

For this check alone count every history-dependent input available
before the first cold probe. Use arbitrary distinct 128-bit opaque
IDs, not a free resident membership list. Let the reader see the
particular outage. Freeze the route across one second of 180,100
distinct fresh requests against this same archive. Do not give
one operation's answers to another, combine reads, or change the
route during the batch. Demand service even for adversarial IDs,
not only mean false positives. Count only independent, direct,
one-sector-per-candidate reads in the point-exposed class.

If `N` IDs have already been used and at least `N+180100` inputs
require more than `k` candidate probes, an all-absent over-budget
batch exists. Otherwise bound the total mass of the run sets,
then the probability of correctly routing **all** labelled members
for a fixed advice string. Compare the required advice with the
whole available memory. If it exceeds that ceiling, even ideal
non-adaptive pre-routing cannot ensure this specific worst case.
This does not exclude adaptive storage search, different placement,
changing or shared batch state, a weaker load promise, or more RAM.
