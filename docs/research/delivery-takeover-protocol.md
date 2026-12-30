# Follow-up: a short exception list can hide a long recovery

The [common-grant comparison](selective-delivery-protocol.md) separates
unconfirmed **owners** from delivered prefixes. It says nothing
about how many **positions** are missing. Test this separately.
One stalled owner might miss a single old decision or every decision
since then. A complete global checkpoint cannot advance past either.

## Distinguishing prediction

Allow independently installed, verified owner prefixes, not necessarily
from the same instant. Buy a protected directory of the required
last selected position per owner at the *same* fenced cut (at least
8 bytes per owner when flat, plus binding and access). Do not use or
trust volatile returns after a crash. Starting with this directory,
follow each missing stream backwards through the existing predecessor
links until its installed prefix. Charge the **union** of positions
fetched plus any separate unresolved authoritative tail, not the
number of owners or packets. Require direct access to the surviving
selected records. A missing holder, swapped record, wrong installation
or ninth position must refuse. A new generation needs fresh permission.

Compare an aligned global checkpoint, the actual union computed by
full inspection as an oracle, and the backwards walk with access
only by requested position. Give the ordinary transactional directory
the same links. No new consensus claim: the input is already selected,
not a set of rival votes. The directory and authority must exist
independently of the failed publisher. A test using an in-memory
stand-in does not establish this on real media.

* Exhaust all `3^9` sequences of the nonempty destination sets
  `{A}`, `{B}`, `{A,B}`. For each, one owner stops before the first
  position and its peer installs everything. Compare both losses.
  Count the old single gap followed by unrelated work, nine
  consecutive missed changes, and a genuinely idle owner. Compare
  admissions and exact repaired projections, including multi-owner
  events. No commercial workload frequencies are implied.
* Cross independent prefix lengths on overlapping streams. Count
  distinct selected positions, separately charged owner fragments,
  and unavailable cases. Check the boundary with an additional
  unresolved authoritative suffix; never spend the same allowance
  twice. Test a late move, failed lookup and missing checkpoint.
* Stop if this fails to distinguish sparse old gaps from sustained
  lag, misclassifies recovery or relies on unpaid authoritative state.
  If a transactional directory can do the same, keep that control.
  This is not permission to advance a real service past its gate.
