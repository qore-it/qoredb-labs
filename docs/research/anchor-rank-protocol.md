# Can a tentative address survive the loss of its writer?

Freeze before evaluation. [Selective delivery](delivery.md) could
leave one missing prior position when the next group needed all eight.
Keep the [contract](../contract.md), the indexed append, fresh fences,
durable majority acceptance, subsequent matching majority application,
complete decision and retry evidence and the eight-position recovery
union. Use generated input only. No changed election, production mode,
power-loss claim or authorization to use a live device.

## What changes

* Give the joined append its [owner markers](delivery.md), addressable
  immutable records and previous-owner links. A single owner can have
  many unrelated keys. Also give it a transactional copy-on-write tree
  mapping bucket IDs to the very same immutable pages. Share changed
  ancestors, allow reclamation when not pinned, and grant an ideal
  directly available root. [WAFL](https://www.cs.princeton.edu/courses/archive/fall14/cos318/reading/netapp.pdf)
  and [persistent search trees](https://www.cs.cmu.edu/~sleator/papers/making-data-structures-persistent.pdf)
  are controls, not obstacles to novelty.
* Instead of copying a global path, reserve a shadow at the bucket's
  own fixed address. Each voter has two cells there. Preserve that
  site's last selected cell when preparing another one. The new cell
  names a **local participation rank** and unique attempt. Stage at
  `selected local rank + 1`. For each selected participation install
  an immutable descriptor at that local rank identifying the winner.
  A failed attempt leaves no gap: reuse the unselected rank, never
  the attempt identity. A descriptor for an unselected rank may be
  replaced. Never reuse a selected rank.
* The selected grant identifies the domain, cut, placement, permission
  and just three local high-water marks, not bucket or owner roots.
  Read both surviving sites. Ignore cells beyond each site's frontier.
  Require a checked descriptor for every in-prefix candidate. Accept
  only its exact attempt and height. Take the newest selected page
  across survivors. This relies on **complete, non-rollback,
  independently verified** installations with explicit empty cells.
  A digest cannot tell that a newer cell was silently lost. Pressure
  test that assumption. Charge the price of protecting it.

The writer must know the selected predecessor before staging a
replacement, including content inherited from another pair. No
acknowledged state depends on optional projections. The frontier
requires selection evidence, not a maximum locally observed attempt.
As in [D043](../architecture.md), reserving space is not choosing.
[Roots 016](roots-016.md) requires independent admission checking;
present-day permission even at an old pin is not optional.

## Falsifiers

1. Exhaust at least three consecutive groups, varying the three
   possible responding pairs independently, two addressed buckets
   and their joint change, earlier rivals on skipped sites, and
   all three survivor pairs. Interrupt preparation and the first
   vote of another group. Until fresh resolution, test the **prior**
   selection only. Never infer a new choice from a single surviving
   acceptance. Reserve the full eight unresolved positions; if an
   old address needs reinstallation the schedule fails.
2. Exhibit false answers from trusting a rank without its descriptor,
   using height alone across skipped sites, overwriting the sole
   selected cell, or ignoring a missing installation. Challenge scope,
   mixed replies, corrupt bytes, abandoned work, permission and moves.
   A damaged or unavailable required source means refusal, not absence.
3. Materialize real local files from the reopened
   [branched fixture](../../crates/reference/tests/crossbar/history.rs).
   Discard writer state, reopen only two sites, acquire the selected
   cut from bounded records and repeat exact outcome, latest, old
   branch pin and empty-range checks against the ordinary store.
   Check non-writing decisions, conflicting intents, tombstones,
   restoration, cross-bucket grouping and absent keys. Distinguish
   per-decision file semantics from a grouped voting implementation.
4. Challenge direct access with at least 4,096 unrelated changes at
   one owner. Include a hot bucket, sparse historical cuts and
   collision overflow. Count page loads, materialized bytes and
   abandoned addresses. No client key map or hidden stream scan.
   Files exercise ordering and readback, not isolated media timing.
5. Compare 2^8, 2^16, 2^24, 2^32 and 2^40 buckets; one, eight and
   forty changed buckets clustered and dispersed. Price 80 B per
   head, two per bucket per site, and 64 B per local descriptor.
   Credit the ordinary tree with the same pages, 48 B per child
   address and shared paths. Include an extra losing attempt.
   Compare one hypothetical atomic scatter with individual protected
   starts at 16 µs, 12,563 groups and 4,188 seals in 800 ms, the
   [resident CPU reservation](resident-history.md), and 2 PB at
   eight or five four-value writes per eight decisions, 472 B/value.

Predict bounded direct restart and fewer upper-path bytes on dispersed
changes, but extra scattered protection and multi-site reads. Stop
on false exposure, unbounded restart, missed guarantees or no
distinguishing advantage over the paid control. Do not tune a path
that needs unpriced scatter, a rebuilt address map or a ninth position.
G01/G09 still pay for growth, movement, repair and selection; G06/G07
and ordered replay require their own exact coverage on the same history.
